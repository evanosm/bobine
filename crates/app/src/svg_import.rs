//! « Décomposer en calques » (0.6-D) : un clip SVG devient un clip par calque de premier niveau
//! (formes de Bobine quand les tracés s'y prêtent, sinon le calque dessiné seul), tous parentés
//! à un nul qui reprend le placement du clip d'origine. UNE transaction, donc une seule étape
//! d'annulation.

use crate::project;
use crate::svg_layers::fit_scale;
use editor_core::command::{
    AddClip, AddNull, AddTrack, DeleteClips, SetClipProp, SetKeyframe, SetParent,
};
use editor_core::ids::{ClipId, TrackId, new_id};
use editor_core::model::{Animatable, Clip, Project, PropPath, PropValue, TrackKind, Vec2};
use editor_core::shapes::AddShape;
use editor_core::svg::{MAX_LAYERS, SetSvgLayer};
use editor_core::{Command, Origin, Transaction};
use editor_media::SvgLayer;
use serde::Serialize;
use specta::Type;
use tauri::AppHandle;

/// Pourquoi un clip ne se décompose pas (code traduit par l'UI, `svg.decompose.*`).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum DecomposeError {
    /// Pas un clip d'une image SVG (ou déjà un calque seul).
    NotSvg,
    /// Un seul calque, ou plus de 256 : rien à séparer.
    NoLayers,
    /// Le fichier n'est plus lisible (déplacé, modifié, refusé).
    Unreadable,
    /// La transaction a été refusée (piste verrouillée…).
    Refused { message: String },
}

/// Décompose le clip SVG `clip` de la séquence active. Renvoie le nombre de clips créés.
#[tauri::command]
#[specta::specta]
pub async fn decompose_svg_clip(
    clip: ClipId,
    label: String,
    app: AppHandle,
) -> Result<u32, DecomposeError> {
    let project = project::current_project(&app);
    // Lecture et conversion du fichier : hors du thread principal.
    let transaction = tauri::async_runtime::spawn_blocking(move || {
        decompose_reading_file(&project, &clip, label)
    })
    .await
    .map_err(|_| DecomposeError::Unreadable)??;
    let created = transaction
        .commands
        .iter()
        .filter(|c| matches!(c, Command::AddClip(_) | Command::AddShape(_)))
        .count() as u32;
    project::apply(&app, &transaction).map_err(|e| DecomposeError::Refused {
        message: e.to_string(),
    })?;
    Ok(created)
}

/// Lit le SVG du clip et rend la transaction de décomposition (bloquant). Partagé par le geste
/// « Décomposer en calques » et par Bob (`apply_preset` `svg.decompose`, `AppHost::decompose_svg`).
pub fn decompose_reading_file(
    project: &Project,
    clip: &ClipId,
    label: String,
) -> Result<Transaction, DecomposeError> {
    let (path, fit) = svg_of(project, clip)?;
    let svg = editor_media::read_svg(std::path::Path::new(&path))
        .map_err(|_| DecomposeError::Unreadable)?;
    let layers = svg.decompose(fit, MAX_LAYERS as usize);
    decompose_transaction(project, clip, &layers, label)
}

/// Message d'une décomposition refusée, pour Bob.
pub fn decompose_error_text(error: &DecomposeError) -> String {
    match error {
        DecomposeError::NotSvg => "not a whole SVG clip (or already one layer)".into(),
        DecomposeError::NoLayers => {
            "this SVG has a single layer (or more than 256): nothing to split".into()
        }
        DecomposeError::Unreadable => "the SVG file can no longer be read".into(),
        DecomposeError::Refused { message } => message.clone(),
    }
}

/// Le clip, s'il est un SVG entier à plusieurs calques : chemin du fichier et ajustement au
/// cadre (pixels de séquence par unité du SVG).
fn svg_of(project: &Project, id: &ClipId) -> Result<(String, f32), DecomposeError> {
    let sequence = project.active().ok_or(DecomposeError::NotSvg)?;
    let clip = find(project, id).ok_or(DecomposeError::NotSvg)?;
    if clip.props.svg_layer.is_some() {
        return Err(DecomposeError::NotSvg);
    }
    let asset = clip
        .media()
        .and_then(|m| project.asset(m))
        .ok_or(DecomposeError::NotSvg)?;
    let (Some(vector), Some(info)) = (asset.vector, asset.info.as_ref()) else {
        return Err(DecomposeError::NotSvg);
    };
    if vector.layers < 2 {
        return Err(DecomposeError::NoLayers);
    }
    let fit = fit_scale((sequence.width, sequence.height), (info.width, info.height));
    Ok((asset.path.clone(), fit))
}

