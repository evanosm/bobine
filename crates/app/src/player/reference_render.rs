//! T4 : images de référence du rendu. Vingt montages types sont rendus hors écran par le chemin
//! de l'EXPORT (`ExportFrames`, images décodées copiées sur le CPU) puis comparés :
//! 1. aux autres chemins qui doivent donner la même image : export en zéro-copie (macOS),
//!    lecteur (`VideoPool` comme dans l'app, zéro-copie sous macOS), cache du lecteur (image
//!    provisoire d'un second seek au même instant) et, pour la vidéo 1080p, son proxy ;
//! 2. à une image de référence PNG versionnée dans `crates/app/tests/reference/`.
//!
//! Le viewer de l'app dessine dans sa surface ; ici, ses images passent par le même `Compositor`
//! dans une texture hors écran (pas de fenêtre en test).
//!
//! Tolérances (écart par canal RGBA, en 1/255, images de 480 × 270) :
//! - contre la référence : moyenne ≤ 1,5 et maximum ≤ 64. La moyenne tient compte des écarts
//!   entre GPU (Metal, DX12 / WARP, lavapipe en CI : filtrage, arrondis du flou) et décodeurs
//!   (VideoToolbox, logiciel) ; le maximum laisse passer un contour de texte ou de mire décalé
//!   d'un demi-pixel, pas un calque absent, déplacé ou mal teinté (écarts mesurés en tête de
//!   `REFERENCE_TOLERANCE`). Les références sont faites sous macOS : les écarts sous Windows et
//!   Linux ne sont pas encore mesurés ; un cas qui dépasse là-bas s'y documente ici.
//! - entre chemins de la même machine : moyenne ≤ 0,5 et maximum ≤ 16 (export CPU contre
//!   zéro-copie, lecteur, cache). Le maximum vient du HDR : le lecteur garde les 10 bits, l'export
//!   8 bits les arrondit avant le tone mapping ; HDR décodé en logiciel (Windows, Linux) :
//!   maximum ≤ 48 (`HDR_SOFTWARE_PATH_TOLERANCE`). Proxy (ProRes et MJPEG sous macOS, MJPEG
//!   ailleurs) : moyenne ≤ 4 (image réduite à 360 lignes puis ré-agrandie, contours adoucis),
//!   maximum non borné.
//!
//! Une image entièrement noire (ou nulle, piège de `render.md`) échoue toujours.
//! Régénérer les références après un changement VOULU du rendu :
//! `BOBINE_UPDATE_REFERENCES=1 cargo test -p bobine reference_render`, puis regarder les PNG.
//! Sans GPU, les tests le disent et s'arrêtent sans échouer.
#![allow(clippy::unwrap_used)] // code de test

use crate::export::{ExportFrames, yuv_color};
use crate::graphics_layers::{GraphicLayers, LayerSize, Upload};
use crate::media_tasks::ProxySource;
use crate::player::{adjustment_draw, blends_frames, layer_draw, retime_blend};
use crate::timeline::Timeline;
use crate::video_pool::{ClipFrame, VideoPool, zero_copy_enabled};
use editor_core::command::*;
use editor_core::crop::CropPatch;
use editor_core::graphics::{StrokeStyle, TextStylePatch};
use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId, TransitionId};
use editor_core::model::{
    Animatable, Easing, Keyframe, Project, PropPath, PropValue, TrackKind, Vec2,
};
use editor_core::playback::{video_layers_at, video_layers_measured};
use editor_core::speed::RetimeMode;
use editor_core::text_animators::{SelectorShape, TextAnimator};
use editor_core::transitions::TransitionKind;
use editor_core::{Command, Editor, Flicks, Origin, Rational, Transaction};
use editor_media::{PixelLayout, VideoFrame};
use editor_render::{Compositor, LayerDraw, OffscreenRenderer, YuvFrame, next_layer_key};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Taille des rendus et des références (séquences en 1920 × 1080).
const W: u32 = 480;
const H: u32 = 270;

/// Écart toléré entre deux images : moyenne et maximum par canal, en 1/255.
#[derive(Clone, Copy)]
struct Tolerance {
    mean: f64,
    max: u8,
}

/// Mesuré sous macOS (Apple M1 Pro, Metal, 2026-11-25) : export CPU contre référence = 0 sur
/// les dix cas (rendu déterministe). Entre chemins : 0 partout (zéro-copie, lecteur, cache),
/// sauf le HDR au lecteur et au cache (moyenne 0,022, maximum 15) ; proxy ProRes de la vidéo
/// 1080p : moyenne 0,89, maximum 126 (contours de la mire) ; proxy MJPEG : moyenne 0,62,
/// maximum 102 (2026-11-26, 7,3 avant que le décodeur dise la plage limitée des images YUVJ).
const REFERENCE_TOLERANCE: Tolerance = Tolerance { mean: 1.5, max: 64 };
const PATH_TOLERANCE: Tolerance = Tolerance { mean: 0.5, max: 16 };
const PROXY_TOLERANCE: Tolerance = Tolerance {
    mean: 4.0,
    max: 255,
};
/// HDR lu par un décodeur LOGICIEL (Windows, Linux) : l'export ramène les 10 bits en 8 par
/// swscale (avec tramage) avant le tone mapping HLG, dont la pente en haut de courbe grossit
/// un pas de 8 bits environ cinq fois ; VideoToolbox (macOS) rend une image 8 bits plus proche.
/// Mesuré : maximum 21 sous macOS en décodage logiciel forcé, 39 sous Linux (lavapipe, CI du
/// 2026-11-26) ; la moyenne reste 0,022 (quelques pixels des hautes lumières).
const HDR_SOFTWARE_PATH_TOLERANCE: Tolerance = Tolerance { mean: 0.5, max: 48 };
const HDR_CASE: &str = "03-hdr-hlg-10bit";

/// Tolérance entre le lecteur (ou son cache) et l'export pour ce cas sur cette machine.
fn path_tolerance(case: &Case) -> Tolerance {
    if case.name == HDR_CASE && !cfg!(target_os = "macos") {
        HDR_SOFTWARE_PATH_TOLERANCE
    } else {
        PATH_TOLERANCE
    }
}

fn fixture(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../media/tests/fixtures")
        .join(name);
    path.exists().then_some(path)
}

fn seconds(s: f64) -> Flicks {
    Flicks((s * editor_core::time::FLICKS_PER_SECOND as f64).round() as i64)
}

/// Un montage décrit par la Command API : séquence 1920 × 1080 à 30 i/s, piste vidéo `s.v1`.
struct Montage {
    editor: Editor,
}

impl Montage {
    fn new() -> Montage {
        let mut montage = Montage {
            editor: Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s"))),
        };
        montage.run(vec![Command::SetSequenceSettings(SetSequenceSettings {
            width: Some(1920),
            height: Some(1080),
            fps: Some(Rational::new_unchecked(30, 1)),
            auto_settings: Some(false),
            conform: None,
            micro_fades: None,
        })]);
        montage
    }

    fn run(&mut self, commands: Vec<Command>) -> &mut Montage {
        self.editor
            .dispatch(&Transaction {
                label: "test".into(),
                origin: Origin::User,
                commands,
            })
            .unwrap();
        self
    }

