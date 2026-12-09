//! Calques dessinés par Bobine (V3) : le texte, et les formes (0.6-B). Le MÊME code sert au
//! lecteur (`player.rs`) et à l'export (`export.rs`) : à un instant donné, les mêmes pixels
//! partent vers le compositing partagé. C'est ce qui garantit « export = preview ».

use crate::project;
use crate::svg_layers::{SvgLayers, fit_scale, svg_raster_scale};
use crate::timeline::Timeline;
use editor_core::autolayout::LayoutMeasure;
use editor_core::graphics::{TextSource, TextStyle, TextStylePatch};
use editor_core::groups::ClipSize;
use editor_core::ids::{ClipId, MediaId};
use editor_core::model::{Clip, ClipSource, Project, Vec2};
use editor_core::{Command, Transaction};

use editor_core::masks::MaskFrame;
use editor_core::playback::{LayerContent, VideoLayer};
use editor_core::shapes::ShapeFrame;
use editor_core::text_animators::{AnimatorFrame, PathFrame};
use editor_graphics::{
    MaskRenderer, Renderer, ShapeRenderer, TextRequest, UnitLook, mask_scale, raster_scale,
    reveal_looks, unit_ranges,
};
use editor_render::LayerDraw;
use serde::Serialize;
use specta::Type;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// Ce qu'on a envoyé au GPU pour un calque. On ne redessine que si ça change : un titre fixe
/// est dessiné une fois, un titre animé à chaque image de son animation.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)] // un seul `Sent` par calque : la taille ne compte pas
enum Sent {
    Text {
        text: TextSource,
        reveal: f32,
        /// Animateurs et tracé évalués (0.3).
        animators: Vec<AnimatorFrame>,
        path: Option<PathFrame>,
        scale: f32,
    },
    /// Forme évaluée (0.6-B) : redessinée seulement si sa géométrie, ses peintures ou son trim
    /// changent (un comportement ou une keyframe de position ne la redessinent pas).
    Shape { frame: ShapeFrame, scale: f32 },
    /// SVG (0.6-D) : tout le fichier ou un calque, à la taille en pixels voulue.
    Vector {
        path: PathBuf,
        layer: Option<u32>,
        width: u32,
        height: u32,
    },
    /// Composition HyperFrames (0.9) : une image de son rendu en cache, ou de son aperçu en
    /// direct (`live`) tant que ce rendu manque.
    Composition {
        file: PathBuf,
        frame: i64,
        live: bool,
    },
}

/// Mesures de l'autolayout (0.6-G) : texte par le moteur de ce `GraphicLayers`, médias par la
/// timeline. Lecteur et export s'en servent de la même façon (`video_layers_measured`).
pub struct TimelineMeasure<'a> {
    graphics: &'a mut GraphicLayers,
    timeline: &'a Timeline,
}

impl LayoutMeasure for TimelineMeasure<'_> {
    fn text_size(&mut self, clip: &Clip, text: &TextSource) -> Option<Vec2> {
        Some(self.graphics.text_size(&clip.id, text))
    }

    fn text_baseline(&mut self, clip: &Clip, text: &TextSource) -> Option<f32> {
        Some(self.graphics.text_baseline(&clip.id, text))
    }

    fn media_size(&mut self, media: &MediaId) -> Option<(u32, u32)> {
        let info = &self.timeline.source(media)?.info;
        Some((info.width, info.height))
    }
}

/// Où envoyer une image : le viewer ou le rendu hors écran de l'export.
pub trait Upload {
    /// Image RGBA prémultipliée (texte).
    fn premultiplied(&mut self, key: &str, width: u32, height: u32, pixels: &[u8]);
    /// Vrai si le calque a déjà une image sur le GPU.
    fn has(&self, key: &str) -> bool;
    /// Image d'alpha des masques d'un calque (0.6).
    fn mask(&mut self, key: &str, width: u32, height: u32, alpha: &[u8]);
    /// Vrai si le calque a déjà une image de masques sur le GPU.
    fn has_mask(&self, key: &str) -> bool;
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
    /// Créé à la première forme (sans police).
    shapes: Option<ShapeRenderer>,
    sent: HashMap<String, Sent>,
    /// Taille du dernier dessin de chaque calque (elle ne change que si le contenu change).
    sizes: HashMap<String, LayerSize>,
    /// Taille de chaque texte pour l'autolayout (0.6-G), avec le texte et le style mesurés.
    text_sizes: HashMap<String, (String, TextStyle, Vec2, f32)>,
    /// Images vectorielles (0.6-D) : fichiers lus et images par taille.
    svgs: SvgLayers,
    /// Masques (0.6) : moteur créé au premier masque, et ce qui a été envoyé par calque.
    masks: Option<MaskRenderer>,
    sent_masks: HashMap<String, SentMask>,
    /// Rendus de compositions (0.9) ouverts, par fichier du cache.
    videos: HashMap<PathBuf, editor_media::RgbaVideo>,
    /// Lecteur (`live`) : les rendus manquants se font en arrière-plan, jamais attendus.
    live: bool,
}