fn find<'a>(project: &'a Project, id: &ClipId) -> Option<&'a Clip> {
    project
        .active()?
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| &c.id == id)
}

/// La transaction de décomposition (pure, testée sans fichier). Le calque du dessous prend la
/// place du clip sur sa piste ; chaque calque suivant a une piste neuve au-dessus ; le nul est
/// tout en haut. Les clips gardent l'image du SVG, le nul porte position, échelle et rotation du
/// clip d'origine (keyframes comprises) et son parent ; l'opacité passe sur chaque calque.
pub fn decompose_transaction(
    project: &Project,
    id: &ClipId,
    layers: &[SvgLayer],
    label: String,
) -> Result<Transaction, DecomposeError> {
    let sequence = project.active().ok_or(DecomposeError::NotSvg)?;
    let clip = find(project, id).ok_or(DecomposeError::NotSvg)?;
    let media = clip.media().cloned().ok_or(DecomposeError::NotSvg)?;
    let track_index = sequence
        .tracks
        .iter()
        .position(|t| t.clips.iter().any(|c| &c.id == id))
        .ok_or(DecomposeError::NotSvg)? as u32;
    let track = sequence.tracks[track_index as usize].id.clone();
    let (at, duration) = (clip.timeline_start, Some(clip.duration));
    if layers.is_empty() {
        return Err(DecomposeError::NoLayers);
    }

    let mut commands = vec![Command::DeleteClips(DeleteClips {
        clips: vec![id.clone()],
        ripple: false,
    })];
    let mut children = Vec::new();
    let mut first = true;
    // Une piste par clip : la première est celle du clip d'origine, les suivantes au-dessus.
    let mut next_track = |commands: &mut Vec<Command>| {
        if std::mem::take(&mut first) {
            return track.clone();
        }
        let new = TrackId::new(new_id());
        commands.push(Command::AddTrack(AddTrack {
            id: new.clone(),
            kind: TrackKind::Video,
            index: Some(track_index),
            name: None,
        }));
        new
    };
    for layer in layers {
        match layer {
            SvgLayer::Picture { index, center } => {
                let child = ClipId::new(new_id());
                let on = next_track(&mut commands);
                commands.push(Command::AddClip(AddClip {
                    id: child.clone(),
                    media: media.clone(),
                    track: on,
                    at,
                    source_in: None,
                    duration,
                    mode: None,
                }));
                commands.push(Command::SetSvgLayer(SetSvgLayer {
                    clip: child.clone(),
                    layer: Some(*index),
                }));
                commands.push(Command::SetClipProp(SetClipProp {
                    clip: child.clone(),
                    prop: PropPath::Position,
                    value: PropValue::Vec2(*center),
                }));
                children.push(child);
            }
            SvgLayer::Shapes { shapes, .. } => {
                for shape in shapes {
                    let child = ClipId::new(new_id());
                    let on = next_track(&mut commands);
                    commands.push(Command::AddShape(AddShape {
                        id: child.clone(),
                        track: on,
                        at,
                        duration,
                        shape: shape.shape.clone(),
                        position: Some(shape.position),
                        mode: None,
                    }));
                    children.push(child);
                }
            }
        }
    }
    let null = ClipId::new(new_id());
    let null_track = TrackId::new(new_id());
    commands.push(Command::AddTrack(AddTrack {
        id: null_track.clone(),
        kind: TrackKind::Video,
        index: Some(track_index),
        name: None,
    }));
    commands.push(Command::AddNull(AddNull {
        id: null.clone(),
        track: null_track,
        at,
        duration,
    }));
    // Le nul est encore à l'identité : les calques gardent exactement leur image.
    commands.push(Command::SetParent(SetParent {
        clips: children.clone(),
        parent: null.clone(),
        at: None,
    }));
    if let Some(parent) = &clip.props.parent {
        commands.push(Command::SetParent(SetParent {
            clips: vec![null.clone()],
            parent: parent.clone(),
            at: None,
        }));
    }
    // Puis le nul reprend le placement du clip d'origine (valeurs relatives à son parent).
    let t = &clip.props.transform;
    commands.extend(copy_vec2(&null, PropPath::Position, &t.position));
    commands.extend(copy_number(&null, PropPath::Scale, &t.scale));
    commands.extend(copy_number(&null, PropPath::Rotation, &t.rotation));
    if clip.props.opacity != Animatable::Static(1.0) {
        for child in &children {
            commands.extend(copy_number(child, PropPath::Opacity, &clip.props.opacity));
        }
    }
    Ok(Transaction {
        label,
        origin: Origin::User,
        commands,
    })
}

