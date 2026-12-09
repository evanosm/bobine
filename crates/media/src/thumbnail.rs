//! Vignettes pour la timeline et le panneau Médias (knowledge/04) : une petite image RGBA
//! d'une frame, à la hauteur demandée.
//!
//! La réduction se fait en Rust pur (un échantillon par pixel de vignette) : pas besoin de
//! qualité ici, et c'est testable sans fichier. La rotation des vidéos de téléphone est
//! appliquée, le HDR est simplement écrêté (une vignette n'a pas besoin du tone mapping).

use crate::MediaError;
use crate::color::ColorMatrix;
use crate::decode::{DecoderOptions, VideoDecoder, VideoFrame};
use crate::still::{RgbaImage, decode_still_rgba};
use editor_core::Flicks;
use std::path::Path;

/// Vignette de `path` à l'instant `time` (temps du média), haute de `height` pixels.
/// Une image fixe ignore `time`.
pub fn thumbnail(
    path: &Path,
    time: Flicks,
    height: u32,
    is_still: bool,
) -> Result<RgbaImage, MediaError> {
    if is_still {
        return Ok(shrink_rgba(&decode_still_rgba(path)?, height));
    }
    // Décodage logiciel 8 bits : une seule frame, pas la peine d'ouvrir un décodeur matériel.
    let mut decoder = VideoDecoder::open(
        path,
        DecoderOptions {
            hardware: false,
            keep_10bit: false,
        },
    )?;
    let frame = match decoder.seek(time)? {
        Some(frame) => frame,
        // Au-delà de la fin : la dernière frame disponible, sinon une erreur.
        None => decoder
            .next_frame()?
            .ok_or_else(|| MediaError::decode("no frame at this time"))?,
    };
    Ok(nv12_to_thumbnail(&frame, height))
}

/// NV12 (8 bits) → RGBA réduit, rotation d'affichage appliquée.
pub fn nv12_to_thumbnail(frame: &VideoFrame, height: u32) -> RgbaImage {
    let (shown_w, shown_h) = displayed_size(frame);
    let out_h = height.clamp(1, shown_h.max(1));
    let out_w = ((shown_w as u64 * out_h as u64) / shown_h.max(1) as u64).max(1) as u32;
    frame_to_rgba(frame, out_w, out_h)
}

/// Taille affichée d'une image : largeur et hauteur échangées pour un quart de tour.
pub fn displayed_size(frame: &VideoFrame) -> (u32, u32) {
    let quarters = (frame.rotation_degrees.rem_euclid(360) / 90) as u32;
    if quarters % 2 == 1 {
        (frame.height, frame.width)
    } else {
        (frame.width, frame.height)
    }
}

/// Image NV12 ou P010 (sur le CPU) → RGBA de `out_w` × `out_h` exactement, rotation appliquée,
/// un échantillon par pixel (images pour les programmes natifs des plugins, vignettes).
pub fn frame_to_rgba(frame: &VideoFrame, out_w: u32, out_h: u32) -> RgbaImage {
    let quarters = (frame.rotation_degrees.rem_euclid(360) / 90) as u32;
    let (out_w, out_h) = (out_w.max(1), out_h.max(1));
    let bytes = frame.layout.bytes_per_sample() as usize;
    // En P010, l'octet de poids fort de chaque mot de 16 bits suffit pour une vignette.
    let sample = |plane: &[u8], index: usize| -> f32 {
        let offset = index * bytes + bytes - 1;
        f32::from(plane.get(offset).copied().unwrap_or(0)) / 255.0
    };
    let uv_row = frame.width.div_ceil(2) as usize * 2;

    let mut data = Vec::with_capacity(out_w as usize * out_h as usize * 4);
    for oy in 0..out_h {
        for ox in 0..out_w {
            // Centre du pixel de vignette, en coordonnées affichées [0, 1).
            let u = (ox as f32 + 0.5) / out_w as f32;
            let v = (oy as f32 + 0.5) / out_h as f32;
            // Même convention que `rotate_uv` dans composite.wgsl.
            let (su, sv) = match quarters {
                1 => (v, 1.0 - u),
                2 => (1.0 - u, 1.0 - v),
                3 => (1.0 - v, u),
                _ => (u, v),
            };
            let x = ((su * frame.width as f32) as usize).min(frame.width as usize - 1);
            let y = ((sv * frame.height as f32) as usize).min(frame.height as usize - 1);
            let luma = sample(&frame.y, y * frame.width as usize + x);
            let chroma_index = (y / 2) * uv_row + (x / 2) * 2;
            let cb = sample(&frame.uv, chroma_index);
            let cr = sample(&frame.uv, chroma_index + 1);
            let [r, g, b] = yuv_to_rgb(luma, cb, cr, frame.color.matrix, frame.color.full_range);
            data.extend_from_slice(&[r, g, b, 255]);
        }
    }
    RgbaImage {
        width: out_w,
        height: out_h,
        data,
    }
}