    fn import(&mut self, id: &str, path: &Path) -> &mut Montage {
        let info = editor_media::probe(path).unwrap().to_media_info();
        self.run(vec![
            Command::ImportMedia(ImportMedia {
                assets: vec![ImportedAsset {
                    id: MediaId::new(id),
                    path: path.display().to_string(),
                    fingerprint: id.into(),
                }],
            }),
            Command::SetMediaInfo(SetMediaInfo {
                media: MediaId::new(id),
                info,
            }),
        ])
    }

    /// Un clip de `length` secondes posé à `at`, lu depuis `from` dans le média.
    fn clip(&mut self, id: &str, media: &str, track: &str, at: f64, from: f64) -> &mut Montage {
        self.run(vec![Command::AddClip(AddClip {
            id: ClipId::new(id),
            media: MediaId::new(media),
            track: TrackId::new(track),
            at: seconds(at),
            source_in: Some(seconds(from)),
            duration: Some(seconds(1.0)),
            mode: None,
        })])
    }

    fn prop(&mut self, clip: &str, prop: PropPath, value: PropValue) -> &mut Montage {
        self.run(vec![Command::SetClipProp(SetClipProp {
            clip: ClipId::new(clip),
            prop,
            value,
        })])
    }

    /// Deux clips l'un après l'autre (coupe à 1 s) et une transition de 0,5 s sur la coupe.
    fn transition(&mut self, kind: TransitionKind) -> Option<&mut Montage> {
        let camera = fixture("camera-1080p-h264-aac.mp4")?;
        let phone = fixture("phone-vertical-vfr.mov")?;
        let montage = self
            .import("camera", &camera)
            .import("phone", &phone)
            .clip("a", "camera", "s.v1", 0.0, 0.5)
            .clip("b", "phone", "s.v1", 1.0, 0.5)
            .run(vec![Command::AddTransition(AddTransition {
                id: TransitionId::new("t"),
                clip: ClipId::new("a"),
                kind,
                duration: Some(seconds(0.5)),
                direction: None,
                easing: None,
                with_audio: None,
            })]);
        Some(montage)
    }

    fn text(&mut self, text: &str) -> &mut Montage {
        let style = TextStylePatch {
            font_size: Some(140.0),
            stroke: Some(StrokeStyle {
                enabled: true,
                color: "#1F3A93".into(),
                width: 10.0,
            }),
            ..Default::default()
        };
        self.run(vec![Command::AddTextClip(AddTextClip {
            id: ClipId::new("t"),
            track: TrackId::new("s.v1"),
            at: Flicks::ZERO,
            duration: Some(seconds(2.0)),
            text: text.into(),
            style: Some(style),
            position: None,
            mode: None,
        })])
    }

    fn timeline(&self) -> Timeline {
        Timeline::from_project(self.editor.project(), &HashMap::new()).unwrap()
    }
}

/// Construit un cas (`None` si un média de test manque).
type BuildCase = fn() -> Option<Case>;

/// Un cas : son nom (celui du PNG), le montage et l'instant rendu.
struct Case {
    name: &'static str,
    timeline: Timeline,
    time: Flicks,
}

fn case(name: &'static str, montage: &Montage, time: f64) -> Option<Case> {
    Some(Case {
        name,
        timeline: montage.timeline(),
        time: seconds(time),
    })
}

/// Un plan vidéo sur la piste 1, au milieu du clip.
fn single_video(name: &'static str, file: &str) -> Option<Case> {
    let Some(path) = fixture(file) else {
        eprintln!("{file} absent (`just fixtures`) : cas « {name} » ignoré");
        return None;
    };
    let mut montage = Montage::new();
    montage.import("m", &path).clip("v", "m", "s.v1", 0.0, 1.0);
    case(name, &montage, 0.5)
}

fn video_1080p() -> Option<Case> {
    single_video("01-video-1080p", "camera-1080p-h264-aac.mp4")
}

fn vertical_in_horizontal() -> Option<Case> {
    single_video("02-vertical-rotated", "phone-vertical-vfr.mov")
}

fn hdr_hlg() -> Option<Case> {
    single_video(HDR_CASE, "hdr-hevc10-hlg-vertical.mov")
}

fn png_over_video() -> Option<Case> {
    let mut montage = Montage::new();
    montage
        .import("camera", &fixture("camera-1080p-h264-aac.mp4")?)
        .import("logo", &fixture("logo-alpha.png")?)
        .run(vec![Command::AddTrack(AddTrack {
            id: TrackId::new("v2"),
            kind: TrackKind::Video,
            index: Some(0),
            name: None,
        })])
        .clip("v", "camera", "s.v1", 0.0, 1.0)
        .clip("l", "logo", "v2", 0.0, 0.0)
        .prop("l", PropPath::Scale, PropValue::Number(0.6))
        .prop(
            "l",
            PropPath::Position,
            PropValue::Vec2(Vec2 { x: 500.0, y: 0.0 }),
        );
    case("04-png-alpha-over-video", &montage, 0.5)
}

fn transform() -> Option<Case> {
    let mut montage = Montage::new();
    montage
        .import("m", &fixture("camera-1080p-h264-aac.mp4")?)
        .clip("v", "m", "s.v1", 0.0, 1.0)
        .prop(
            "v",
            PropPath::Position,
            PropValue::Vec2(Vec2 {
                x: 300.0,
                y: -150.0,
            }),
        )
        .prop("v", PropPath::Scale, PropValue::Number(0.5))
        .prop("v", PropPath::Rotation, PropValue::Number(20.0))
        .prop("v", PropPath::Opacity, PropValue::Number(0.7));
    case("05-transform", &montage, 0.5)
}

fn crop() -> Option<Case> {
    let mut montage = Montage::new();
    montage
        .import("m", &fixture("camera-1080p-h264-aac.mp4")?)
        .clip("v", "m", "s.v1", 0.0, 1.0)
        .run(vec![Command::SetCrop(SetCrop {
            clips: vec![ClipId::new("v")],
            crop: CropPatch {
                left: Some(0.1),
                top: Some(0.05),
                right: Some(0.2),
                bottom: Some(0.15),
                radius: Some(0.3),
            },
        })]);
    case("06-crop", &montage, 0.5)
}

/// 0.5 (lot E2) : une pile d'effets d'image et un tremblement, sur une vidéo et sur un titre.
fn effects_stack() -> Option<Case> {
    use editor_core::clip_effects::EffectKind;
    let mut montage = Montage::new();
    montage
        .import("m", &fixture("camera-1080p-h264-aac.mp4")?)
        .run(vec![Command::AddTrack(AddTrack {
            id: TrackId::new("under"),
            kind: TrackKind::Video,
            index: Some(1),
            name: None,
        })])
        .clip("v", "m", "under", 0.0, 1.0)
        .text("Bobine");
    let add = |clip: &str, effect: &str, kind, preset: &str| {
        Command::AddEffect(AddEffect {
            clips: vec![ClipId::new(clip)],
            effect: editor_core::ids::EffectId::new(effect),
            kind,
            preset: Some(preset.into()),
            index: None,
        })
    };
    montage.run(vec![
        add("v", "look", EffectKind::Filter, "cinema"),
        add("v", "color", EffectKind::Color, "punchy"),
        add("v", "vignette", EffectKind::Vignette, "cinema"),
        add("v", "shake", EffectKind::Shake, "impact"),
        add("t", "blur", EffectKind::GaussianBlur, "light"),
    ]);
    case("11-effects-stack", &montage, 0.2)
}