/// Masques envoyés pour un calque : redessinés seulement s'ils changent.
#[derive(Debug, Clone, PartialEq)]
struct SentMask {
    masks: Vec<MaskFrame>,
    base: (f32, f32),
    scale: f32,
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
            shapes: None,
            sent: HashMap::new(),
            sizes: HashMap::new(),
            text_sizes: HashMap::new(),
            svgs: SvgLayers::default(),
            masks: None,
            sent_masks: HashMap::new(),
            videos: HashMap::new(),
            live: false,
        }
    }

    /// Pour le lecteur : les SVG sont lus et rastérisés sur un fil à part, jamais sur celui du
    /// rendu. L'export garde `new` (il attend la bonne échelle : mêmes pixels à chaque fois).
    pub fn live() -> GraphicLayers {
        GraphicLayers {
            svgs: SvgLayers::in_background(),
            live: true,
            ..GraphicLayers::new()
        }
    }

    /// Vrai si une image de SVG demandée n'est pas encore prête (le lecteur repasse bientôt).
    pub fn pending(&self) -> bool {
        self.svgs.pending()
    }

    /// Lecteur : fait lire en arrière-plan les SVG de la timeline (polices comprises).
    pub fn preload_vectors(&mut self, timeline: &Timeline) {
        self.svgs.preload(
            timeline
                .media
                .values()
                .filter(|m| m.vector)
                .map(|m| m.path.as_path()),
        );
    }

    /// Vrai si ce calque est un texte, une forme ou un SVG, dessiné ici plutôt que par un
    /// décodeur.
    pub fn handles(layer: &VideoLayer, timeline: &Timeline) -> bool {
        match &layer.content {
            LayerContent::Text { .. } | LayerContent::Shape(_) => true,
            LayerContent::Media { media, .. } => timeline
                .source(media)
                .is_some_and(|s| s.vector || s.composition),
            LayerContent::Adjustment => false,
        }
    }

    /// Ce qu'il faut dessiner d'un SVG (0.6-D) pour le montrer net à l'échelle de `layer`, et
    /// la taille du calque : tout le SVG est ajusté au cadre comme une image ; un calque seul
    /// (`svg_layer`) a sa taille propre en pixels de séquence, centré sur la position du clip.
    fn vector_wanted(
        &mut self,
        layer: &VideoLayer,
        timeline: &Timeline,
    ) -> Option<(Sent, LayerSize)> {
        let LayerContent::Media {
            media, svg_layer, ..
        } = &layer.content
        else {
            return None;
        };
        let source = timeline.source(media).filter(|s| s.vector)?;
        let (w, h) = (source.info.width, source.info.height);
        let sequence = (timeline.sequence.width, timeline.sequence.height);
        let fit = fit_scale(sequence, (w, h));
        let scale = fit * svg_raster_scale(layer.raster_scale());
        let side = |v: f32| (v * scale).ceil().max(1.0) as u32;
        let (width, height, size) = match svg_layer {
            None => (side(w as f32), side(h as f32), LayerSize::Source(w, h)),
            Some(index) => {
                let [_, _, bw, bh] = self.svgs.svg(&source.path)?.layer_bounds(*index)?;
                (side(bw), side(bh), LayerSize::Pixels([bw * fit, bh * fit]))
            }
        };
        let sent = Sent::Vector {
            path: source.path.clone(),
            layer: *svg_layer,
            width,
            height,
        };
        Some((sent, size))
    }

    /// Taille d'un calque de SVG seul (pixels de séquence), pour l'overlay du viewer.
    fn svg_layer_size(
        &mut self,
        path: &std::path::Path,
        index: u32,
        fit: f32,
    ) -> Option<(f32, f32)> {
        let [_, _, bw, bh] = self.svgs.svg(path)?.layer_bounds(index)?;
        Some((bw * fit, bh * fit))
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
        if let Some(size) = self.prepare_composition(layer, timeline, upload) {
            return size;
        }
        if matches!(layer.content, LayerContent::Media { .. }) {
            let (wanted, size) = self.vector_wanted(layer, timeline)?;
            if self.sent.get(key) != Some(&wanted) || !upload.has(key) {
                let Sent::Vector {
                    path,
                    layer: svg_layer,
                    width,
                    height,
                } = &wanted
                else {
                    return None;
                };
                match self.svgs.raster(path, *svg_layer, *width, *height) {
                    Some(raster) => {
                        upload.premultiplied(key, raster.width, raster.height, &raster.pixels);
                        self.sent.insert(key.to_owned(), wanted);
                    }
                    // Lecteur, image pas encore prête : celle d'une autre échelle reste au GPU
                    // (la taille du calque n'en dépend pas), sinon rien n'est dessiné.
                    None => {
                        let shown = matches!(
                            self.sent.get(key),
                            Some(Sent::Vector { path: p, layer: l, .. })
                                if p == path && l == svg_layer
                        ) && upload.has(key);
                        if !shown {
                            return None;
                        }
                    }
                }
            }
            self.sizes.insert(key.to_owned(), size);
            return Some(size);
        }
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
            LayerContent::Shape(frame) => Sent::Shape {
                frame: frame.clone(),
                scale: raster_scale(layer.raster_scale()),
            },
            LayerContent::Media { .. } | LayerContent::Adjustment => return None,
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
        self.sent_masks.retain(|key, _| keep(key));
        // Un rendu de composition reste ouvert tant qu'un calque à l'image le montre.
        let sent = &self.sent;
        self.videos.retain(|file, _| {
            sent.values()
                .any(|s| matches!(s, Sent::Composition { file: f, .. } if f == file))
        });
    }

    /// Composition HyperFrames (0.9) : l'image de son rendu en cache à l'instant du calque,
    /// ajustée au cadre comme un média. Au lecteur, tant que ce rendu manque, l'image de l'aperçu
    /// en direct (`hf_live`, demi-résolution, même placement). `None` si `layer` n'en est pas
    /// une ; `Some(None)` si aucune image n'est encore prête (rien n'est dessiné).
    fn prepare_composition(
        &mut self,
        layer: &VideoLayer,
        timeline: &Timeline,
        upload: &mut dyn Upload,
    ) -> Option<Option<LayerSize>> {
        let LayerContent::Media {
            media, source_time, ..
        } = &layer.content
        else {
            return None;
        };
        let source = timeline.source(media).filter(|s| s.composition)?;
        let key = layer.clip.0.as_str();
        let values = crate::compositions::clip_values(timeline, &layer.clip);
        let Some(file) = crate::compositions::cache_file(&source.path, values) else {
            return Some(None);
        };
        let frame = crate::compositions::frame_at(*source_time, source.info.fps);
        let size = LayerSize::Source(source.info.width, source.info.height);
        let cached = self.videos.contains_key(&file) || file.is_file();
        if !cached && self.live {
            // Rendu demandé en arrière-plan ; en attendant, l'aperçu en direct.
            crate::compositions::request(&source.path, values, &file);
            let Some((image, shown)) = crate::hf_live::frame(&file, &source.path, frame) else {
                return Some(None);
            };
            let wanted = Sent::Composition {
                file,
                frame: shown,
                live: true,
            };
            if self.sent.get(key) != Some(&wanted) || !upload.has(key) {
                upload.premultiplied(key, image.width, image.height, &image.pixels);
                self.sent.insert(key.to_owned(), wanted);
            }
            self.sizes.insert(key.to_owned(), size);
            return Some(Some(size));
        }
        let wanted = Sent::Composition {
            file: file.clone(),
            frame,
            live: false,
        };
        if self.sent.get(key) != Some(&wanted) || !upload.has(key) {
            if !self.videos.contains_key(&file) {
                // Export : rendu attendu.
                if !file.is_file() && !crate::compositions::ensure(&source.path, values, &file) {
                    return Some(None);
                }
                match editor_media::RgbaVideo::open(&file) {
                    Ok(video) => self.videos.insert(file.clone(), video),
                    Err(e) => {
                        tracing::warn!(error = %e, "rendu de composition illisible");
                        return Some(None);
                    }
                };
            }
            let image = match self.videos.get_mut(&file).map(|v| v.frame(frame)) {
                Some(Ok(image)) => image,
                Some(Err(e)) => {
                    tracing::warn!(error = %e, "image de composition non décodée");
                    return Some(None);
                }
                None => return Some(None),
            };
            upload.premultiplied(key, image.width, image.height, &image.pixels);
            self.sent.insert(key.to_owned(), wanted);
        }
        self.sizes.insert(key.to_owned(), size);
        Some(Some(size))
    }

    /// Masques (0.6) des calques à composer : dessinés s'ils ont changé, envoyés à `upload`, puis
    /// `draw.mask` posé. Taille du masque = taille du calque à l'échelle 1 en pixels de séquence
    /// (média ajusté au cadre, dessin à sa taille, calque d'effets = le cadre). Le lecteur, l'export
    /// et les images de référence appellent ce même code après avoir rempli `draws`.
    pub fn prepare_masks(
        &mut self,
        layers: &[VideoLayer],
        draws: &mut [LayerDraw],
        canvas: (u32, u32),
        upload: &mut dyn Upload,
    ) {
        for draw in draws.iter_mut() {
            let Some(layer) = layers.iter().find(|l| l.clip.0 == draw.key) else {
                continue;
            };
            if layer.masks.is_empty() {
                continue;
            }
            let (cw, ch) = (canvas.0.max(1) as f32, canvas.1.max(1) as f32);
            // Ajustement de la source au cadre (1 pour un texte, une forme) : pour les masques
            // qui suivent un clip, ramenés dans le repère du calque.
            let (base, fit) = if draw.adjustment {
                ((cw, ch), 1.0)
            } else if let Some(px) = draw.pixel_size {
                ((px[0], px[1]), 1.0)
            } else {
                let (sw, sh) = (
                    draw.source_size.0.max(1) as f32,
                    draw.source_size.1.max(1) as f32,
                );
                let fit = (cw / sw).min(ch / sh);
                ((sw * fit, sh * fit), fit)
            };
            let masks = editor_core::masks::place_followed(layer, fit, draw.adjustment);
            // Échelle arrondie au quart (`raster_scale`) : un zoom animé ne redessine pas à chaque image.
            let wanted = if draw.adjustment {
                1.0
            } else {
                raster_scale(layer.raster_scale())
            };
            let sent = SentMask {
                masks: masks.clone(),
                base,
                scale: mask_scale(&masks, base, wanted),
            };
            let key = draw.key.as_str();
            if self.sent_masks.get(key) != Some(&sent) || !upload.has_mask(key) {
                let raster = self.masks.get_or_insert_with(MaskRenderer::new).render(
                    &sent.masks,
                    sent.base,
                    sent.scale,
                );
                upload.mask(key, raster.width, raster.height, &raster.alpha);
                self.sent_masks.insert(key.to_owned(), sent);
            }
            draw.mask = true;
        }
    }

    /// Vrai si ce calque a été préparé ici (le lecteur ne doit pas le libérer).
    pub fn has(&self, key: &str) -> bool {
        self.sent.contains_key(key)
    }

    /// Taille d'un texte entièrement révélé, sans marge d'animateur (autolayout, 0.6-G).
    pub fn text_size(&mut self, clip: &ClipId, text: &TextSource) -> Vec2 {
        self.text_metrics(clip, text).0
    }

    /// Ligne de base de la première ligne d'un texte, depuis le milieu de son bloc (alignement
    /// « ligne de base » de l'autolayout).
    pub fn text_baseline(&mut self, clip: &ClipId, text: &TextSource) -> f32 {
        self.text_metrics(clip, text).1
    }

    /// Taille et ligne de base d'un texte, mesurées une fois par contenu : à chaque image, seule
    /// la comparaison du texte et du style coûte.
    fn text_metrics(&mut self, clip: &ClipId, text: &TextSource) -> (Vec2, f32) {
        if let Some((content, style, size, baseline)) = self.text_sizes.get(&clip.0)
            && *content == text.text
            && *style == text.style
        {
            return (*size, *baseline);
        }
        let (width, height) = self.renderer().measure_text(&text.text, &text.style);
        let baseline = self.renderer().measure_baseline(&text.text, &text.style);
        let size = Vec2 {
            x: width,
            y: height,
        };
        self.text_sizes.insert(
            clip.0.clone(),
            (text.text.clone(), text.style.clone(), size, baseline),
        );
        (size, baseline)
    }

    /// Les mesures de l'autolayout pour cette timeline (lecteur, export : le même code).
    pub fn measure<'a>(&'a mut self, timeline: &'a Timeline) -> TimelineMeasure<'a> {
        self.register_fonts(timeline);
        TimelineMeasure {
            graphics: self,
            timeline,
        }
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
                    extent: editor_core::captions::text_extent(text),
                    path: path.as_ref(),
                });
                upload.premultiplied(key, raster.width, raster.height, &raster.pixels);
                Some(LayerSize::Pixels([raster.size.0, raster.size.1]))
            }
            Sent::Shape { frame, scale } => {
                let raster = self
                    .shapes
                    .get_or_insert_with(ShapeRenderer::new)
                    .render(frame, *scale);
                upload.premultiplied(key, raster.width, raster.height, &raster.pixels);
                Some(LayerSize::Pixels([raster.size.0, raster.size.1]))
            }
            // Préparés à part (`prepare`) : jamais ici.
            Sent::Vector { .. } | Sent::Composition { .. } => None,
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
                                editor_core::captions::text_extent(text),
                                path.as_ref(),
                            )
                        }
                        // Forme (0.6-B) : taille du calque au début du clip (l'overlay du
                        // viewer la recalcule à chaque instant, `project/shapes.ts`).
                        ClipSource::Shape(shape) => {
                            let frame =
                                editor_core::shapes::shape_at(shape, editor_core::Flicks::ZERO);
                            let (hx, hy) = editor_graphics::shape_half_extent(&frame);
                            (2.0 * hx, 2.0 * hy)
                        }
                        // Calque d'un SVG (0.6-D) : sa taille propre (le SVG entier est
                        // ajusté au cadre comme une image, l'UI le sait).
                        ClipSource::Media { id } => {
                            let index = clip.props.svg_layer?;
                            let asset = project.asset(id).filter(|a| a.vector.is_some())?;
                            let info = asset.info.as_ref()?;
                            let fit = fit_scale(
                                (sequence.width, sequence.height),
                                (info.width, info.height),
                            );
                            engine.svg_layer_size(std::path::Path::new(&asset.path), index, fit)?
                        }
                        // Caméra, calque d'effets (0.6) : lots C et F.
                        ClipSource::Null
                        | ClipSource::Camera
                        | ClipSource::Adjustment
                        | ClipSource::Group(_) => {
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

// ---------------------------------------------------------------------------------------
// Autolayout (0.6-G) : places des enfants pour l'overlay du viewer, tailles des textes pour
// les commandes qui groupent ou dégroupent
// ---------------------------------------------------------------------------------------

/// Mesures du moteur partagé (IPC) : textes par ce moteur, médias par le projet.
struct ProjectMeasure<'a> {
    engine: &'a mut GraphicLayers,
    project: &'a Project,
}

