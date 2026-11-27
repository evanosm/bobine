//! Images fixes (PNG, JPG…) : décodées une fois, en RGBA pour garder la transparence.
//! Les vidéos passent par `decode.rs` (NV12, pas d'alpha).

use crate::MediaError;
use ffmpeg_next as ff;
use std::path::Path;

/// Image RGBA 8 bits, alpha non prémultiplié, lignes compactes (`data.len() == w * h * 4`).
#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Plus grand côté d'une image envoyée au GPU : 8192 px, la limite garantie des textures 2D
/// de wgpu (`Limits::default().max_texture_dimension_2d`).
pub const MAX_IMAGE_SIDE: u32 = 8192;

/// Taille réduite (proportions gardées) pour que le plus grand côté tienne dans `max_side`.
/// Une image déjà assez petite garde sa taille.
pub fn fit_within(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= max_side {
        return (width, height);
    }
    // u64 : `width * max_side` peut dépasser u32.
    let scale =
        |side: u32| ((u64::from(side) * u64::from(max_side)) / u64::from(longest)).max(1) as u32;
    (scale(width), scale(height))
}

/// Décode la première image du fichier en RGBA.
pub fn decode_still_rgba(path: &Path) -> Result<RgbaImage, MediaError> {
    // SVG (0.6-D) : dessiné par resvg, lu de façon sûre (`vector.rs`). FFmpeg ne le lit pas.
    if crate::vector::is_svg(path) {
        return crate::vector::render_still(path);
    }
    crate::init()?;
    let mut input = crate::input::open_input(path)?;
    let stream = input
        .streams()
        .best(ff::media::Type::Video)
        .ok_or_else(|| MediaError::NoVideoStream {
            path: path.to_owned(),
        })?;
    let stream_index = stream.index();
    let context = ff::codec::context::Context::from_parameters(stream.parameters())
        .map_err(MediaError::decode)?;
    let codec = context.id();
    let mut decoder = context
        .decoder()
        .video()
        .map_err(|_| MediaError::UnsupportedCodec {
            path: path.to_owned(),
            codec: format!("{codec:?}"),
        })?;

    let mut decoded = ff::frame::Video::empty();
    let mut got_frame = false;
    loop {
        // Un paquet NEUF à chaque lecture : `Packet::read` ne libère pas l'ancien contenu.
        let mut packet = ff::Packet::empty();
        match packet.read(&mut input) {
            Ok(()) if packet.stream() == stream_index => {
                decoder.send_packet(&packet).map_err(MediaError::decode)?;
                if decoder.receive_frame(&mut decoded).is_ok() {
                    got_frame = true;
                    break;
                }
            }
            Ok(()) => continue,
            Err(ff::Error::Eof) => break,
            Err(e) => return Err(MediaError::decode(e)),
        }
    }
    if !got_frame {
        decoder.send_eof().map_err(MediaError::decode)?;
        decoder
            .receive_frame(&mut decoded)
            .map_err(MediaError::decode)?;
    }

    // Réduite si besoin : une texture GPU plus grande que la limite ferait planter le rendu
    // (panoramas de téléphone de 12 000 px et plus).
    let (width, height) = fit_within(decoded.width(), decoded.height(), MAX_IMAGE_SIDE);
    let mut scaler = ff::software::scaling::Context::get(
        decoded.format(),
        decoded.width(),
        decoded.height(),
        ff::format::Pixel::RGBA,
        width,
        height,
        ff::software::scaling::Flags::BILINEAR,
    )
    .map_err(MediaError::decode)?;
    let mut rgba = ff::frame::Video::empty();
    scaler
        .run(&decoded, &mut rgba)
        .map_err(MediaError::decode)?;

    let row_bytes = width as usize * 4;
    let mut data = Vec::with_capacity(row_bytes * height as usize);
    // Copie ligne par ligne : FFmpeg ajoute du remplissage en fin de ligne (stride).
    for line in rgba.data(0).chunks(rgba.stride(0)).take(height as usize) {
        data.extend_from_slice(&line[..row_bytes]);
    }
    Ok(RgbaImage {
        width,
        height,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panorama_wider_than_the_gpu_limit_is_shrunk_keeping_its_proportions() {
        assert_eq!(fit_within(16_384, 4_096, MAX_IMAGE_SIDE), (8_192, 2_048));
        assert_eq!(fit_within(3_000, 40_000, MAX_IMAGE_SIDE), (614, 8_192));
        assert_eq!(fit_within(1_920, 1_080, MAX_IMAGE_SIDE), (1_920, 1_080));
        // Une image très fine garde au moins un pixel.
        assert_eq!(fit_within(100_000, 1, MAX_IMAGE_SIDE), (8_192, 1));
    }
}