/// 0.6-F : un effet de piste (vignette) sur la vidéo du dessous, un calque d'effets (noir et
/// blanc) au-dessus d'elle, et un titre posé plus haut qui garde sa couleur.
fn effect_layers() -> Option<Case> {
    use editor_core::clip_effects::EffectKind;
    use editor_core::ids::EffectId;
    let mut montage = Montage::new();
    montage
        .import("m", &fixture("camera-1080p-h264-aac.mp4")?)
        .text("Bobine")
        .run(vec![
            Command::AddTrack(AddTrack {
                id: TrackId::new("fx"),
                kind: TrackKind::Video,
                index: Some(1),
                name: None,
            }),
            Command::AddTrack(AddTrack {
                id: TrackId::new("under"),
                kind: TrackKind::Video,
                index: Some(2),
                name: None,
            }),
        ])
        .clip("v", "m", "under", 0.0, 1.0)
        .run(vec![
            Command::AddTrackEffect(AddTrackEffect {
                track: TrackId::new("under"),
                effect: EffectId::new("vignette"),
                kind: EffectKind::Vignette,
                preset: Some("tunnel".into()),
                index: None,
            }),
            Command::AddAdjustmentLayer(AddAdjustmentLayer {
                id: ClipId::new("layer"),
                track: TrackId::new("fx"),
                at: Flicks::ZERO,
                duration: Some(seconds(1.0)),
                mode: None,
            }),
            Command::AddEffect(AddEffect {
                clips: vec![ClipId::new("layer")],
                effect: EffectId::new("mono"),
                kind: EffectKind::Filter,
                preset: Some("mono".into()),
                index: None,
            }),
        ]);
    case("12-effect-layers", &montage, 0.5)
}

/// 0.6 : masques. La vidéo n'est visible que dans une ellipse adoucie (40 px), trouée d'un
/// rectangle (soustraction) ; un titre au-dessus n'a que sa moitié gauche ; un calque d'effets
/// noir et blanc n'agit que dans un rectangle à droite, élargi de 20 px.
fn masks() -> Option<Case> {
    use editor_core::clip_effects::EffectKind;
    use editor_core::ids::{EffectId, MaskId};
    use editor_core::masks::{MaskMode, MaskParam};
    use editor_core::model::{PropPath, PropValue, Vec2};
    use editor_core::path::{BezierPath, BezierPoint};
    use editor_core::shapes::{ShapeGeometry, geometry_path};
    let ellipse = geometry_path(
        &ShapeGeometry::Ellipse {
            size: editor_core::model::Animatable::Static(Vec2 {
                x: 1400.0,
                y: 900.0,
            }),
        },
        Flicks::ZERO,
    );
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| BezierPath {
        points: vec![
            BezierPoint::corner(x0, y0),
            BezierPoint::corner(x1, y0),
            BezierPoint::corner(x1, y1),
            BezierPoint::corner(x0, y1),
        ],
        closed: true,
    };
    let add = |clip: &str, mask: &str, path: BezierPath, mode: MaskMode| {
        Command::AddMask(AddMask {
            clip: ClipId::new(clip),
            mask: MaskId::new(mask),
            path,
            mode: Some(mode),
        })
    };
    let set = |clip: &str, mask: &str, param: MaskParam, value: f32| {
        Command::SetClipProp(SetClipProp {
            clip: ClipId::new(clip),
            prop: PropPath::Mask {
                mask: MaskId::new(mask),
                param,
            },
            value: PropValue::Number(value),
        })
    };
    let mut montage = Montage::new();
    montage
        .import("m", &fixture("camera-1080p-h264-aac.mp4")?)
        .text("Bobine")
        .run(vec![
            Command::AddTrack(AddTrack {
                id: TrackId::new("fx"),
                kind: TrackKind::Video,
                index: Some(1),
                name: None,
            }),
            Command::AddTrack(AddTrack {
                id: TrackId::new("under"),
                kind: TrackKind::Video,
                index: Some(2),
                name: None,
            }),
        ])
        .clip("v", "m", "under", 0.0, 1.0)
        .run(vec![
            add("v", "oval", ellipse, MaskMode::Add),
            set("v", "oval", MaskParam::Feather, 40.0),
            add(
                "v",
                "hole",
                rect(-150.0, -100.0, 150.0, 100.0),
                MaskMode::Subtract,
            ),
            add(
                "t",
                "left",
                rect(-2000.0, -2000.0, 0.0, 2000.0),
                MaskMode::Add,
            ),
            Command::AddAdjustmentLayer(AddAdjustmentLayer {
                id: ClipId::new("layer"),
                track: TrackId::new("fx"),
                at: Flicks::ZERO,
                duration: Some(seconds(1.0)),
                mode: None,
            }),
            Command::AddEffect(AddEffect {
                clips: vec![ClipId::new("layer")],
                effect: EffectId::new("mono"),
                kind: EffectKind::Filter,
                preset: Some("mono".into()),
                index: None,
            }),
            add(
                "layer",
                "zone",
                rect(200.0, -400.0, 800.0, 400.0),
                MaskMode::Add,
            ),
            set("layer", "zone", MaskParam::Expansion, 20.0),
        ]);
    case("17-masks", &montage, 0.5)
}

/// 0.6-C : une caméra animée (travelling, zoom, roulis) cadre la vidéo du dessous ; un titre
/// posé AU-DESSUS de la caméra reste fixé à l'écran ; une image en profondeur 2 bouge trois
/// fois moins que la vidéo (parallaxe).
fn camera() -> Option<Case> {
    use editor_core::camera::{AddCamera, SetCameraLink};
    let add_track = |id: &str, index: u32| {
        Command::AddTrack(AddTrack {
            id: TrackId::new(id),
            kind: TrackKind::Video,
            index: Some(index),
            name: None,
        })
    };
    let key = |prop: PropPath, time: f64, value: PropValue| {
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("cam"),
            prop,
            time: seconds(time),
            value,
            easing: Some(Easing::EaseInOut),
        })
    };
    let mut montage = Montage::new();
    montage
        .import("m", &fixture("camera-1080p-h264-aac.mp4")?)
        .import("logo", &fixture("logo-alpha.png")?)
        .text("Bobine")
        .run(vec![
            add_track("rig", 1),
            add_track("far", 2),
            add_track("under", 3),
        ])
        .clip("v", "m", "under", 0.0, 1.0)
        .clip("l", "logo", "far", 0.0, 0.0)
        .run(vec![
            Command::AddCamera(AddCamera {
                id: ClipId::new("cam"),
                track: TrackId::new("rig"),
                at: Flicks::ZERO,
                duration: Some(seconds(1.0)),
            }),
            key(PropPath::Position, 0.0, PropValue::Vec2(Vec2::ZERO)),
            key(
                PropPath::Position,
                1.0,
                PropValue::Vec2(Vec2 {
                    x: 320.0,
                    y: -120.0,
                }),
            ),
            key(PropPath::Scale, 0.0, PropValue::Number(1.0)),
            key(PropPath::Scale, 1.0, PropValue::Number(1.8)),
            key(PropPath::Rotation, 0.0, PropValue::Number(0.0)),
            key(PropPath::Rotation, 1.0, PropValue::Number(8.0)),
            Command::SetCameraLink(SetCameraLink {
                clips: vec![ClipId::new("l")],
                screen_fixed: None,
                depth: Some(2.0),
            }),
        ]);
    case("14-camera", &montage, 0.6)
}

