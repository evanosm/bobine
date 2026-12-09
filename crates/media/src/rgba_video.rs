//! Vidéo avec alpha lue en RGBA prémultiplié (0.9, lot 2c) : le rendu d'une composition
//! HyperFrames (ProRes 4444, fichier du cache de l'app), posé comme un calque image.
//!
//! Lecture image par image : la suivante se décode sans seek, une autre se cherche (ProRes n'a
//! que des images clés, un seek est donc exact et bon marché).

use crate::MediaError;
use editor_core::{Flicks, Rational};
use ffmpeg_next as ff;
use std::path::Path;

pub struct RgbaVideo {
    input: ff::format::context::Input,
    stream: usize,
    time_base: Rational,
    decoder: ff::decoder::Video,
    pub width: u32,
    pub height: u32,
    pub fps: Rational,
    /// Index de la dernière image rendue par `frame`.
    last: Option<i64>,
}

/// Image RGBA 8 bits, alpha PRÉMULTIPLIÉ, lignes compactes.
#[derive(Debug, Clone, PartialEq)]
pub struct RgbaFrame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaVideo {
    pub fn open(path: &Path) -> Result<RgbaVideo, MediaError> {
        crate::init()?;
        let input = crate::input::open_input(path)?;
        let stream = input
            .streams()
            .best(ff::media::Type::Video)
            .ok_or_else(|| MediaError::NoVideoStream {
                path: path.to_owned(),
            })?;
        let index = stream.index();
        let base = stream.time_base();
        let rate = stream.avg_frame_rate();
        let mut context = ff::codec::context::Context::from_parameters(stream.parameters())
            .map_err(MediaError::decode)?;
        // Par tranches : ProRes est intra, et le mode par images perdait l'image suivant chaque lecture.
        context.set_threading(ff::threading::Config {
            kind: ff::threading::Type::Slice,
            count: 0,
        });
        let codec = context.id();
        let decoder = context
            .decoder()
            .video()
            .map_err(|_| MediaError::UnsupportedCodec {
                path: path.to_owned(),
                codec: format!("{codec:?}"),
            })?;
        let positive = |n: i32, d: i32| {
            (n > 0 && d > 0).then(|| Rational::new_unchecked(n.unsigned_abs(), d.unsigned_abs()))
        };
        Ok(RgbaVideo {
            width: decoder.width(),
            height: decoder.height(),
            fps: positive(rate.numerator(), rate.denominator())
                .unwrap_or(Rational::new_unchecked(30, 1)),
            time_base: positive(base.numerator(), base.denominator())
                .ok_or_else(|| MediaError::decode("time base"))?,
            input,
            stream: index,
            decoder,
            last: None,
        })
    }

    /// L'image `index` (0 = la première), ou la dernière du fichier si `index` la dépasse.
    pub fn frame(&mut self, index: i64) -> Result<RgbaFrame, MediaError> {
        let index = index.max(0);
        if self.last.is_none_or(|last| index != last + 1) {
            let target = Flicks::from_frame(index, self.fps).to_time_base(self.time_base);
            crate::ffi::seek_stream(&mut self.input, self.stream, target)
                .map_err(MediaError::decode)?;
            self.decoder.flush();
        }
        let mut decoded = ff::frame::Video::empty();
        let mut kept: Option<ff::frame::Video> = None;
        loop {
            if self.decoder.receive_frame(&mut decoded).is_ok() {
                let at = decoded.timestamp().map(|pts| {
                    Flicks::from_time_base(pts, self.time_base).to_frame_nearest(self.fps)
                });
                let reached = at.is_none_or(|at| at >= index);
                kept = Some(decoded.clone());
                if reached {
                    self.last = Some(at.unwrap_or(index));
                    break;
                }
                continue;
            }
            // Un paquet NEUF à chaque lecture : `Packet::read` ne libère pas l'ancien contenu.
            let mut packet = ff::Packet::empty();
            match packet.read(&mut self.input) {
                Ok(()) if packet.stream() == self.stream => {
                    self.decoder
                        .send_packet(&packet)
                        .map_err(MediaError::decode)?;
                }
                Ok(()) => {}
                Err(ff::Error::Eof) => {
                    // Fin du fichier : on vide le décodeur, puis on garde la dernière image.
                    let _ = self.decoder.send_eof();
                    if self.decoder.receive_frame(&mut decoded).is_ok() {
                        kept = Some(decoded.clone());
                        continue;
                    }
                    self.last = None;
                    break;
                }
                Err(e) => return Err(MediaError::decode(e)),
            }
        }
        let decoded = kept.ok_or_else(|| MediaError::decode("no frame"))?;
        self.convert(&decoded)
    }

    fn convert(&self, decoded: &ff::frame::Video) -> Result<RgbaFrame, MediaError> {
        let (width, height) = (decoded.width(), decoded.height());
        // Recréé à chaque image : un contexte swscale ne change pas de thread (pas `Send`), et le
        // lecteur garde ce `RgbaVideo` dans un état partagé.
        let mut scaler = ff::software::scaling::Context::get(
            decoded.format(),
            width,
            height,
            ff::format::Pixel::RGBA,
            width,
            height,
            ff::software::scaling::Flags::POINT,
        )
        .map_err(MediaError::decode)?;
        let mut rgba = ff::frame::Video::empty();
        scaler.run(decoded, &mut rgba).map_err(MediaError::decode)?;
        let row = width as usize * 4;
        let mut pixels = Vec::with_capacity(row * height as usize);
        // Copie ligne par ligne : FFmpeg ajoute du remplissage en fin de ligne (stride).
        for line in rgba.data(0).chunks(rgba.stride(0)).take(height as usize) {
            pixels.extend_from_slice(&line[..row]);
        }
        premultiply(&mut pixels);
        Ok(RgbaFrame {
            width,
            height,
            pixels,
        })
    }
}

/// Alpha droit → prémultiplié (arrondi au plus proche), comme les autres images du rendu.
pub fn premultiply(pixels: &mut [u8]) {
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        if a == 255 {
            continue;
        }
        for c in &mut px[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
}

/// Vignette d'un rendu de composition : l'image `index`, ramenée à `height` pixels de haut.
pub fn rgba_video_thumbnail(
    path: &Path,
    index: i64,
    height: u32,
) -> Result<crate::RgbaImage, MediaError> {
    let frame = RgbaVideo::open(path)?.frame(index)?;
    let image = crate::RgbaImage {
        width: frame.width,
        height: frame.height,
        data: frame.pixels,
    };
    Ok(crate::thumbnail::shrink_rgba(&image, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplied_colors_are_scaled_by_alpha() {
        let mut px = vec![255, 128, 0, 128, 10, 20, 30, 255, 200, 200, 200, 0];
        premultiply(&mut px);
        assert_eq!(px, vec![128, 64, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
    }
}
