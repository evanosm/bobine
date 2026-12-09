//! `look_sequence` (perception PE-3, avancé en 0.5-C) : images COMPOSÉES de la séquence active
//! pour Bob et les clients MCP. Même chemin que l'export (`ExportFrames`, rendu hors écran de
//! `editor-render`, médias ORIGINAUX), dans une petite image, encodée en JPEG (hotfix 0.8.0 : en
//! PNG, les images de l'autocritique dépassaient la limite de 1 Mo des requêtes du proxy).
//!
//! La demande (instants, taille) est lue et bornée par `editor_ai::look` ; ici, seulement le
//! rendu. Bloquant : appelé depuis le thread du serveur MCP ou de l'agent, jamais de l'UI.
//!
//! `look_media` (2026-12-01) : les images d'un média seul, décodées sans GPU (`render_media`).

use crate::export::ExportFrames;
use crate::timeline::Timeline;
use editor_ai::llm::ToolImage;
use editor_ai::look::image_size;
use editor_core::Flicks;
use editor_core::model::{MediaAsset, MediaKind, Project};
use editor_media::RgbaImage;
use editor_render::{OffscreenRenderer, ScaleMode, output_frame_scale};
use std::collections::HashMap;
use std::path::Path;

/// Rend la séquence active au début de chacune de ces images, le plus grand côté à `size`
/// pixels. Une image JPEG par instant, dans l'ordre demandé.
pub fn render_sequence(
    project: &Project,
    times: &[Flicks],
    size: u32,
) -> Result<Vec<ToolImage>, String> {
    render_rgba(project, times, size)?
        .into_iter()
        .map(|(width, height, rgba)| {
            let jpeg =
                editor_media::jpeg_from_rgba(&rgba, width, height).map_err(|e| e.to_string())?;
            // Le JPEG garde des côtés pairs (4:2:0).
            Ok(ToolImage::jpeg(width & !1, height & !1, &jpeg))
        })
        .collect()
}

/// `look_media` : images du média lui-même (pas du montage) à ces instants du média, plus grand
/// côté à `size` pixels, en JPEG. Décodage logiciel par le chemin sûr (`VideoDecoder`, qui ouvre
/// par `open_input` ; SVG par `read_svg`), rotation des vidéos de téléphone appliquée. Bloquant :
/// thread de l'agent ou du serveur MCP, jamais l'UI.
pub fn render_media(
    media: &MediaAsset,
    times: &[Flicks],
    size: u32,
) -> Result<Vec<ToolImage>, String> {
    media_rgba(media, times, size)?
        .into_iter()
        .map(|image| {
            let jpeg = editor_media::jpeg_from_rgba(&image.data, image.width, image.height)
                .map_err(|e| e.to_string())?;
            Ok(ToolImage::jpeg(image.width & !1, image.height & !1, &jpeg))
        })
        .collect()
}

/// Les images de `render_media` en RGBA opaque, avant encodage.
fn media_rgba(media: &MediaAsset, times: &[Flicks], size: u32) -> Result<Vec<RgbaImage>, String> {
    let path = Path::new(&media.path);
    let still = media
        .info
        .as_ref()
        .is_some_and(|info| info.kind == MediaKind::Image);
    if still {
        let image = editor_media::decode_still_rgba(path).map_err(|e| e.to_string())?;
        let (width, height) = image_size((image.width, image.height), size);
        return Ok(vec![on_grey(editor_media::scale_rgba(
            &image, width, height,
        ))]);
    }
    // Logiciel, 8 bits : quelques images, pas la peine d'un décodeur matériel.
    let mut decoder = editor_media::VideoDecoder::open(
        path,
        editor_media::DecoderOptions {
            hardware: false,
            keep_10bit: false,
        },
    )
    .map_err(|e| e.to_string())?;
    let mut images = Vec::new();
    for &time in times {
        let frame = match decoder.seek(time).map_err(|e| e.to_string())? {
            Some(frame) => frame,
            // Au-delà de la dernière image lisible : la suivante disponible, sinon une erreur.
            None => decoder
                .next_frame()
                .map_err(|e| e.to_string())?
                .ok_or("no picture at this instant")?,
        };
        let frame = frame.into_cpu().map_err(|e| e.to_string())?;
        // Taille AFFICHÉE (une vidéo de téléphone pivotée est verticale).
        let shown = editor_media::displayed_size(&frame);
        let (width, height) = image_size(shown, size.min(shown.0.max(shown.1)));
        images.push(editor_media::frame_to_rgba(&frame, width, height));
    }
    Ok(images)
}