fn simple_text() -> Option<Case> {
    let mut montage = Montage::new();
    montage.text("Bobine");
    case("07-text", &montage, 0.5)
}

/// Texte révélé lettre à lettre (keyframes de 0 à 1 en 1 s) et un animateur par lettre
/// (décalage, rotation, flou, opacité, couleur), rendu à 0,75 s.
fn animated_text() -> Option<Case> {
    let mut animator = TextAnimator::new("a1");
    animator.shape = SelectorShape::RampDown;
    animator.end = Animatable::Static(30.0);
    animator.offset = Animatable::Keyframed(vec![
        Keyframe {
            tangents: None,
            time: Flicks::ZERO,
            value: -30.0,
            easing: Easing::Linear,
        },
        Keyframe {
            tangents: None,
            time: Flicks::from_seconds(1),
            value: 100.0,
            easing: Easing::Linear,
        },
    ]);
    animator.opacity = Animatable::Static(0.3);
    animator.position = Animatable::Static(Vec2 { x: 0.0, y: 80.0 });
    animator.rotation = Animatable::Static(-20.0);
    animator.blur = Animatable::Static(8.0);
    animator.fill = Some("#FF3355".into());
    let reveal = |time, value| {
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("t"),
            prop: PropPath::TextReveal,
            time,
            value: PropValue::Number(value),
            easing: None,
        })
    };
    let mut montage = Montage::new();
    montage.text("Titre animé").run(vec![
        reveal(Flicks::ZERO, 0.0),
        reveal(Flicks::from_seconds(1), 1.0),
        Command::SetTextAnimators(SetTextAnimators {
            clip: ClipId::new("t"),
            animators: vec![animator],
        }),
    ]);
    case("08-animated-text", &montage, 0.75)
}

/// 0.6.3 : sous-titre karaoké (mot actif en jaune, un peu plus grand, sur fond pilule), rendu à
/// 1,2 s : le deuxième des quatre mots (un par seconde) est actif.
fn caption_karaoke() -> Option<Case> {
    use editor_core::captions::{CaptionHighlight, CaptionSource, CaptionWord, HighlightMode};
    use editor_core::graphics::{BackgroundShape, BackgroundStyle};
    let words = (0..4)
        .map(|i| CaptionWord {
            start: Flicks::from_seconds(i),
            end: Flicks::from_seconds(i + 1),
        })
        .collect();
    let mut montage = Montage::new();
    montage.run(vec![
        Command::AddCaptions(AddCaptions {
            track: TrackId::new("caps"),
            name: Some("Sous-titres".into()),
            id_prefix: "cap".into(),
            items: vec![CaptionItem {
                text: "Un mot après\nl'autre".into(),
                at: Flicks::ZERO,
                duration: Flicks::from_seconds(4),
                caption: CaptionSource {
                    media: None,
                    source_start: Flicks::ZERO,
                    source_end: Flicks::from_seconds(4),
                    words,
                    highlight: None,
                },
            }],
            style: None,
            position: None,
        }),
        Command::SetCaptionStyle(SetCaptionStyle {
            track: TrackId::new("caps"),
            style: TextStylePatch {
                font_size: Some(120.0),
                background: Some(BackgroundStyle {
                    enabled: true,
                    color: "#000000B3".into(),
                    shape: BackgroundShape::Pill,
                    padding: 24.0,
                    corner_radius: 0.0,
                }),
                ..Default::default()
            },
            highlight: Some(CaptionHighlight {
                mode: HighlightMode::Accent,
                color: "#FFE600".into(),
                scale: 1.15,
            }),
            position: None,
        }),
    ]);
    case("19-caption-karaoke", &montage, 1.2)
}

fn crossfade() -> Option<Case> {
    let mut montage = Montage::new();
    montage.transition(TransitionKind::Crossfade)?;
    case("09-crossfade-midway", &montage, 1.0)
}

fn blur_transition() -> Option<Case> {
    let mut montage = Montage::new();
    montage.transition(TransitionKind::Blur)?;
    case("10-blur-transition-midway", &montage, 1.0)
}

/// 0.6-B : formes et comportements, sans média. Rectangle arrondi en dégradé linéaire, ellipse
/// au contour seul dont le trim path s'anime (0 → 1 en 1 s, décalé), étoile en dégradé radial
/// au contour en pointe qui tourne (comportement), hexagone enfant d'un nul qui tourne, rendus
/// à 0,5 s.
fn shapes_and_behaviors() -> Option<Case> {
    use editor_core::behaviors::BehaviorKind;
    use editor_core::ids::BehaviorId;
    use editor_core::shapes::{
        GradientStop, LineCap, LineJoin, ShapeGeometry, ShapePaint, ShapeSource, ShapeStroke,
        TrimPath,
    };
    let stops = |a: &str, b: &str| {
        vec![
            GradientStop {
                offset: 0.0,
                color: a.into(),
            },
            GradientStop {
                offset: 1.0,
                color: b.into(),
            },
        ]
    };
    let solid = |c: &str| ShapePaint::Solid { color: c.into() };
    let stroke = |c: &str, width: f32, join: LineJoin, cap: LineCap| ShapeStroke {
        paint: solid(c),
        width: Animatable::Static(width),
        join,
        cap,
    };
    let track = |n: usize| TrackId::new(format!("s.v{n}"));
    let add = |id: &str, n: usize, x: f32, y: f32, shape: ShapeSource| {
        Command::AddShape(AddShape {
            id: ClipId::new(id),
            track: track(n),
            at: Flicks::ZERO,
            duration: Some(seconds(2.0)),
            shape,
            position: Some(Vec2 { x, y }),
            mode: None,
        })
    };
    let mut commands: Vec<Command> = (2..=6)
        .map(|n| {
            Command::AddTrack(AddTrack {
                id: track(n),
                kind: TrackKind::Video,
                index: Some(0),
                name: None,
            })
        })
        .collect();
    commands.extend([
        add(
            "rect",
            1,
            -500.0,
            -220.0,
            ShapeSource {
                geometry: ShapeGeometry::Rectangle {
                    size: Animatable::Static(Vec2 { x: 520.0, y: 300.0 }),
                    corner_radius: Animatable::Static(60.0),
                },
                fill: Some(ShapePaint::LinearGradient {
                    start: Vec2 { x: -260.0, y: 0.0 },
                    end: Vec2 { x: 260.0, y: 0.0 },
                    stops: stops("#E5484D", "#3E63DD"),
                }),
                stroke: None,
                trim: TrimPath::default(),
            },
        ),
        add(
            "ring",
            2,
            420.0,
            -200.0,
            ShapeSource {
                geometry: ShapeGeometry::Ellipse {
                    size: Animatable::Static(Vec2 { x: 360.0, y: 360.0 }),
                },
                fill: None,
                stroke: Some(stroke("#FFD60A", 40.0, LineJoin::Round, LineCap::Round)),
                trim: TrimPath {
                    offset: Animatable::Static(0.125),
                    ..TrimPath::default()
                },
            },
        ),
        add(
            "star",
            3,
            -420.0,
            250.0,
            ShapeSource {
                geometry: ShapeGeometry::Star {
                    points: 5,
                    radius: Animatable::Static(220.0),
                    inner_radius: Animatable::Static(90.0),
                },
                fill: Some(ShapePaint::RadialGradient {
                    center: Vec2 { x: 0.0, y: 0.0 },
                    radius: 220.0,
                    stops: stops("#FFFFFF", "#30A46C"),
                }),
                stroke: Some(stroke("#FFFFFF", 12.0, LineJoin::Miter, LineCap::Butt)),
                trim: TrimPath::default(),
            },
        ),
        add(
            "hexagon",
            4,
            200.0,
            0.0,
            ShapeSource {
                geometry: ShapeGeometry::Polygon {
                    sides: 6,
                    radius: Animatable::Static(150.0),
                },
                fill: Some(solid("#8E4EC6CC")),
                stroke: Some(stroke("#FFFFFF", 8.0, LineJoin::Bevel, LineCap::Butt)),
                trim: TrimPath::default(),
            },
        ),
        Command::AddNull(AddNull {
            id: ClipId::new("pivot"),
            track: track(5),
            at: Flicks::ZERO,
            duration: Some(seconds(2.0)),
        }),
        Command::SetParent(SetParent {
            clips: vec![ClipId::new("hexagon")],
            parent: ClipId::new("pivot"),
            at: None,
        }),
    ]);
    let key = |time: f64, value: f32| {
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("ring"),
            prop: PropPath::TrimEnd,
            time: seconds(time),
            value: PropValue::Number(value),
            easing: Some(Easing::Linear),
        })
    };
    let spin = |clip: &str, id: &str, speed: f32| {
        Command::AddBehavior(AddBehavior {
            clips: vec![ClipId::new(clip)],
            behavior: BehaviorId::new(id),
            kind: BehaviorKind::Spin,
            params: [("speed".to_owned(), speed)].into_iter().collect(),
        })
    };
    commands.extend([
        key(0.0, 0.0),
        key(1.0, 1.0),
        spin("star", "b-star", 90.0),
        spin("pivot", "b-pivot", 60.0),
    ]);
    let mut montage = Montage::new();
    montage.run(commands);
    case("13-shapes-and-behaviors", &montage, 0.5)
}

