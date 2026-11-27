//! `look_sequence` (perception PE-3, avancé en 0.5-C) : images COMPOSÉES de la séquence active
//! pour Bob et les clients MCP. Même chemin que l'export (`ExportFrames`, rendu hors écran de
//! `editor-render`, médias ORIGINAUX), dans une petite image, encodée en PNG.
//!
//! La demande (instants, taille) est lue et bornée par `editor_ai::look` ; ici, seulement le
//! rendu. Bloquant : appelé depuis le thread du serveur MCP ou de l'agent, jamais de l'UI.

use crate::export::ExportFrames;
use crate::timeline::Timeline;
use editor_ai::llm::ToolImage;
use editor_ai::look::image_size;
use editor_core::Flicks;
use editor_core::model::Project;
use editor_render::{OffscreenRenderer, ScaleMode, output_frame_scale};
use std::collections::HashMap;

/// Rend la séquence active au début de chacune de ces images, le plus grand côté à `size`
/// pixels. Une image PNG par instant, dans l'ordre demandé.
pub fn render_sequence(
    project: &Project,
    times: &[Flicks],
    size: u32,
) -> Result<Vec<ToolImage>, String> {
    // Les originaux (pas de proxy) : l'image que l'export donnerait.
    let timeline = Timeline::from_project(project, &HashMap::new()).ok_or("no active sequence")?;
    let sequence = (timeline.sequence.width, timeline.sequence.height);
    let (width, height) = image_size(sequence, size);
    let mut renderer =
        OffscreenRenderer::new(width, height, false).map_err(|e| format!("no GPU: {e}"))?;
    let scale = output_frame_scale(sequence, (width, height), ScaleMode::Fit);
    let mut images = Vec::new();
    for &time in times {
        // Des décodeurs neufs à chaque instant : ils cherchent l'image demandée. Les garder
        // ferait décoder tout l'intervalle d'un instant au suivant.
        let mut frames = ExportFrames::new(false);
        let draws = frames.draws(&timeline, time, &mut renderer)?;
        let rgba = renderer
            .render(sequence, scale, &draws)
            .map_err(|e| e.to_string())?;
        images.push(ToolImage::png(
            width,
            height,
            &encode_png(rgba, width, height, png::Compression::Balanced)?,
        ));
    }
    Ok(images)
}

/// PNG en RVB (la couche alpha de l'image composée est opaque : un quart de moins à envoyer).
/// `compression` : `Balanced` pour ce qui part sur le réseau, `Fast` pour l'UI locale.
pub(crate) fn encode_png(
    rgba: &[u8],
    width: u32,
    height: u32,
    compression: png::Compression,
) -> Result<Vec<u8>, String> {
    // `as_chunks::<4>()` découpe en pixels `[u8; 4]` (`.0`) et un reste vide (`.1`).
    let rgb: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(compression);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
    // `finish` termine le flux PNG (sinon il l'est à la destruction, erreur ignorée).
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use base64::Engine;
    use editor_core::command::{AddTextClip, SetSequenceSettings};
    use editor_core::graphics::TextStylePatch;
    use editor_core::ids::{ClipId, ProjectId, SequenceId, TrackId};
    use editor_core::{Command, Editor, Origin, Rational, Transaction};

    /// Un titre blanc d'une seconde sur fond noir, en 1920 × 1080 à 25 i/s.
    fn title_project() -> Project {
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        editor
            .dispatch(&Transaction {
                label: "test".into(),
                origin: Origin::User,
                commands: vec![
                    Command::SetSequenceSettings(SetSequenceSettings {
                        width: Some(1920),
                        height: Some(1080),
                        fps: Some(Rational::new_unchecked(25, 1)),
                        auto_settings: Some(false),
                        conform: None,
                        micro_fades: None,
                    }),
                    Command::AddTextClip(AddTextClip {
                        id: ClipId::new("t"),
                        track: TrackId::new("s.v1"),
                        at: Flicks::ZERO,
                        duration: Some(Flicks::from_seconds(1)),
                        text: "BOBINE".into(),
                        style: Some(TextStylePatch {
                            font_size: Some(240.0),
                            ..Default::default()
                        }),
                        position: None,
                        mode: None,
                    }),
                ],
            })
            .unwrap();
        editor.project().clone()
    }

    fn decode(image: &ToolImage) -> (png::OutputInfo, Vec<u8>) {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&image.png_base64)
            .unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        pixels.truncate(info.buffer_size());
        (info, pixels)
    }

    #[test]
    fn a_title_is_seen_in_a_768_px_png_of_the_composed_sequence() {
        let project = title_project();
        let times = [
            Flicks::ZERO,
            Flicks::from_frame(24, Rational::new_unchecked(25, 1)),
        ];
        let images = match render_sequence(&project, &times, 768) {
            Ok(images) => images,
            Err(e) if e.starts_with("no GPU") => {
                eprintln!("pas de GPU : test ignoré ({e})");
                return;
            }
            Err(e) => panic!("{e}"),
        };
        assert_eq!(images.len(), 2);
        for image in &images {
            let (info, pixels) = decode(image);
            assert_eq!((info.width, info.height), (768, 432));
            assert_eq!(info.color_type, png::ColorType::Rgb);
            // Du blanc (le titre) sur du noir : l'image composée n'est pas vide.
            let bright = pixels
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|p| p[0] > 200)
                .count();
            assert!(bright > 500, "{bright} pixels clairs");
        }
    }
}
