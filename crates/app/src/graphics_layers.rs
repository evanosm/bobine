//! Calques dessinés par Bobine (V3) : le texte. Le MÊME code sert au
//! lecteur (`player.rs`) et à l'export (`export.rs`) : à un instant donné, les mêmes pixels
//! partent vers le compositing partagé. C'est ce qui garantit « export = preview ».

use crate::project;
use crate::timeline::Timeline;
use editor_core::graphics::{TextSource, TextStyle};
use editor_core::ids::ClipId;
use editor_core::model::{ClipSource, Project};
use editor_core::playback::{LayerContent, VideoLayer};
use editor_core::text_animators::{AnimatorFrame, PathFrame};
use editor_graphics::{Renderer, TextRequest, UnitLook, raster_scale, reveal_looks, unit_ranges};
use serde::Serialize;
use specta::Type;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// Ce qu'on a envoyé au GPU pour un calque. On ne redessine que si ça change : un titre fixe
/// est dessiné une fois, un titre animé à chaque image de son animation.
#[derive(Debug, Clone, PartialEq)]
enum Sent {
    Text {
        text: TextSource,
        reveal: f32,
        /// Animateurs et tracé évalués (0.3).
        animators: Vec<AnimatorFrame>,
        path: Option<PathFrame>,
        scale: f32,
    },
}

/// Où envoyer une image : le viewer ou le rendu hors écran de l'export.
pub trait Upload {
    /// Image RGBA prémultipliée (texte).
    fn premultiplied(&mut self, key: &str, width: u32, height: u32, pixels: &[u8]);
    /// Vrai si le calque a déjà une image sur le GPU.
    fn has(&self, key: &str) -> bool;
}

/// Taille d'un calque pour la composition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LayerSize {
    /// En pixels de séquence (texte) : pas d'ajustement au cadre.
    Pixels([f32; 2]),
    /// Taille d'origine d'une image : ajustée au cadre comme un média.
    Source(u32, u32),
}

pub struct GraphicLayers {
    /// Créé au premier texte : un projet sans texte ne charge pas les
    /// polices (RAM au repos inchangée).
    renderer: Option<Renderer>,
    sent: HashMap<String, Sent>,
    /// Taille du dernier dessin de chaque calque (elle ne change que si le contenu change).
    sizes: HashMap<String, LayerSize>,
}

impl Default for GraphicLayers {
    fn default() -> Self {
        GraphicLayers::new()
    }
}

impl GraphicLayers {
    pub fn new() -> GraphicLayers {
        GraphicLayers {
            renderer: None,
            sent: HashMap::new(),
            sizes: HashMap::new(),
        }
    }

    /// Vrai si ce calque est un texte, dessiné ici plutôt que par un décodeur.
    pub fn handles(layer: &VideoLayer) -> bool {
        matches!(layer.content, LayerContent::Text { .. })
    }

    /// Prépare un calque à l'instant de `layer` : le dessine si son contenu a changé et
    /// l'envoie à `upload`. Renvoie sa taille, ou `None` si ce n'est pas un calque d'ici.
    pub fn prepare(
        &mut self,
        layer: &VideoLayer,
        timeline: &Timeline,
        upload: &mut dyn Upload,
    ) -> Option<LayerSize> {
        if matches!(layer.content, LayerContent::Text { .. }) {
            self.register_fonts(timeline);
        }
        let key = layer.clip.0.as_str();
        let wanted = match &layer.content {
            LayerContent::Text {
                text,
                reveal,
                animators,
                path,
            } => Sent::Text {
                text: text.clone(),
                reveal: *reveal,
                animators: animators.clone(),
                path: path.clone(),
                scale: raster_scale(layer.raster_scale()),
            },
            LayerContent::Media { .. } => return None,
        };
        let up_to_date = self.sent.get(key) == Some(&wanted) && upload.has(key);
        if !up_to_date {
            let size = self.draw(&wanted, key, upload)?;
            self.sizes.insert(key.to_owned(), size);
            self.sent.insert(key.to_owned(), wanted);
        }
        self.sizes.get(key).copied()
    }