/// Autolayout (0.6-G) : un texte et deux formes rangés en ligne dans un groupe à fond arrondi et
/// marges, imbriqué dans une colonne avec une troisième forme. Le texte est mesuré par le moteur
/// (lecteur et export : `GraphicLayers::measure`).
fn autolayout_group() -> Option<Case> {
    use editor_core::groups::{AutoLayout, GroupBackground, LayoutAlign, LayoutDirection, Padding};
    use editor_core::shapes::{ShapeGeometry, ShapePaint, ShapeSource, TrimPath};
    let track = |n: usize| TrackId::new(format!("s.v{n}"));
    let solid = |c: &str| ShapePaint::Solid { color: c.into() };
    let shape = |id: &str, n: usize, size: f32, color: &str| {
        Command::AddShape(AddShape {
            id: ClipId::new(id),
            track: track(n),
            at: Flicks::ZERO,
            duration: Some(seconds(2.0)),
            shape: ShapeSource {
                geometry: ShapeGeometry::Rectangle {
                    size: Animatable::Static(Vec2 { x: size, y: size }),
                    corner_radius: Animatable::Static(size / 5.0),
                },
                fill: Some(solid(color)),
                stroke: None,
                trim: TrimPath::default(),
            },
            position: Some(Vec2 {
                x: size * 2.0,
                y: -size,
            }),
            mode: None,
        })
    };
    let px = |v: f32| Animatable::Static(v);
    let mut commands: Vec<Command> = (2..=6)
        .map(|n| {
            Command::AddTrack(AddTrack {
                id: track(n),
                kind: TrackKind::Video,
                index: Some(n as u32 - 1),
                name: None,
            })
        })
        .collect();
    commands.extend([
        Command::AddTextClip(AddTextClip {
            id: ClipId::new("label"),
            track: track(1),
            at: Flicks::ZERO,
            duration: Some(seconds(2.0)),
            text: "Bobine".into(),
            style: Some(TextStylePatch {
                font_size: Some(110.0),
                ..Default::default()
            }),
            position: None,
            mode: None,
        }),
        shape("a", 2, 120.0, "#FFD60A"),
        shape("b", 3, 80.0, "#3E63DD"),
        shape("c", 5, 160.0, "#30A46C"),
        Command::AddGroup(AddGroup {
            id: ClipId::new("row"),
            track: track(4),
            clips: vec![ClipId::new("label"), ClipId::new("a"), ClipId::new("b")],
            layout: Some(AutoLayout {
                gap: px(40.0),
                padding: Padding {
                    top: px(30.0),
                    right: px(60.0),
                    bottom: px(30.0),
                    left: px(60.0),
                },
                ..AutoLayout::default()
            }),
            guess: false,
            text_sizes: Vec::new(),
        }),
        Command::SetGroupBackground(SetGroupBackground {
            group: ClipId::new("row"),
            background: Some(GroupBackground {
                fill: Some(solid("#E5484D")),
                stroke: None,
                corner_radius: px(36.0),
            }),
        }),
        Command::AddGroup(AddGroup {
            id: ClipId::new("column"),
            track: track(6),
            clips: vec![ClipId::new("row"), ClipId::new("c")],
            layout: Some(AutoLayout {
                direction: LayoutDirection::Column,
                gap: px(50.0),
                align_cross: LayoutAlign::Start,
                ..AutoLayout::default()
            }),
            guess: false,
            text_sizes: Vec::new(),
        }),
    ]);
    let mut montage = Montage::new();
    montage.run(commands);
    case("15-autolayout-group", &montage, 0.5)
}