impl LayoutMeasure for ProjectMeasure<'_> {
    fn text_size(&mut self, clip: &Clip, text: &TextSource) -> Option<Vec2> {
        Some(self.engine.text_size(&clip.id, text))
    }

    fn text_baseline(&mut self, clip: &Clip, text: &TextSource) -> Option<f32> {
        Some(self.engine.text_baseline(&clip.id, text))
    }

    fn media_size(&mut self, media: &MediaId) -> Option<(u32, u32)> {
        let info = self.project.asset(media)?.info.as_ref()?;
        Some((info.width, info.height))
    }
}

/// Place d'un enfant rangé : décalage de son origine (ajouté à sa position, avant le repère du
/// groupe), pixels de séquence.
#[derive(Debug, Clone, Serialize, Type)]
pub struct LayoutOffset {
    pub clip: ClipId,
    pub x: f32,
    pub y: f32,
}

/// Mises en page de la séquence active à un instant : le MÊME calcul que le rendu.
#[derive(Debug, Clone, Serialize, Type)]
pub struct LayoutBoxes {
    pub offsets: Vec<LayoutOffset>,
    /// Taille de la boîte de chaque groupe.
    pub groups: Vec<GraphicSize>,
}

/// Places des enfants rangés et boîtes des groupes à `time` (overlay du viewer : l'UI ne
/// refait pas le calcul).
#[tauri::command]
#[specta::specta]
pub async fn layout_boxes(time: editor_core::Flicks, app: AppHandle) -> LayoutBoxes {
    tauri::async_runtime::spawn_blocking(move || {
        with_engine(&app, |engine, project| {
            let Some(sequence) = project.active() else {
                return LayoutBoxes {
                    offsets: Vec::new(),
                    groups: Vec::new(),
                };
            };
            let mut measure = ProjectMeasure { engine, project };
            let layouts = editor_core::autolayout::layouts_at(sequence, time, &mut measure);
            LayoutBoxes {
                offsets: layouts
                    .offsets
                    .into_iter()
                    .map(|(clip, v)| LayoutOffset {
                        clip,
                        x: v.x,
                        y: v.y,
                    })
                    .collect(),
                groups: layouts
                    .sizes
                    .into_iter()
                    .map(|(clip, v)| GraphicSize {
                        clip,
                        width: v.x,
                        height: v.y,
                    })
                    .collect(),
            }
        })
    })
    .await
    .unwrap_or(LayoutBoxes {
        offsets: Vec::new(),
        groups: Vec::new(),
    })
}