/// Recopie une animation : valeur fixe, ou ses keyframes (temps relatifs au début du clip, le
/// nul commence au même instant).
fn copy_number(clip: &ClipId, prop: PropPath, anim: &Animatable<f32>) -> Vec<Command> {
    copy(clip, prop, anim, |v| PropValue::Number(*v))
}

fn copy_vec2(clip: &ClipId, prop: PropPath, anim: &Animatable<Vec2>) -> Vec<Command> {
    copy(clip, prop, anim, |v| PropValue::Vec2(*v))
}

fn copy<T: PartialEq>(
    clip: &ClipId,
    prop: PropPath,
    anim: &Animatable<T>,
    value: impl Fn(&T) -> PropValue,
) -> Vec<Command> {
    match anim {
        Animatable::Static(v) => vec![Command::SetClipProp(SetClipProp {
            clip: clip.clone(),
            prop,
            value: value(v),
        })],
        Animatable::Keyframed(keys) => keys
            .iter()
            .map(|k| {
                Command::SetKeyframe(SetKeyframe {
                    clip: clip.clone(),
                    prop: prop.clone(),
                    time: k.time,
                    value: value(&k.value),
                    easing: Some(k.easing),
                })
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test
    use super::*;
    use editor_core::ids::{MediaId, ProjectId, SequenceId};
    use editor_core::model::{ClipSource, MediaInfo, MediaKind};
    use editor_core::svg::{SetMediaVector, VectorInfo};
    use editor_core::{Editor, Flicks, Rational};

    const LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200">
        <rect width="400" height="200" fill="#102030"/>
        <g><path d="M20 20 L120 20 L120 80 Z" fill="#FF0000"/><circle cx="300" cy="100" r="40" fill="#0000FF"/></g>
        <text x="40" y="180" font-size="20">Bobine</text>
    </svg>"##;

    /// Un SVG de 400 × 200 posé dans une séquence 1920 × 1080, zoomé à 150 % et décalé.
    pub(super) fn editor_with_svg() -> (Editor, ClipId) {
        let mut e = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let info = MediaInfo {
            kind: MediaKind::Image,
            duration: Flicks::ZERO,
            width: 400,
            height: 200,
            fps: Rational::new_unchecked(30, 1),
            audio_streams: 0,
        };
        let file = std::env::temp_dir().join(format!("bobine-logo-{}.svg", std::process::id()));
        std::fs::write(&file, LOGO).unwrap();
        let path = file.to_string_lossy().into_owned();
        let mut tx = crate::import::import_and_append(e.project(), &path, "fp", info);
        let Command::ImportMedia(import) = &tx.commands[0] else {
            panic!()
        };
        let media: MediaId = import.assets[0].id.clone();
        let clip = tx
            .commands
            .iter()
            .find_map(|c| match c {
                Command::AddClip(a) => Some(a.id.clone()),
                _ => None,
            })
            .unwrap();
        tx.commands.insert(
            2,
            Command::SetMediaVector(SetMediaVector {
                media,
                vector: VectorInfo {
                    nodes: 6,
                    group_depth: 2,
                    layers: 3,
                },
            }),
        );
        tx.commands.push(Command::SetSequenceSettings(
            editor_core::command::SetSequenceSettings {
                width: Some(1920),
                height: Some(1080),
                fps: None,
                auto_settings: Some(false),
                conform: None,
                micro_fades: None,
            },
        ));
        tx.commands.push(Command::SetClipProp(SetClipProp {
            clip: clip.clone(),
            prop: PropPath::Scale,
            value: PropValue::Number(1.5),
        }));
        tx.commands.push(Command::SetClipProp(SetClipProp {
            clip: clip.clone(),
            prop: PropPath::Position,
            value: PropValue::Vec2(Vec2 { x: 100.0, y: -50.0 }),
        }));
        e.dispatch(&tx).unwrap();
        (e, clip)
    }

    pub(super) fn decomposed() -> (Editor, Transaction) {
        let (mut e, clip) = editor_with_svg();
        let (_, fit) = svg_of(e.project(), &clip).unwrap();
        assert_eq!(fit, 4.8);
        let layers = editor_media::parse_svg(LOGO.as_bytes())
            .unwrap()
            .decompose(fit, 256);
        let tx = decompose_transaction(e.project(), &clip, &layers, "test".into()).unwrap();
        e.dispatch(&tx).unwrap();
        (e, tx)
    }

    #[test]
    fn decomposing_an_svg_gives_one_clip_per_shape_or_layer_under_a_null() {
        let (e, _) = decomposed();
        let seq = e.project().active().unwrap();
        let clips: Vec<&Clip> = seq.tracks.iter().flat_map(|t| t.clips.iter()).collect();
        let null = clips.iter().find(|c| c.is_null()).unwrap();
        // Fond (1 forme), groupe (2 formes), texte (1 calque image) : 4 clips sous le nul.
        let children: Vec<_> = clips
            .iter()
            .filter(|c| c.props.parent.as_ref() == Some(&null.id))
            .collect();
        assert_eq!(children.len(), 4);
        assert_eq!(
            children
                .iter()
                .filter(|c| matches!(c.source, ClipSource::Shape(_)))
                .count(),
            3
        );
        let picture = children.iter().find(|c| c.media().is_some()).unwrap();
        assert_eq!(picture.props.svg_layer, Some(2));
        // Le nul porte le placement du clip d'origine.
        assert_eq!(null.props.transform.scale, Animatable::Static(1.5));
        assert_eq!(
            null.props.transform.position,
            Animatable::Static(Vec2 { x: 100.0, y: -50.0 })
        );
        // Le nul est tout en haut, le fond tout en bas (ordre de dessin du SVG).
        assert!(seq.tracks[0].clips[0].is_null());
    }

    #[test]
    fn a_decomposed_shape_lands_where_it_was_drawn() {
        let (e, _) = decomposed();
        let seq = e.project().active().unwrap();
        let layers = editor_core::playback::video_layers_at(seq, Flicks::ZERO);
        // Le cercle (centre 300,100 dans le SVG) : (300 - 200) × 4,8 = 480 px à droite du centre
        // du SVG, puis ×1,5 et décalé de (100, -50) par le nul.
        let circle = layers
            .iter()
            .find(|l| {
                matches!(&l.content, editor_core::playback::LayerContent::Shape(f)
                    if f.fill == Some(editor_core::shapes::ShapePaint::Solid { color: "#0000FF".into() }))
            })
            .unwrap();
        assert!(
            (circle.position.x - 480.0).abs() < 0.5,
            "{:?}",
            circle.position
        );
        assert!(circle.position.y.abs() < 0.5);
        assert_eq!(circle.parent.scale, 1.5);
        assert_eq!(circle.parent.offset, Vec2 { x: 100.0, y: -50.0 });
    }

    #[test]
    fn decomposing_is_a_single_undo_step() {
        let (mut e, _) = decomposed();
        e.undo().unwrap();
        let seq = e.project().active().unwrap();
        let clips: Vec<&Clip> = seq.tracks.iter().flat_map(|t| t.clips.iter()).collect();
        assert_eq!(clips.len(), 1);
        assert!(clips[0].media().is_some() && clips[0].props.svg_layer.is_none());
    }

    #[test]
    fn a_layer_clip_or_a_plain_image_cannot_be_decomposed() {
        let (e, tx) = decomposed();
        let picture = tx
            .commands
            .iter()
            .find_map(|c| match c {
                Command::SetSvgLayer(s) => Some(s.clip.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(svg_of(e.project(), &picture), Err(DecomposeError::NotSvg));
    }
}

/// Rendu (GPU) : le SVG entier et sa décomposition donnent la même image, et le SVG zoomé est
/// re-rastérisé (net), par le même `GraphicLayers` qu'au lecteur et à l'export. Ignoré sans GPU.
#[cfg(test)]
mod render_tests {
    #![allow(clippy::unwrap_used)] // code de test
    use crate::graphics_layers::{GraphicLayers, Upload};
    use crate::player::layer_draw;
    use crate::timeline::Timeline;
    use editor_core::playback::video_layers_at;
    use editor_core::{Editor, Flicks};
    use editor_render::OffscreenRenderer;
    use std::collections::HashMap;

    struct Sink<'a>(&'a mut editor_render::Compositor, u32);

    impl Upload for Sink<'_> {
        fn premultiplied(&mut self, key: &str, width: u32, height: u32, pixels: &[u8]) {
            self.1 = self.1.max(width);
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

    /// Image composée en 960 × 540 et plus grande largeur de texture envoyée.
    fn render(renderer: &mut OffscreenRenderer, e: &Editor) -> (Vec<u8>, u32) {
        let timeline = Timeline::from_project(e.project(), &HashMap::new()).unwrap();
        let mut graphics = GraphicLayers::new();
        let mut draws = Vec::new();
        let mut widest = 0;
        for layer in video_layers_at(&timeline.sequence, Flicks::ZERO) {
            assert!(GraphicLayers::handles(&layer, &timeline));
            let mut sink = Sink(renderer.compositor(), 0);
            let size = graphics.prepare(&layer, &timeline, &mut sink).unwrap();
            widest = widest.max(sink.1);
            draws.push(layer_draw(&layer, size));
        }
        let image = renderer.render((1920, 1080), [1.0, 1.0], &draws).unwrap();
        (image.to_vec(), widest)
    }

    #[test]
    fn a_decomposed_svg_looks_like_the_whole_svg() {
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut renderer) = OffscreenRenderer::new(960, 540, false) else {
            eprintln!("pas de GPU : test ignoré");
            return;
        };
        let (whole, _) = super::tests::editor_with_svg();
        let (before, widest) = render(&mut renderer, &whole);
        // 400 px de large ajusté au cadre (×4,8) puis zoomé à 150 % : rastérisé à ×1,68
        // (palier supérieur), pas à 2 048 px fixes.
        assert!(widest > 1920 * 3 / 2, "{widest}");
        let mut renderer2 = OffscreenRenderer::new(960, 540, false).unwrap();
        let (parts, _) = super::tests::decomposed();
        let (after, _) = render(&mut renderer2, &parts);
        assert_eq!(before.len(), after.len());
        let diff: u64 = before
            .iter()
            .zip(&after)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        let mean = diff as f64 / before.len() as f64;
        // Anticrénelage des bords seulement (formes dessinées par Vello, SVG par resvg).
        assert!(mean < 1.0, "écart moyen {mean}");
        assert!(
            before.chunks(4).any(|p| p[2] > 200 && p[0] < 50),
            "le cercle bleu est là"
        );
    }
}

/// Budget du lot 0.6-D (`docs/milestones/0.6.md` §4) : un SVG de 500 nœuds importé en calques
/// (lecture, conversion, transaction) en moins d'une seconde.
#[cfg(test)]
mod budget {
    #![allow(clippy::unwrap_used)] // code de test

    /// 50 groupes de 9 tracés (cercles, rectangles, chemins) : 500 éléments avec la racine.
    pub fn svg_500_nodes() -> String {
        let mut svg =
            String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 500">"#);
        for g in 0..50 {
            let (x, y) = ((g % 10) * 100, (g / 10) * 100);
            svg.push_str("<g>");
            for i in 0..9 {
                let (cx, cy) = (x + 10 + (i % 3) * 30, y + 10 + (i / 3) * 30);
                match i % 3 {
                    0 => svg.push_str(&format!(
                        r##"<circle cx="{cx}" cy="{cy}" r="9" fill="#{:02X}4080"/>"##,
                        g * 5
                    )),
                    1 => svg.push_str(&format!(
                        r##"<rect x="{}" y="{}" width="18" height="18" fill="#20A0{:02X}" stroke="#000" stroke-width="2"/>"##,
                        cx - 9,
                        cy - 9,
                        i * 20
                    )),
                    _ => svg.push_str(&format!(
                        r##"<path d="M{} {} q 9 -18 18 0 t 0 18 z" fill="#E0C040"/>"##,
                        cx - 9,
                        cy
                    )),
                }
            }
            svg.push_str("</g>");
        }
        svg.push_str("</svg>");
        svg
    }

    #[test]
    fn an_svg_of_500_nodes_is_imported_as_layers_in_under_a_second() {
        let (mut e, clip) = super::tests::editor_with_svg();
        let text = svg_500_nodes();
        let started = std::time::Instant::now();
        let svg = editor_media::parse_svg(text.as_bytes()).unwrap();
        assert_eq!(svg.info.nodes, 501);
        let media = e.project().media[0].id.clone();
        let vector = editor_core::Command::SetMediaVector(editor_core::svg::SetMediaVector {
            media,
            vector: svg.info,
        });
        e.dispatch(&editor_core::Transaction {
            label: "t".into(),
            origin: editor_core::Origin::User,
            commands: vec![vector],
        })
        .unwrap();
        let layers = svg.decompose(1.92, editor_core::svg::MAX_LAYERS as usize);
        let tx = super::decompose_transaction(e.project(), &clip, &layers, "t".into()).unwrap();
        e.dispatch(&tx).unwrap();
        let elapsed = started.elapsed();
        eprintln!(
            "SVG de 500 nœuds en calques : {elapsed:?}, {} commandes",
            tx.commands.len()
        );
        assert!(elapsed.as_secs_f64() < 1.0, "{elapsed:?}");
    }
}