/// Rogner au cadre imbriqué (0.6-G, reports 0.6.1) : une rangée rognée (fond arrondi, plus
/// étroite et plus basse que son contenu) contient un carré qui déborde et une colonne rognée
/// elle aussi, plus basse que ses deux carrés, dont le bord droit sort de la rangée : chaque
/// carré n'est visible que dans l'intersection des boîtes de ses groupes, coins compris.
fn nested_clip() -> Option<Case> {
    use editor_core::groups::{AutoLayout, GroupBackground, LayoutDirection, SizeMode, Sizing};
    use editor_core::shapes::{ShapeGeometry, ShapePaint, ShapeSource, TrimPath};
    let track = |n: usize| TrackId::new(format!("s.v{n}"));
    let solid = |c: &str| ShapePaint::Solid { color: c.into() };
    let px = |v: f32| Animatable::Static(v);
    let fixed = |v: f32| Sizing {
        mode: SizeMode::Fixed,
        value: v,
        min: None,
        max: None,
    };
    let shape = |id: &str, n: usize, w: f32, h: f32, color: &str| {
        Command::AddShape(AddShape {
            id: ClipId::new(id),
            track: track(n),
            at: Flicks::ZERO,
            duration: Some(seconds(2.0)),
            shape: ShapeSource {
                geometry: ShapeGeometry::Rectangle {
                    size: Animatable::Static(Vec2 { x: w, y: h }),
                    corner_radius: Animatable::Static(0.0),
                },
                fill: Some(solid(color)),
                stroke: None,
                trim: TrimPath::default(),
            },
            position: None,
            mode: None,
        })
    };
    let mut commands: Vec<Command> = (2..=5)
        .map(|n| {
            Command::AddTrack(AddTrack {
                id: track(n),
                kind: TrackKind::Video,
                index: Some(n as u32 - 1),
                name: None,
            })
        })
        .collect();
    commands.extend([
        shape("big", 1, 400.0, 400.0, "#FFD60A"),
        shape("top", 2, 500.0, 220.0, "#30A46C"),
        shape("bottom", 3, 500.0, 220.0, "#3E63DD"),
        Command::AddGroup(AddGroup {
            id: ClipId::new("inner"),
            track: track(4),
            clips: vec![ClipId::new("top"), ClipId::new("bottom")],
            layout: Some(AutoLayout {
                direction: LayoutDirection::Column,
                gap: px(20.0),
                height: fixed(300.0),
                clip: true,
                ..AutoLayout::default()
            }),
            guess: false,
            text_sizes: Vec::new(),
        }),
        Command::SetGroupBackground(SetGroupBackground {
            group: ClipId::new("inner"),
            background: Some(GroupBackground {
                fill: Some(solid("#E5484D")),
                stroke: None,
                corner_radius: px(40.0),
            }),
        }),
        Command::AddGroup(AddGroup {
            id: ClipId::new("outer"),
            track: track(5),
            clips: vec![ClipId::new("big"), ClipId::new("inner")],
            layout: Some(AutoLayout {
                gap: px(40.0),
                width: fixed(900.0),
                height: fixed(340.0),
                clip: true,
                ..AutoLayout::default()
            }),
            guess: false,
            text_sizes: Vec::new(),
        }),
        Command::SetGroupBackground(SetGroupBackground {
            group: ClipId::new("outer"),
            background: Some(GroupBackground {
                fill: Some(solid("#1C2024")),
                stroke: None,
                corner_radius: px(80.0),
            }),
        }),
    ]);
    let mut montage = Montage::new();
    montage.run(commands);
    case("18-nested-clip", &montage, 0.5)
}

/// 0.6 : un logo dont la position suit un chemin COURBE (tangentes spatiales) : à mi-temps, en
/// linéaire, il est au sommet de l'arc, bien au-dessus de la ligne droite entre ses keyframes.
fn curved_motion_path() -> Option<Case> {
    let key = |time: f64, x: f32| {
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("l"),
            prop: PropPath::Position,
            time: seconds(time),
            value: PropValue::Vec2(Vec2 { x, y: 300.0 }),
            easing: Some(Easing::Linear),
        })
    };
    let arc = |time: f64, in_x: f32, out_x: f32| {
        Command::SetKeyframeTangents(SetKeyframeTangents {
            clip: ClipId::new("l"),
            time: seconds(time),
            tangents: Some(editor_core::model::Tangents {
                in_handle: Vec2 { x: in_x, y: -700.0 },
                out_handle: Vec2 {
                    x: out_x,
                    y: -700.0,
                },
            }),
        })
    };
    let mut montage = Montage::new();
    montage
        .import("m", &fixture("camera-1080p-h264-aac.mp4")?)
        .import("logo", &fixture("logo-alpha.png")?)
        .run(vec![Command::AddTrack(AddTrack {
            id: TrackId::new("top"),
            kind: TrackKind::Video,
            index: Some(0),
            name: None,
        })])
        .clip("v", "m", "s.v1", 0.0, 1.0)
        .clip("l", "logo", "top", 0.0, 0.0)
        .run(vec![key(0.0, -600.0), key(1.0, 600.0)])
        .run(vec![arc(0.0, 0.0, 0.0), arc(1.0, 0.0, 0.0)]);
    case("16-curved-motion-path", &montage, 0.5)
}

/// Ralenti à 25 % d'une vidéo 30 i/s, réglé sur `blend` ou `repeat` : à 0,5 s, le média est à
/// 1,125 s, aux trois quarts entre ses images 33 et 34 (l'image suivante pèse 0,75).
fn slow_motion(name: &'static str, mode: RetimeMode) -> Option<Case> {
    let path = fixture("camera-1080p-h264-aac.mp4")?;
    let mut montage = Montage::new();
    montage
        .import("m", &path)
        .clip("v", "m", "s.v1", 0.0, 1.0)
        .run(vec![
            Command::SetClipSpeed(SetClipSpeed {
                clips: vec![ClipId::new("v")],
                rate: 0.25,
                ripple: false,
            }),
            Command::SetRetime(SetRetime {
                clips: vec![ClipId::new("v")],
                mode,
            }),
        ]);
    case(name, &montage, 0.5)
}

fn frame_blend() -> Option<Case> {
    slow_motion("20-frame-blend", RetimeMode::Blend)
}

// ---------------------------------------------------------------------------------------------
// Chemins de rendu

/// Le rendu hors écran comme destination des calques dessinés (texte).
struct Sink<'a>(&'a mut Compositor);

impl Upload for Sink<'_> {
    fn premultiplied(&mut self, key: &str, width: u32, height: u32, pixels: &[u8]) {
        self.0.upload_rgba_premultiplied(key, width, height, pixels);
    }
    fn has(&self, key: &str) -> bool {
        self.0.has_layer(key)
    }
    fn mask(&mut self, key: &str, width: u32, height: u32, alpha: &[u8]) {
        self.0.upload_mask(key, width, height, alpha);
    }
    fn has_mask(&self, key: &str) -> bool {
        self.0.has_mask(key)
    }
}

fn renderer() -> Option<OffscreenRenderer> {
    match OffscreenRenderer::new(W, H, false) {
        Ok(r) => Some(r),
        Err(e) => {
            eprintln!("pas de GPU : test ignoré ({e})");
            None
        }
    }
}

fn render(renderer: &mut OffscreenRenderer, timeline: &Timeline, draws: &[LayerDraw]) -> Vec<u8> {
    let canvas = (timeline.sequence.width, timeline.sequence.height);
    renderer.render(canvas, [1.0, 1.0], draws).unwrap().to_vec()
}

/// Le chemin de l'export (8 bits), avec ou sans zéro-copie.
fn export_frame(case: &Case, zero_copy: bool) -> Vec<u8> {
    let mut renderer = renderer().unwrap();
    let mut frames = ExportFrames::new(false).with_zero_copy(zero_copy);
    let draws = frames
        .draws(&case.timeline, case.time, &mut renderer)
        .unwrap();
    render(&mut renderer, &case.timeline, &draws)
}

