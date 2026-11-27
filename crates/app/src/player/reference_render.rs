//! T4 : images de référence du rendu. Onze montages types sont rendus hors écran par le chemin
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
//! `BOBINE_UPDATE_REFERENCES=1 cargo test -p editor-app reference_render`, puis regarder les PNG.
//! Sans GPU, les tests le disent et s'arrêtent sans échouer.
#![allow(clippy::unwrap_used)] // code de test

use crate::export::{ExportFrames, yuv_color};
use crate::graphics_layers::{GraphicLayers, LayerSize, Upload};
use crate::media_tasks::ProxySource;
use crate::player::layer_draw;
use crate::timeline::Timeline;
use crate::video_pool::{ClipFrame, VideoPool, zero_copy_enabled};
use editor_core::command::*;
use editor_core::crop::CropPatch;
use editor_core::graphics::{StrokeStyle, TextStylePatch};
use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId, TransitionId};
use editor_core::model::{
    Animatable, Easing, Keyframe, Project, PropPath, PropValue, TrackKind, Vec2,
};
use editor_core::playback::video_layers_at;
use editor_core::text_animators::{SelectorShape, TextAnimator};
use editor_core::transitions::TransitionKind;
use editor_core::{Command, Editor, Flicks, Origin, Rational, Transaction};
use editor_media::{PixelLayout, VideoFrame};
use editor_render::{Compositor, LayerDraw, OffscreenRenderer, YuvFrame};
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
            time: Flicks::ZERO,
            value: -30.0,
            easing: Easing::Linear,
        },
        Keyframe {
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
    let layers = video_layers_at(&timeline.sequence, case.time);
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
        .filter(|l| !GraphicLayers::handles(l))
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
    let mut graphics = GraphicLayers::new();
    let mut draws = Vec::new();
    for layer in &layers {
        let size = if GraphicLayers::handles(layer) {
            graphics
                .prepare(layer, timeline, &mut Sink(renderer.compositor()))
                .unwrap()
        } else {
            let info = &timeline.source(layer.media().unwrap()).unwrap().info;
            LayerSize::Source(info.width, info.height)
        };
        draws.push(layer_draw(layer, size));
    }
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
        "editor-app-reference-{}.{}",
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
             `BOBINE_UPDATE_REFERENCES=1 cargo test -p editor-app reference_render`, \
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
        .any(|l| !GraphicLayers::handles(l));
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
    let cases: [(BuildCase, bool); 11] = [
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
    ];
    let mut failures = String::new();
    for (build, with_proxy) in cases {
        if let Some(case) = build() {
            failures += &check(&case, with_proxy);
        }
    }
    assert!(failures.is_empty(), "\n{failures}");
}