/// Même calcul que `yuv_to_rgb` dans composite.wgsl, en 8 bits.
fn yuv_to_rgb(luma: f32, cb: f32, cr: f32, matrix: ColorMatrix, full_range: bool) -> [u8; 3] {
    let (mut y, mut u, mut v) = (luma, cb - 128.0 / 255.0, cr - 128.0 / 255.0);
    if !full_range {
        y = (luma - 16.0 / 255.0) * (255.0 / 219.0);
        u *= 255.0 / 224.0;
        v *= 255.0 / 224.0;
    }
    let (r, g, b) = match matrix {
        ColorMatrix::Bt601 => (
            y + 1.402 * v,
            y - 0.344136 * u - 0.714136 * v,
            y + 1.772 * u,
        ),
        ColorMatrix::Bt2020 => (
            y + 1.4746 * v,
            y - 0.164553 * u - 0.571353 * v,
            y + 1.8814 * u,
        ),
        ColorMatrix::Bt709 => (y + 1.5748 * v, y - 0.1873 * u - 0.4681 * v, y + 1.8556 * u),
    };
    let to_byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    [to_byte(r), to_byte(g), to_byte(b)]
}

/// Réduit une image RGBA à `height` pixels de haut (plus proche voisin).
pub(crate) fn shrink_rgba(image: &RgbaImage, height: u32) -> RgbaImage {
    let out_h = height.clamp(1, image.height.max(1));
    let out_w = ((image.width as u64 * out_h as u64) / image.height.max(1) as u64).max(1) as u32;
    scale_rgba(image, out_w, out_h)
}

/// Image RGBA ramenée à `out_w` × `out_h` exactement (plus proche voisin).
pub fn scale_rgba(image: &RgbaImage, out_w: u32, out_h: u32) -> RgbaImage {
    let (out_w, out_h) = (out_w.max(1), out_h.max(1));
    let mut data = Vec::with_capacity(out_w as usize * out_h as usize * 4);
    for oy in 0..out_h {
        let y = (oy as u64 * image.height as u64 / out_h as u64) as usize;
        for ox in 0..out_w {
            let x = (ox as u64 * image.width as u64 / out_w as u64) as usize;
            let i = (y * image.width as usize + x) * 4;
            data.extend_from_slice(image.data.get(i..i + 4).unwrap_or(&[0, 0, 0, 0]));
        }
    }
    RgbaImage {
        width: out_w,
        height: out_h,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ColorInfo;
    use crate::decode::PixelLayout;

    /// Frame NV12 4×2 en plage limitée : moitié gauche noire, moitié droite blanche.
    fn half_black_half_white(rotation_degrees: i32) -> VideoFrame {
        VideoFrame {
            pts: Flicks::ZERO,
            width: 4,
            height: 2,
            layout: PixelLayout::Nv12,
            y: vec![16, 16, 235, 235, 16, 16, 235, 235],
            uv: vec![128; 4],
            color: ColorInfo::default(),
            rotation_degrees,
            surface: None,
        }
    }

    fn pixel(image: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * image.width + x) * 4) as usize;
        [
            image.data[i],
            image.data[i + 1],
            image.data[i + 2],
            image.data[i + 3],
        ]
    }

    #[test]
    fn limited_range_black_and_white_become_pure_black_and_white() {
        let thumb = nv12_to_thumbnail(&half_black_half_white(0), 2);
        assert_eq!((thumb.width, thumb.height), (4, 2));
        assert_eq!(pixel(&thumb, 0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel(&thumb, 3, 1), [255, 255, 255, 255]);
    }

    #[test]
    fn a_rotated_frame_gives_a_vertical_thumbnail() {
        let thumb = nv12_to_thumbnail(&half_black_half_white(90), 4);
        assert_eq!((thumb.width, thumb.height), (2, 4));
        // Quart de tour horaire : la moitié gauche (noire) passe en haut.
        assert_eq!(pixel(&thumb, 0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel(&thumb, 1, 3), [255, 255, 255, 255]);
    }

    #[test]
    fn a_frame_converts_to_the_exact_size_asked() {
        let image = frame_to_rgba(&half_black_half_white(0), 2, 1);
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(pixel(&image, 0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel(&image, 1, 0), [255, 255, 255, 255]);
        assert_eq!(displayed_size(&half_black_half_white(270)), (2, 4));
    }

    #[test]
    fn a_thumbnail_is_never_bigger_than_its_source() {
        let thumb = nv12_to_thumbnail(&half_black_half_white(0), 100);
        assert_eq!((thumb.width, thumb.height), (4, 2));
    }

    #[test]
    fn shrinking_an_image_keeps_its_ratio() {
        let image = RgbaImage {
            width: 8,
            height: 4,
            data: vec![255; 8 * 4 * 4],
        };
        let small = shrink_rgba(&image, 2);
        assert_eq!((small.width, small.height), (4, 2));
        assert_eq!(small.data.len(), 4 * 2 * 4);
    }
}