/// Envoie une image du lecteur au compositing, comme `Player::upload` : une image restée sur
/// le GPU (zéro-copie) est importée telle quelle, sinon ses plans passent par `upload_yuv`.
fn upload_video(compositor: &mut Compositor, key: &str, frame: &VideoFrame) {
    #[cfg(target_os = "macos")]
    if let Some(editor_media::GpuSurface::VideoToolbox(mac)) = &frame.surface {
        let ten_bit = frame.layout == PixelLayout::P010;
        let color = yuv_color(&frame.color);
        if compositor.upload_pixel_buffer(
            key,
            mac.pixel_buffer(),
            ten_bit,
            color,
            frame.rotation_degrees,
        ) {
            return;
        }
        let cpu = frame.clone().into_cpu().unwrap();
        return upload_video(compositor, key, &cpu);
    }
    let yuv = YuvFrame {
        width: frame.width,
        height: frame.height,
        ten_bit: frame.layout == PixelLayout::P010,
        y: &frame.y,
        uv: &frame.uv,
    };
    compositor.upload_yuv(key, &yuv, yuv_color(&frame.color), frame.rotation_degrees);
}

fn upload_clip_frame(compositor: &mut Compositor, key: &str, frame: &ClipFrame) {
    match frame {
        ClipFrame::Video { frame, .. } => upload_video(compositor, key, frame),
        ClipFrame::Still(image) => {
            compositor.upload_rgba(key, image.width, image.height, &image.data)
        }
    }
}