/// Pose une image à transparence sur un gris moyen : le JPEG n'a pas d'alpha, et un logo blanc
/// ou noir resterait visible.
pub(crate) fn on_grey(mut image: RgbaImage) -> RgbaImage {
    // `as_chunks_mut::<4>()` découpe en pixels `[u8; 4]` (`.0`), sans reste ici.
    for pixel in image.data.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            // Alpha droit : c × a + 128 × (1 − a), en entiers sur 0..=255.
            *channel = ((u32::from(*channel) * alpha + 128 * (255 - alpha) + 127) / 255) as u8;
        }
        pixel[3] = 255;
    }
    image
}

/// Les mêmes images en pixels RGBA bruts (largeur, hauteur, pixels), avant encodage.
fn render_rgba(
    project: &Project,
    times: &[Flicks],
    size: u32,
) -> Result<Vec<(u32, u32, Vec<u8>)>, String> {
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
        images.push((width, height, rgba.to_vec()));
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

    /// Un média de test versionné (`crates/media/tests/fixtures`), d'un genre donné.
    fn fixture(name: &str, kind: MediaKind) -> MediaAsset {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../media/tests/fixtures")
            .join(name);
        MediaAsset {
            id: editor_core::ids::MediaId::new("m"),
            path: path.to_string_lossy().into_owned(),
            fingerprint: "f".into(),
            info: Some(editor_core::model::MediaInfo {
                kind,
                duration: Flicks::from_seconds(3),
                width: 0,
                height: 0,
                fps: Rational::new_unchecked(30, 1),
                audio_streams: 0,
            }),
            ranges: Vec::new(),
            vector: None,
            composition: None,
        }
    }

    #[test]
    fn a_phone_video_is_seen_upright_at_each_asked_instant_as_a_small_jpeg() {
        // Stocké en 1920 × 1080, pivoté de 90 degrés : vertical à l'écran.
        let media = fixture("phone-vertical-vfr.mov", MediaKind::Video);
        let times = [Flicks::ZERO, Flicks::from_seconds(2)];
        let images = render_media(&media, &times, 512).unwrap();
        assert_eq!(images.len(), 2);
        for image in &images {
            assert_eq!(image.media_type, "image/jpeg");
            assert_eq!((image.width, image.height), (288, 512));
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&image.data_base64)
                .unwrap();
            assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
            assert!(bytes.len() < 120_000, "{} octets", bytes.len());
        }
    }

    #[test]
    fn a_transparent_image_is_one_picture_laid_on_grey() {
        // Carré orange à 60 % sur fond transparent, 512 × 512.
        let media = fixture("logo-alpha.png", MediaKind::Image);
        let images = media_rgba(&media, &[Flicks::ZERO], 256).unwrap();
        assert_eq!(images.len(), 1);
        let image = &images[0];
        assert_eq!((image.width, image.height), (256, 256));
        // Le coin (transparent) devient gris, et rien ne reste transparent.
        assert_eq!(&image.data[..4], &[128, 128, 128, 255]);
        assert!(image.data.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }

    #[test]
    fn a_missing_file_is_an_error_not_a_panic() {
        let media = fixture("absent.mov", MediaKind::Video);
        assert!(render_media(&media, &[Flicks::ZERO], 512).is_err());
    }

    #[test]
    fn a_title_is_seen_in_a_768_px_image_of_the_composed_sequence_sent_as_a_small_jpeg() {
        let project = title_project();
        let times = [
            Flicks::ZERO,
            Flicks::from_frame(24, Rational::new_unchecked(25, 1)),
        ];
        let frames = match render_rgba(&project, &times, 768) {
            Ok(frames) => frames,
            Err(e) if e.starts_with("no GPU") => {
                eprintln!("pas de GPU : test ignoré ({e})");
                return;
            }
            Err(e) => panic!("{e}"),
        };
        assert_eq!(frames.len(), 2);
        for (width, height, pixels) in &frames {
            assert_eq!((*width, *height), (768, 432));
            // Du blanc (le titre) sur du noir : l'image composée n'est pas vide.
            let bright = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] > 200)
                .count();
            assert!(bright > 500, "{bright} pixels clairs");
        }
        // Ce qui part au modèle : du JPEG, bien sous la limite de 1 Mo d'une requête du proxy.
        let images = render_sequence(&project, &times, 768).unwrap();
        for image in &images {
            assert_eq!(image.media_type, "image/jpeg");
            assert_eq!((image.width, image.height), (768, 432));
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&image.data_base64)
                .unwrap();
            assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
            assert!(bytes.len() < 120_000, "{} octets", bytes.len());
        }
    }
}