/// Remplit les tailles des textes des commandes qui groupent ou dégroupent (`text_sizes`) :
/// `apply` reste pur (aucune police lue pendant une commande) et le journal rejoue la
/// transaction telle qu'elle a été appliquée, tailles comprises.
pub fn with_text_sizes(app: &AppHandle, transaction: &Transaction) -> Option<Transaction> {
    let wants = transaction.commands.iter().any(|c| match c {
        Command::AddGroup(g) => g.text_sizes.is_empty(),
        Command::Ungroup(u) => u.text_sizes.is_empty(),
        _ => false,
    });
    if !wants {
        return None;
    }
    let sizes = with_engine(app, |engine, project| {
        let Some(sequence) = project.active() else {
            return Vec::new();
        };
        sequence
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .filter_map(|clip| match &clip.source {
                ClipSource::Text(text) => {
                    let size = engine.text_size(&clip.id, text);
                    Some(ClipSize {
                        clip: clip.id.clone(),
                        width: size.x,
                        height: size.y,
                        baseline: Some(engine.text_baseline(&clip.id, text)),
                    })
                }
                _ => None,
            })
            .collect::<Vec<ClipSize>>()
    });
    let mut filled = transaction.clone();
    for command in &mut filled.commands {
        match command {
            Command::AddGroup(g) if g.text_sizes.is_empty() => g.text_sizes = sizes.clone(),
            Command::Ungroup(u) if u.text_sizes.is_empty() => u.text_sizes = sizes.clone(),
            _ => {}
        }
    }
    Some(filled)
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
    let frames = frames.clamp(1, 96); // plafond UI : `loopFrameCount(fps, 1.6, 96)`, 60 i/s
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

/// Vignette « Aa » d'un style de sous-titres (0.6.3) : UNE image dessinée par le MÊME moteur que
/// le lecteur, avec le deuxième mot actif (mise en valeur comprise), `height` pixels de haut au
/// plus. RGBA à alpha droit, en base64. `None` si le style est invalide.
#[tauri::command]
#[specta::specta]
pub async fn preview_caption_style(
    style: TextStylePatch,
    highlight: Option<editor_core::captions::CaptionHighlight>,
    height: u32,
    app: AppHandle,
) -> Option<crate::library::Thumbnail> {
    use editor_core::captions::{CaptionSource, CaptionWord, highlight_frames, text_extent};
    let mut text_style = TextStyle::default();
    style.apply_to(&mut text_style);
    if editor_core::graphics::validate_text_style(&text_style).is_err()
        || highlight.as_ref().is_some_and(|h| h.problem().is_some())
    {
        return None;
    }
    let height = height.clamp(16, 256) as f32;
    tauri::async_runtime::spawn_blocking(move || {
        with_engine(&app, |engine, _| {
            let renderer = engine.renderer();
            // Deux mots d'une seconde ; à 1,5 s le second est actif.
            let words = (0..2)
                .map(|i| CaptionWord {
                    start: editor_core::Flicks::from_seconds(i),
                    end: editor_core::Flicks::from_seconds(i + 1),
                })
                .collect();
            let caption = CaptionSource {
                media: None,
                source_start: editor_core::Flicks::ZERO,
                source_end: editor_core::Flicks::from_seconds(2),
                words,
                highlight,
            };
            let mut source = TextSource::new("Aa Bb", text_style.clone());
            source.caption = Some(caption.clone());
            let reach = text_extent(&source);
            let (_, layer_height) = renderer.measure_text_with("Aa Bb", &text_style, reach, None);
            let scale = (height / layer_height.max(1.0)).min(1.0);
            let shown = editor_graphics::displayed_text("Aa Bb", &text_style);
            let units = unit_ranges(&shown, text_style.reveal_unit).len();
            let looks = vec![UnitLook::SHOWN; units];
            let frames = highlight_frames(
                &caption,
                editor_core::Flicks(editor_core::time::FLICKS_PER_SECOND * 3 / 2),
            );
            let raster = renderer.render_text(&TextRequest {
                text: "Aa Bb",
                style: &text_style,
                looks: &looks,
                scale,
                animators: &frames,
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
    })
    .await
    .ok()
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
        fn mask(&mut self, key: &str, width: u32, height: u32, alpha: &[u8]) {
            self.0.upload_mask(key, width, height, alpha);
        }
        fn has_mask(&self, key: &str) -> bool {
            self.0.has_mask(key)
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

    /// Envoi factice : garde la dernière image de chaque calque.
    #[derive(Default)]
    struct Kept(HashMap<String, (u32, u32, Vec<u8>)>);

    impl Upload for Kept {
        fn premultiplied(&mut self, key: &str, width: u32, height: u32, pixels: &[u8]) {
            self.0.insert(key.into(), (width, height, pixels.to_vec()));
        }
        fn has(&self, key: &str) -> bool {
            self.0.contains_key(key)
        }
        fn mask(&mut self, _: &str, _: u32, _: u32, _: &[u8]) {}
        fn has_mask(&self, _: &str) -> bool {
            false
        }
    }

    #[test]
    fn a_composition_clip_shows_its_cached_render_and_nothing_until_it_exists() {
        use editor_core::command::{AddClip, ImportMedia, ImportedAsset, SetMediaInfo};
        use editor_core::composition::{CompositionValue, CompositionValues, SetCompositionValues};
        use editor_core::ids::MediaId;

        let dir = std::env::temp_dir().join("bobine-composition-layer-test");
        std::fs::create_dir_all(&dir).unwrap();
        let page = dir.join("titre.html");
        std::fs::write(
            &page,
            r#"<div id="root" data-composition-id="t" data-duration="0.3333" data-width="64" data-height="32"
              data-composition-variables='[{"id":"title","label":"Titre","type":"string","default":"A"}]'></div>"#,
        )
        .unwrap();
        crate::compositions::set_cache_dir(dir.join("cache"));
        let (info, composition) = editor_media::probe_composition(&page).unwrap();

        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let media = MediaId::new("m");
        editor
            .dispatch(&Transaction {
                label: "test".into(),
                origin: Origin::User,
                commands: vec![
                    Command::ImportMedia(ImportMedia {
                        assets: vec![ImportedAsset {
                            id: media.clone(),
                            path: page.display().to_string(),
                            fingerprint: "fp".into(),
                        }],
                    }),
                    Command::SetMediaInfo(SetMediaInfo {
                        media: media.clone(),
                        info: info.to_media_info(),
                    }),
                    Command::SetMediaComposition(editor_core::composition::SetMediaComposition {
                        media: media.clone(),
                        composition,
                    }),
                    Command::AddClip(AddClip {
                        id: ClipId::new("c"),
                        media,
                        track: TrackId::new("s.v1"),
                        at: Flicks::ZERO,
                        source_in: None,
                        duration: None,
                        mode: None,
                    }),
                ],
            })
            .unwrap();
        let timeline = Timeline::from_project(editor.project(), &HashMap::new()).unwrap();
        let layer = |frame| {
            let time = Flicks::from_frame(frame, timeline.sequence.fps);
            video_layers_at(&timeline.sequence, time).remove(0)
        };
        assert!(GraphicLayers::handles(&layer(0), &timeline));

        // Pas encore rendue : rien n'est dessiné.
        let mut graphics = GraphicLayers::new();
        let mut kept = Kept::default();
        let file = crate::compositions::cache_file(&page, None).unwrap();
        let _ = std::fs::remove_file(&file);
        assert_eq!(graphics.prepare(&layer(2), &timeline, &mut kept), None);

        // Rendue (ProRes 4444, le rouge suit l'index de l'image) : l'image de l'instant du clip.
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("color=c=black@0:s=64x32:r=30:d=0.3333,format=rgba,geq=r='N*20':g=0:b=0:a=255")
            .args([
                "-c:v",
                "prores_ks",
                "-profile:v",
                "4444",
                "-pix_fmt",
                "yuva444p10le",
            ])
            .arg(&file)
            .status()
            .is_ok_and(|s| s.success());
        if !made {
            eprintln!("ffmpeg absent : fin du test sautée");
            return;
        }
        let size = graphics.prepare(&layer(2), &timeline, &mut kept);
        assert_eq!(size, Some(LayerSize::Source(64, 32)));
        let (w, h, pixels) = &kept.0["c"];
        assert_eq!((*w, *h), (64, 32));
        assert!((i32::from(pixels[0]) - 40).abs() <= 3, "{}", pixels[0]);

        // Un autre réglage du clip : un autre rendu, absent, donc plus rien.
        let mut values = CompositionValues::new();
        values.insert("title".into(), CompositionValue::Text("B".into()));
        editor
            .dispatch(&Transaction {
                label: "test".into(),
                origin: Origin::User,
                commands: vec![Command::SetCompositionValues(SetCompositionValues {
                    clip: ClipId::new("c"),
                    values,
                })],
            })
            .unwrap();
        let timeline = Timeline::from_project(editor.project(), &HashMap::new()).unwrap();
        let time = Flicks::from_frame(2, timeline.sequence.fps);
        let layer = video_layers_at(&timeline.sequence, time).remove(0);
        assert_eq!(
            graphics.prepare(&layer, &timeline, &mut Kept::default()),
            None
        );
    }

    /// Essai réel (0.9, lot 2d) : `BOBINE_HF_PAGE=<page.html>` rendue par `BOBINE_HF_RENDER`
    /// (`scripts/hf-render.sh`), puis une image lue comme calque : de la transparence et des
    /// pixels dessinés.
    #[test]
    #[ignore = "lance HyperFrames et Chromium"]
    fn a_real_hyperframes_page_renders_to_a_transparent_layer() {
        let page = PathBuf::from(std::env::var("BOBINE_HF_PAGE").unwrap());
        crate::compositions::set_cache_dir(std::env::temp_dir().join("bobine-hf-real"));
        let (info, _) = editor_media::probe_composition(&page).unwrap();
        let file = crate::compositions::cache_file(&page, None).unwrap();
        let started = std::time::Instant::now();
        assert!(crate::compositions::ensure(&page, None, &file));
        eprintln!("rendu : {:.1} s", started.elapsed().as_secs_f64());
        let mut video = editor_media::RgbaVideo::open(&file).unwrap();
        let info = info.to_media_info();
        assert_eq!((video.width, video.height), (info.width, info.height));
        // Une image par seconde : la bande ne dessine pas tout le temps.
        let seen = (0..30).find_map(|s| {
            let frame = video.frame(s * 30).unwrap();
            let drawn = frame.pixels.chunks(4).filter(|p| p[3] > 0).count();
            let clear = frame.pixels.len() / 4 - drawn;
            (drawn > 0 && clear > 0).then_some((s, drawn, clear))
        });
        eprintln!("première image dessinée et transparente (s, dessinés, transparents) : {seen:?}");
        assert!(seen.is_some());
    }
}