/// Le chemin du lecteur : seek du pool (10 bits et zéro-copie comme dans l'app), attente de
/// l'image de chaque clip, texte par `GraphicLayers`. `from_cache` : les images vidéo sont les
/// images provisoires que le seek tire du cache (il faut un seek précédent au même instant).
fn viewer_frame(
    pool: &mut VideoPool,
    renderer: &mut OffscreenRenderer,
    case: &Case,
    from_cache: bool,
) -> Vec<u8> {
    let timeline = &case.timeline;
    // Autolayout (0.6-G) : mêmes mesures que le lecteur (`Player::advance`).
    let mut graphics = GraphicLayers::new();
    let layers = video_layers_measured(
        &timeline.sequence,
        case.time,
        &mut graphics.measure(timeline),
    );
    let provisional = pool.seek(timeline, case.time, true);
    let mut ready: HashSet<String> = HashSet::new();
    if from_cache {
        for (clip, frame) in &provisional {
            upload_clip_frame(renderer.compositor(), &clip.0, frame);
            ready.insert(clip.0.clone());
        }
    }
    let wanted: Vec<_> = layers
        .iter()
        .filter(|l| !GraphicLayers::handles(l, timeline) && !l.is_adjustment())
        .collect();
    // Une image fixe n'est envoyée qu'une fois par le pool : au second seek, elle est déjà là.
    for layer in &wanted {
        let still = layer.media().is_some_and(|m| timeline.is_still(m));
        if from_cache && still && renderer.compositor().has_layer(&layer.clip.0) {
            ready.insert(layer.clip.0.clone());
        }
    }
    let started = Instant::now();
    while ready.len() < wanted.len() && started.elapsed() < Duration::from_secs(20) {
        for layer in &wanted {
            if ready.contains(&layer.clip.0) {
                continue;
            }
            if let Some(frame) = pool.pull(&layer.clip, case.time).frame {
                upload_clip_frame(renderer.compositor(), &layer.clip.0, &frame);
                ready.insert(layer.clip.0.clone());
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        ready.len(),
        wanted.len(),
        "{} : images manquantes",
        case.name
    );
    // Mélange d'images (0.6.5) : comme `RenderLoop::blend_next_frame`, l'image suivante que le
    // pool garde (pas encore due) part sous `next_layer_key`, avec le poids de `retime_blend`.
    let mut blends: HashMap<String, f32> = HashMap::new();
    for layer in wanted.iter().filter(|l| blends_frames(l)) {
        let started = Instant::now();
        let pair = loop {
            // Une image due arrive encore (seek servi par le cache) : c'est l'image affichée.
            if let Some(frame) = pool.pull(&layer.clip, case.time).frame {
                upload_clip_frame(renderer.compositor(), &layer.clip.0, &frame);
            }
            match pool.blend_pair(&layer.clip) {
                Some(pair) => break Some(pair),
                None if started.elapsed() > Duration::from_secs(20) => break None,
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        let (shown, next) = pair.expect("image suivante du mélange manquante");
        if let Some(weight) = retime_blend(layer, shown, next.pts) {
            upload_video(renderer.compositor(), &next_layer_key(&layer.clip.0), &next);
            blends.insert(layer.clip.0.clone(), weight);
        }
    }
    let mut draws = Vec::new();
    for layer in &layers {
        if layer.is_adjustment() {
            draws.push(adjustment_draw(layer));
            continue;
        }
        let size = if GraphicLayers::handles(layer, timeline) {
            graphics
                .prepare(layer, timeline, &mut Sink(renderer.compositor()))
                .unwrap()
        } else {
            let info = &timeline.source(layer.media().unwrap()).unwrap().info;
            LayerSize::Source(info.width, info.height)
        };
        draws.push(LayerDraw {
            blend: blends.get(&layer.clip.0).copied(),
            ..layer_draw(layer, size)
        });
    }
    let canvas = (timeline.sequence.width, timeline.sequence.height);
    graphics.prepare_masks(
        &layers,
        &mut draws,
        canvas,
        &mut Sink(renderer.compositor()),
    );
    render(renderer, timeline, &draws)
}

fn new_pool() -> VideoPool {
    let mut pool = VideoPool::new(true, 256 * 1024 * 1024);
    pool.enable_gpu_frames(zero_copy_enabled());
    pool
}

/// Les proxys que l'app lit sur cette machine : ceux qu'elle génère (ProRes sous macOS, MJPEG
/// ailleurs) et, sous macOS, les MJPEG restés en cache d'une version précédente.
fn proxy_codecs() -> Vec<editor_media::ProxyCodec> {
    use editor_media::ProxyCodec;
    let mut codecs = vec![ProxyCodec::for_this_platform()];
    if !codecs.contains(&ProxyCodec::Mjpeg) {
        codecs.push(ProxyCodec::Mjpeg);
    }
    codecs
}

/// Le chemin du proxy : même montage, média lu depuis un proxy généré pour l'occasion.
fn proxy_frame(case: &Case, codec: editor_media::ProxyCodec) -> Vec<u8> {
    let media = MediaId::new("m");
    let original = &case.timeline.source(&media).unwrap().path;
    let path = std::env::temp_dir().join(format!(
        "bobine-reference-{}.{}",
        case.name,
        codec.file_suffix()
    ));
    let _ = std::fs::remove_file(&path);
    editor_media::generate_proxy(
        original,
        &path,
        editor_media::DEFAULT_PROXY_HEIGHT,
        codec,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let video = editor_media::probe(original).unwrap().video.unwrap();
    let proxies = HashMap::from([(
        media,
        ProxySource {
            path: path.clone(),
            color: video.color,
            rotation_degrees: video.rotation_degrees,
            codec,
        },
    )]);
    let mut timeline = case.timeline.clone();
    for (id, source) in &mut timeline.media {
        source.proxy = proxies.get(id).cloned();
    }
    let proxied = Case {
        name: case.name,
        timeline,
        time: case.time,
    };
    let mut pool = new_pool();
    let mut renderer = renderer().unwrap();
    let image = viewer_frame(&mut pool, &mut renderer, &proxied, false);
    assert_eq!(pool.proxy_layers(), 1, "le lecteur lit bien le proxy");
    drop(pool);
    let _ = std::fs::remove_file(&path);
    image
}

// ---------------------------------------------------------------------------------------------
// Comparaisons

/// Écart entre deux images RGBA : (moyenne, maximum) des différences par canal, en 1/255.
fn difference(a: &[u8], b: &[u8]) -> (f64, u8) {
    assert_eq!(a.len(), b.len());
    let mut sum = 0u64;
    let mut max = 0u8;
    for (x, y) in a.iter().zip(b) {
        let d = x.abs_diff(*y);
        sum += u64::from(d);
        max = max.max(d);
    }
    (sum as f64 / a.len() as f64, max)
}

/// Compare deux rendus ; renvoie un message d'erreur (vide si l'écart est toléré).
fn compare(case: &str, what: &str, got: &[u8], expected: &[u8], tolerance: Tolerance) -> String {
    let (mean, max) = difference(got, expected);
    eprintln!("{case} : {what} : écart moyen {mean:.3}/255, maximum {max}/255");
    if mean > tolerance.mean || max > tolerance.max {
        format!(
            "{case} : {what} : écart moyen {mean:.3} (≤ {}), maximum {max} (≤ {})\n",
            tolerance.mean, tolerance.max
        )
    } else {
        String::new()
    }
}

/// Une image noire ou nulle (cible de rendu refusée, calque oublié) ne passe jamais.
fn assert_not_black(case: &str, what: &str, image: &[u8]) {
    let lit = image
        .chunks(4)
        .filter(|p| p[0] > 24 || p[1] > 24 || p[2] > 24)
        .count();
    assert!(
        lit > (W * H / 50) as usize,
        "{case} : {what} : image presque noire ({lit} pixels éclairés)"
    );
}

fn reference_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/reference")
        .join(format!("{name}.png"))
}

fn write_png(path: &Path, rgba: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut encoder = png::Encoder::new(file, W, H);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(rgba).unwrap();
}

fn read_png(path: &Path) -> Vec<u8> {
    let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(
        (info.width, info.height, info.color_type),
        (W, H, png::ColorType::Rgba),
        "{} : taille ou format inattendu",
        path.display()
    );
    pixels.truncate(info.buffer_size());
    pixels
}

/// Compare l'export à sa référence, ou l'écrit avec `BOBINE_UPDATE_REFERENCES=1`.
fn check_reference(case: &str, exported: &[u8]) -> String {
    let path = reference_path(case);
    if std::env::var("BOBINE_UPDATE_REFERENCES").is_ok_and(|v| v == "1") {
        write_png(&path, exported);
        eprintln!("{case} : référence écrite dans {}", path.display());
        return String::new();
    }
    if !path.exists() {
        return format!(
            "{case} : référence absente ({}). La créer avec \
             `BOBINE_UPDATE_REFERENCES=1 cargo test -p bobine reference_render`, \
             puis vérifier l'image à l'œil avant de la commiter.\n",
            path.display()
        );
    }
    compare(
        case,
        "export contre référence",
        exported,
        &read_png(&path),
        REFERENCE_TOLERANCE,
    )
}

/// Rend un cas par tous ses chemins et le compare à sa référence. Renvoie les écarts refusés.
fn check(case: &Case, with_proxy: bool) -> String {
    let mut failures = String::new();
    let exported = export_frame(case, false);
    assert_not_black(case.name, "export", &exported);
    failures += &check_reference(case.name, &exported);

    let has_video = video_layers_at(&case.timeline.sequence, case.time)
        .iter()
        .any(|l| !GraphicLayers::handles(l, &case.timeline));
    if cfg!(target_os = "macos") && has_video {
        let zero_copy = export_frame(case, true);
        failures += &compare(
            case.name,
            "export zéro-copie contre export CPU",
            &zero_copy,
            &exported,
            PATH_TOLERANCE,
        );
    }

    let mut pool = new_pool();
    let mut viewer = renderer().unwrap();
    let played = viewer_frame(&mut pool, &mut viewer, case, false);
    assert_not_black(case.name, "lecteur", &played);
    failures += &compare(
        case.name,
        "lecteur contre export",
        &played,
        &exported,
        path_tolerance(case),
    );
    if has_video {
        // Second seek au même instant : l'image provisoire vient du cache du lecteur.
        let cached = viewer_frame(&mut pool, &mut viewer, case, true);
        failures += &compare(
            case.name,
            "cache du lecteur contre export",
            &cached,
            &exported,
            path_tolerance(case),
        );
    }
    drop(pool);

    if with_proxy {
        for codec in proxy_codecs() {
            let proxied = proxy_frame(case, codec);
            let what = format!("proxy {codec:?} contre export");
            assert_not_black(case.name, &what, &proxied);
            failures += &compare(case.name, &what, &proxied, &exported, PROXY_TOLERANCE);
        }
    }
    failures
}

#[test]
fn typical_montages_render_like_their_reference_images_on_every_path() {
    // Un test GPU à la fois (voir `GPU_TESTS`).
    let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    if renderer().is_none() {
        return;
    }
    let cases: [(BuildCase, bool); 20] = [
        (video_1080p, true),
        (vertical_in_horizontal, false),
        (hdr_hlg, false),
        (png_over_video, false),
        (transform, false),
        (crop, false),
        (simple_text, false),
        (animated_text, false),
        (crossfade, false),
        (blur_transition, false),
        (effects_stack, false),
        (effect_layers, false),
        (shapes_and_behaviors, false),
        (camera, false),
        (autolayout_group, false),
        (curved_motion_path, false),
        (masks, false),
        (nested_clip, false),
        (caption_karaoke, false),
        (frame_blend, false),
    ];
    let mut failures = String::new();
    for (build, with_proxy) in cases {
        if let Some(case) = build() {
            failures += &check(&case, with_proxy);
        }
    }
    assert!(failures.is_empty(), "\n{failures}");
}

#[test]
fn a_blended_slow_motion_mixes_two_frames_and_the_player_shows_what_the_export_shows() {
    let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    if renderer().is_none() {
        return;
    }
    let (Some(blended), Some(repeated)) = (
        frame_blend(),
        slow_motion("20-frame-repeat", RetimeMode::Repeat),
    ) else {
        return;
    };
    let mixed = export_frame(&blended, false);
    let held = export_frame(&repeated, false);
    // L'image mélangée n'est pas l'image répétée : deux images de la mire bougent entre elles.
    let (mean, _) = difference(&mixed, &held);
    assert!(
        mean > 0.05,
        "mélange invisible à l'export (écart moyen {mean})"
    );
    // Le lecteur (pool, image suivante gardée par le décodeur) donne la même image que l'export.
    let mut pool = new_pool();
    let mut viewer = renderer().unwrap();
    let played = viewer_frame(&mut pool, &mut viewer, &blended, false);
    let failures = compare(
        blended.name,
        "lecteur contre export",
        &played,
        &mixed,
        PATH_TOLERANCE,
    );
    assert!(failures.is_empty(), "\n{failures}");
    // Images répétées : rien ne change au lecteur.
    let mut pool = new_pool();
    let played = viewer_frame(&mut pool, &mut viewer, &repeated, false);
    let failures = compare(
        repeated.name,
        "lecteur contre export",
        &played,
        &held,
        PATH_TOLERANCE,
    );
    assert!(failures.is_empty(), "\n{failures}");
}