    /// Oublie les calques qui ne sont plus à l'image.
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.sent.retain(|key, _| keep(key));
        self.sizes.retain(|key, _| keep(key));
    }

    /// Vrai si ce calque a été préparé ici (le lecteur ne doit pas le libérer).
    pub fn has(&self, key: &str) -> bool {
        self.sent.contains_key(key)
    }

    fn renderer(&mut self) -> &mut Renderer {
        self.renderer.get_or_insert_with(Renderer::new)
    }

    fn register_fonts(&mut self, timeline: &Timeline) {
        self.register_font_paths(&timeline.fonts);
    }

    fn register_font_paths(&mut self, paths: &[PathBuf]) {
        for path in paths {
            // Un fichier déjà enregistré est ignoré (pas relu).
            self.renderer().fonts.register_file(path);
        }
    }

    fn draw(&mut self, wanted: &Sent, key: &str, upload: &mut dyn Upload) -> Option<LayerSize> {
        match wanted {
            Sent::Text {
                text,
                reveal,
                animators,
                path,
                scale,
            } => {
                let shown = editor_graphics::displayed_text(&text.text, &text.style);
                let units = unit_ranges(&shown, text.style.reveal_unit).len();
                let looks = reveal_looks(
                    *reveal,
                    units,
                    text.style.reveal_effect,
                    text.style.font_size,
                );
                let raster = self.renderer().render_text(&TextRequest {
                    text: &text.text,
                    style: &text.style,
                    looks: &looks,
                    scale: *scale,
                    animators,
                    extent: editor_core::text_animators::extent(&text.animators),
                    path: path.as_ref(),
                });
                upload.premultiplied(key, raster.width, raster.height, &raster.pixels);
                Some(LayerSize::Pixels([raster.size.0, raster.size.1]))
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// IPC : tailles des calques dessinés (test de position du viewer, poignées) et polices
// ---------------------------------------------------------------------------------------

/// Moteur de mesure, partagé par les commandes IPC (un autre moteur dessine dans le lecteur).
#[derive(Default)]
pub struct GraphicsState(pub Mutex<Option<GraphicLayers>>);

/// Taille d'un clip texte de la séquence active, en pixels de séquence.
#[derive(Debug, Clone, Serialize, Type)]
pub struct GraphicSize {
    pub clip: ClipId,
    pub width: f32,
    pub height: f32,
}

/// Polices proposées dans le sélecteur.
#[derive(Debug, Clone, Serialize, Type)]
pub struct FontList {
    /// Jeu OFL embarqué (le même rendu sur toutes les machines).
    pub embedded: Vec<String>,
    /// Polices importées dans le projet.
    pub project: Vec<String>,
    /// Polices installées sur ce système.
    pub system: Vec<String>,
}

fn with_engine<T>(app: &AppHandle, f: impl FnOnce(&mut GraphicLayers, &Project) -> T) -> T {
    let project = project::current_project(app);
    let state = app.state::<GraphicsState>();
    // Un verrou empoisonné (panique d'un autre appel) reste utilisable : on reprend la donnée.
    let mut guard = state.0.lock().unwrap_or_else(|e| e.into_inner());
    let engine = guard.get_or_insert_with(GraphicLayers::new);
    // Polices du projet : seulement s'il y en a (sinon le moteur n'est pas créé pour rien).
    if !project.fonts.is_empty() {
        let fonts: Vec<PathBuf> = project.fonts.iter().map(PathBuf::from).collect();
        engine.register_font_paths(&fonts);
    }
    f(engine, &project)
}

/// Tailles des clips texte de la séquence active (texte entièrement révélé).
#[tauri::command]
#[specta::specta]
pub async fn measure_graphics(app: AppHandle) -> Vec<GraphicSize> {
    // La première mesure lit la base des polices du système : hors du thread principal.
    tauri::async_runtime::spawn_blocking(move || {
        with_engine(&app, |engine, project| {
            let Some(sequence) = project.active() else {
                return Vec::new();
            };
            sequence
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .filter_map(|clip| {
                    let (width, height) = match &clip.source {
                        ClipSource::Text(text) => {
                            // Même taille que le dessin : marge des animateurs, tracé au début
                            // du clip (0.3).
                            let path = text.path.as_ref().map(|p| {
                                editor_core::text_animators::evaluate_path(
                                    p,
                                    editor_core::Flicks::ZERO,
                                )
                            });
                            engine.renderer().measure_text_with(
                                &text.text,
                                &text.style,
                                editor_core::text_animators::extent(&text.animators),
                                path.as_ref(),
                            )
                        }
                        ClipSource::Media { .. } | ClipSource::Null => {
                            return None;
                        }
                    };
                    Some(GraphicSize {
                        clip: clip.id.clone(),
                        width,
                        height,
                    })
                })
                .collect()
        })
    })
    .await
    .unwrap_or_default()
}

/// Aperçu d'une animation de texte (0.3, préréglages de titres) : `frames` images réparties
/// de 0 à `duration`, dessinées par le MÊME moteur que le lecteur, `height` pixels de haut au
/// plus. RGBA à alpha droit, en base64. Liste vide si les animateurs ou le style sont invalides.
#[tauri::command]
#[specta::specta]
pub async fn preview_text_animation(
    text: String,
    // `None` : le style par défaut d'un texte (galerie de la bibliothèque, aucun texte posé).
    style: Option<TextStyle>,
    animators: Vec<editor_core::text_animators::TextAnimator>,
    duration: editor_core::Flicks,
    frames: u32,
    height: u32,
    app: AppHandle,
) -> Vec<crate::library::Thumbnail> {
    use editor_core::text_animators::{active_animators, animators_problem, extent};
    let style = style.unwrap_or_default();
    if animators_problem(&animators).is_some()
        || editor_core::graphics::validate_text_style(&style).is_err()
        || text.chars().count() > 200
    {
        return Vec::new();
    }
    let frames = frames.clamp(1, 24);
    let height = height.clamp(16, 256) as f32;
    tauri::async_runtime::spawn_blocking(move || {
        with_engine(&app, |engine, _| {
            let renderer = engine.renderer();
            let reach = extent(&animators);
            let (_, layer_height) = renderer.measure_text_with(&text, &style, reach, None);
            let scale = (height / layer_height.max(1.0)).min(1.0);
            let shown = editor_graphics::displayed_text(&text, &style);
            let units = unit_ranges(&shown, style.reveal_unit).len();
            let looks = vec![UnitLook::SHOWN; units];
            (0..frames)
                .map(|i| {
                    let span = duration.0.max(0);
                    let at =
                        editor_core::Flicks(span * i64::from(i) / i64::from(frames.max(2) - 1));
                    let evaluated = active_animators(&animators, at);
                    let raster = renderer.render_text(&TextRequest {
                        text: &text,
                        style: &style,
                        looks: &looks,
                        scale,
                        animators: &evaluated,
                        extent: reach,
                        path: None,
                    });
                    let mut pixels = raster.pixels;
                    // L'UI attend un alpha droit (ImageData) : on défait la prémultiplication.
                    for p in pixels.chunks_mut(4) {
                        if p[3] > 0 && p[3] < 255 {
                            for c in 0..3 {
                                p[c] = ((u32::from(p[c]) * 255) / u32::from(p[3])).min(255) as u8;
                            }
                        }
                    }
                    crate::library::Thumbnail {
                        width: raster.width,
                        height: raster.height,
                        rgba_base64: crate::library::base64(&pixels),
                    }
                })
                .collect()
        })
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
#[specta::specta]
pub async fn list_fonts(app: AppHandle) -> FontList {
    tauri::async_runtime::spawn_blocking(move || {
        with_engine(&app, |engine, _| FontList {
            embedded: editor_graphics::embedded_families()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            project: engine.renderer().fonts.project_families(),
            system: engine.renderer().fonts.system_families(),
        })
    })
    .await
    .unwrap_or(FontList {
        embedded: Vec::new(),
        project: Vec::new(),
        system: Vec::new(),
    })
}

/// Déterminisme (critère de V3) : un texte animé, composé par le compositing
/// partagé, donnent exactement les mêmes pixels qu'on y arrive image après image (lecture) ou
/// directement (export, ou seek dans le viewer). Ignoré sans GPU.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use crate::player::layer_draw;
    use editor_core::command::{AddTextClip, AddTrack, SetKeyframe, SetSequenceSettings};
    use editor_core::graphics::{RevealEffect, TextStylePatch};
    use editor_core::ids::{ProjectId, SequenceId, TrackId};
    use editor_core::model::{PropPath, PropValue, TrackKind, Vec2};
    use editor_core::playback::video_layers_at;
    use editor_core::{Command, Editor, Flicks, Origin, Rational, Transaction};
    use editor_render::OffscreenRenderer;

    struct Sink<'a>(&'a mut editor_render::Compositor);

    impl Upload for Sink<'_> {
        fn premultiplied(&mut self, key: &str, width: u32, height: u32, pixels: &[u8]) {
            self.0.upload_rgba_premultiplied(key, width, height, pixels);
        }
        fn has(&self, key: &str) -> bool {
            self.0.has_layer(key)
        }
    }

    fn timeline() -> Timeline {
        Timeline::from_project(&title_editor().project().clone(), &HashMap::new()).unwrap()
    }

    /// Un titre animé au-dessus d'un rectangle, en 1080 × 1920.
    fn title_editor() -> Editor {
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let style = TextStylePatch {
            font_size: Some(120.0),
            uppercase: Some(true),
            reveal_effect: Some(RevealEffect::Pop),
            stroke: Some(editor_core::graphics::StrokeStyle {
                enabled: true,
                color: "#000000".into(),
                width: 8.0,
            }),
            ..Default::default()
        };
        let key = |time, value| {
            Command::SetKeyframe(SetKeyframe {
                clip: ClipId::new("t"),
                prop: PropPath::TextReveal,
                time,
                value: PropValue::Number(value),
                easing: None,
            })
        };
        editor
            .dispatch(&Transaction {
                label: "test".into(),
                origin: Origin::User,
                commands: vec![
                    Command::SetSequenceSettings(SetSequenceSettings {
                        width: Some(1080),
                        height: Some(1920),
                        fps: Some(Rational::new_unchecked(30, 1)),
                        auto_settings: None,
                        conform: None,
                        micro_fades: None,
                    }),
                    Command::AddTrack(AddTrack {
                        id: TrackId::new("v2"),
                        kind: TrackKind::Video,
                        index: Some(0),
                        name: None,
                    }),
                    Command::AddTextClip(AddTextClip {
                        id: ClipId::new("t"),
                        track: TrackId::new("v2"),
                        at: Flicks::ZERO,
                        duration: None,
                        text: "ceci est un test".into(),
                        style: Some(style),
                        position: None,
                        mode: None,
                    }),
                    key(Flicks::ZERO, 0.0),
                    key(Flicks::from_seconds(1), 1.0),
                ],
            })
            .unwrap();
        editor
    }

    fn render(
        renderer: &mut OffscreenRenderer,
        graphics: &mut GraphicLayers,
        timeline: &Timeline,
        frame: i64,
    ) -> Vec<u8> {
        let time = Flicks::from_frame(frame, timeline.sequence.fps);
        let layers = video_layers_at(&timeline.sequence, time);
        let mut draws = Vec::new();
        for layer in &layers {
            let mut sink = Sink(renderer.compositor());
            let size = graphics.prepare(layer, timeline, &mut sink).unwrap();
            draws.push(layer_draw(layer, size));
        }
        renderer
            .render((1080, 1920), [1.0, 1.0], &draws)
            .unwrap()
            .to_vec()
    }

    #[test]
    fn an_animated_title_renders_the_same_pixels_in_playback_and_in_export() {
        // Un test GPU à la fois (voir `GPU_TESTS`).
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut playback) = OffscreenRenderer::new(540, 960, false) else {
            eprintln!("pas de GPU : test ignoré");
            return;
        };
        let mut export = OffscreenRenderer::new(540, 960, false).unwrap();
        let timeline = timeline();
        // Lecture : toutes les images de 0 à 12 (le moteur garde ses dessins d'une image à
        // l'autre) ; export : directement l'image 12, avec un autre moteur.
        let mut played = GraphicLayers::new();
        let mut last = Vec::new();
        for frame in 0..=12 {
            last = render(&mut playback, &mut played, &timeline, frame);
        }
        let exported = render(&mut export, &mut GraphicLayers::new(), &timeline, 12);
        assert_eq!(last.len(), exported.len());
        assert!(last == exported, "les pixels diffèrent");
        // Le texte est bien là (pas une image noire).
        let lit = exported.chunks(4).filter(|p| p[0] > 200).count();
        assert!(lit > 1000, "{lit}");
    }

    /// 0.3 : un titre avec un animateur par lettre (décalage, rotation, flou, couleur, plage qui
    /// glisse en keyframes) et des contours multiples donne les mêmes pixels en lecture et en export.
    #[test]
    fn a_title_with_text_animators_renders_the_same_pixels_in_playback_and_in_export() {
        use editor_core::command::SetTextAnimators;
        use editor_core::model::{Animatable, Easing, Keyframe};
        use editor_core::text_animators::{SelectorShape, TextAnimator};
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut playback) = OffscreenRenderer::new(540, 960, false) else {
            eprintln!("pas de GPU : test ignoré");
            return;
        };
        let mut export = OffscreenRenderer::new(540, 960, false).unwrap();
        let mut editor = title_editor();
        let mut a = TextAnimator::new("a1");
        a.shape = SelectorShape::RampDown;
        a.end = Animatable::Static(30.0);
        a.offset = Animatable::Keyframed(vec![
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
        a.opacity = Animatable::Static(0.0);
        a.position = Animatable::Static(Vec2 { x: 0.0, y: 80.0 });
        a.rotation = Animatable::Static(-20.0);
        a.blur = Animatable::Static(8.0);
        a.fill = Some("#FF3355".into());
        editor
            .dispatch(&Transaction {
                label: "test".into(),
                origin: Origin::User,
                commands: vec![Command::SetTextAnimators(SetTextAnimators {
                    clip: ClipId::new("t"),
                    animators: vec![a],
                })],
            })
            .unwrap();
        let timeline = Timeline::from_project(&editor.project().clone(), &HashMap::new()).unwrap();
        let mut played = GraphicLayers::new();
        let mut last = Vec::new();
        for frame in 0..=12 {
            last = render(&mut playback, &mut played, &timeline, frame);
        }
        let exported = render(&mut export, &mut GraphicLayers::new(), &timeline, 12);
        assert!(last == exported, "les pixels diffèrent");
        let lit = exported.chunks(4).filter(|p| p[0] > 200).count();
        assert!(lit > 1000, "{lit}");
    }
}
