//! Probe : lit les métadonnées d'un fichier sans le décoder.

use crate::color::ColorInfo;
use crate::{MediaError, ffi};
use editor_core::model::{MediaInfo, MediaKind};
use editor_core::{Flicks, Rational};
use ffmpeg_next as ff;
use serde::Serialize;
use specta::Type;
use std::path::Path;

/// Résultat brut du probe d'un fichier. Converti en `editor_core::model::MediaInfo`
/// (le modèle du projet) par `to_media_info`.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct ProbeInfo {
    /// Durée totale du conteneur.
    pub duration: Flicks,
    pub video: Option<VideoStreamInfo>,
    /// Nombre de pistes audio dans le fichier (toutes seront importées, voir knowledge/03).
    pub audio_stream_count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct VideoStreamInfo {
    pub width: u32,
    pub height: u32,
    /// Cadence nominale (moyenne). Pour une source VFR, c'est la cadence « vue » par le montage.
    pub fps: Rational,
    pub codec: String,
    pub pixel_format: String,
    /// Rotation à appliquer à l'affichage, en degrés (vidéos de smartphone tournées).
    pub rotation_degrees: i32,
    /// Heuristique : cadence réelle différente de la cadence moyenne.
    pub variable_frame_rate: bool,
    /// Fonction de transfert HDR (HLG ou PQ).
    pub hdr: bool,
    pub color: ColorInfo,
}

impl VideoStreamInfo {
    /// Taille à l'affichage, rotation appliquée : une vidéo de téléphone filmée à la
    /// verticale est stockée en 3840×2160 avec une rotation de 90°, elle s'affiche en 2160×3840.
    pub fn display_size(&self) -> (u32, u32) {
        if self.rotation_degrees.rem_euclid(180) == 90 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

/// Premier flux audio d'un fichier, tel que stocké (avant toute conversion) : colonne d'infos
/// du panneau Fichiers (0.3, accès rapides).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct AudioStreamDetails {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Lit les métadonnées de `path`.
pub fn probe(path: &Path) -> Result<ProbeInfo, MediaError> {
    probe_with_audio(path).map(|(info, _)| info)
}

/// Sondage d'un SVG (0.6-D) : une image fixe à la taille de son cadre (`viewBox` ou
/// `width` / `height`), et son descriptif (`SetMediaVector`). Le fichier est lu et vérifié en
/// entier (`vector::read_svg`) : un SVG refusé ne s'importe pas.
pub fn probe_svg(path: &Path) -> Result<(ProbeInfo, editor_core::svg::VectorInfo), MediaError> {
    let svg = crate::vector::read_svg(path)?;
    let (width, height) = svg.pixel_size();
    let info = ProbeInfo {
        duration: Flicks::ZERO,
        video: Some(VideoStreamInfo {
            width,
            height,
            fps: Rational::new_unchecked(30, 1),
            codec: "svg".into(),
            pixel_format: "rgba".into(),
            rotation_degrees: 0,
            variable_frame_rate: false,
            hdr: false,
            color: ColorInfo::default(),
        }),
        audio_stream_count: 0,
    };
    Ok((info, svg.info))
}

/// Comme `probe`, avec en plus le détail du meilleur flux audio (`None` sans son).
pub fn probe_with_audio(
    path: &Path,
) -> Result<(ProbeInfo, Option<AudioStreamDetails>), MediaError> {
    // SVG (0.6-D) : sa taille vient du fichier lu par resvg (FFmpeg ne le lit pas).
    if crate::vector::is_svg(path) {
        return probe_svg(path).map(|(info, _)| (info, None));
    }
    // Page HyperFrames (0.9) : sa durée et sa taille viennent de la page, sans FFmpeg.
    if crate::composition::is_composition(path) {
        return crate::composition::probe_composition(path).map(|(info, _)| (info, None));
    }
    crate::init()?;
    let input = crate::input::open_input(path)?;

    // FFmpeg exprime la durée du conteneur en microsecondes (AV_TIME_BASE).
    let duration = if input.duration() > 0 {
        Flicks::from_time_base(input.duration(), Rational::new_unchecked(1, 1_000_000))
    } else {
        Flicks::ZERO
    };

    let audio_stream_count = input
        .streams()
        .filter(|s| s.parameters().medium() == ff::media::Type::Audio)
        .count() as u32;

    // Une pochette d'album (MP3, M4A…) est un flux vidéo d'une image marqué ATTACHED_PIC :
    // sans ce filtre, un MP3 avec métadonnées devenait une image muette.
    let video = match input.streams().best(ff::media::Type::Video) {
        Some(stream)
            if !stream
                .disposition()
                .contains(ff::format::stream::Disposition::ATTACHED_PIC) =>
        {
            Some(video_info(path, &stream)?)
        }
        _ => None,
    };

    let audio = input
        .streams()
        .best(ff::media::Type::Audio)
        .and_then(|stream| audio_details(&stream));

    Ok((
        ProbeInfo {
            duration,
            video,
            audio_stream_count,
        },
        audio,
    ))
}

/// Codec, fréquence et canaux d'un flux audio ; `None` si FFmpeg ne sait pas le décoder.
fn audio_details(stream: &ff::format::stream::Stream) -> Option<AudioStreamDetails> {
    let context = ff::codec::context::Context::from_parameters(stream.parameters()).ok()?;
    let codec = context.id();
    let decoder = context.decoder().audio().ok()?;
    Some(AudioStreamDetails {
        codec: format!("{codec:?}").to_lowercase(),
        sample_rate: decoder.rate(),
        channels: decoder.channels(),
    })
}

fn video_info(
    path: &Path,
    stream: &ff::format::stream::Stream,
) -> Result<VideoStreamInfo, MediaError> {
    let context = ff::codec::context::Context::from_parameters(stream.parameters())
        .map_err(MediaError::decode)?;
    let codec = context.id();
    let decoder = context
        .decoder()
        .video()
        .map_err(|_| MediaError::UnsupportedCodec {
            path: path.to_owned(),
            codec: format!("{codec:?}"),
        })?;

    let avg = to_rational(stream.avg_frame_rate());
    let real = to_rational(stream.rate());
    let fps = avg.or(real).unwrap_or(Rational::new_unchecked(30, 1));
    // Cadence variable : la cadence moyenne s'écarte de plus de 1 % de la cadence de base.
    // (FFmpeg calcule la moyenne depuis la durée : un fichier CFR peut afficher 28,05 pour 28.)
    let variable_frame_rate = matches!((avg, real), (Some(a), Some(r))
        if (a.as_f64() - r.as_f64()).abs() > r.as_f64() * 0.01);

    let color = ColorInfo::from_ffmpeg(
        decoder.color_space(),
        decoder.color_transfer_characteristic(),
        decoder.color_range(),
        decoder.height(),
    );

    Ok(VideoStreamInfo {
        width: decoder.width(),
        height: decoder.height(),
        fps,
        codec: format!("{codec:?}").to_lowercase(),
        pixel_format: format!("{:?}", decoder.format()).to_lowercase(),
        rotation_degrees: ffi::stream_rotation_degrees(stream),
        variable_frame_rate,
        hdr: color.transfer.is_hdr(),
        color,
    })
}

/// Codecs d'images fixes : une seule image, pas de durée propre.
const STILL_IMAGE_CODECS: [&str; 6] = ["png", "mjpeg", "bmp", "tiff", "webp", "svg"];

impl ProbeInfo {
    /// Résumé stocké dans le projet (`SetMediaInfo`). Le détail (codec, rotation, HDR…) sert
    /// au décodage et aux badges du panneau Médias (M2-M3).
    pub fn to_media_info(&self) -> MediaInfo {
        // Un AVI ou MOV en Motion JPEG (vieux appareils photo) est une vidéo : un JPEG seul
        // dure une image et n'a pas de son.
        let motion_jpeg = |v: &VideoStreamInfo| {
            v.codec == "mjpeg"
                && (self.audio_stream_count > 0 || self.duration > Flicks::from_seconds(1))
        };
        let kind = match &self.video {
            Some(v) if STILL_IMAGE_CODECS.contains(&v.codec.as_str()) && !motion_jpeg(v) => {
                MediaKind::Image
            }
            Some(_) => MediaKind::Video,
            None => MediaKind::Audio,
        };
        MediaInfo {
            kind,
            duration: self.duration,
            // Taille affichée (rotation appliquée) : c'est elle qui compte pour le montage.
            width: self.video.as_ref().map_or(0, |v| v.display_size().0),
            height: self.video.as_ref().map_or(0, |v| v.display_size().1),
            fps: self
                .video
                .as_ref()
                .map_or(Rational::new_unchecked(30, 1), |v| v.fps),
            audio_streams: self.audio_stream_count,
        }
    }
}

pub(crate) fn to_rational(r: ff::Rational) -> Option<Rational> {
    let (num, den) = (r.numerator(), r.denominator());
    if num <= 0 || den <= 0 {
        return None;
    }
    Rational::new(num as u32, den as u32)
}

/// Date de prise de vue d'un rush, en secondes Unix (US-2.2 : rushes posés dans l'ordre du
/// tournage). Lue dans la balise `creation_time` du conteneur ou d'un flux (téléphones, appareils
/// photo), sinon la date de modification du fichier. `None` si le fichier ne s'ouvre pas.
pub fn recorded_at(path: &Path) -> Option<i64> {
    let modified = || {
        let time = path.metadata().ok()?.modified().ok()?;
        let since = time.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(since.as_secs() as i64)
    };
    if crate::init().is_err() {
        return modified();
    }
    let Ok(input) = crate::input::open_input(path) else {
        return modified();
    };
    let tag = input
        .metadata()
        .get("creation_time")
        .map(str::to_owned)
        .or_else(|| {
            input
                .streams()
                .find_map(|s| s.metadata().get("creation_time").map(str::to_owned))
        });
    tag.as_deref().and_then(parse_utc).or_else(modified)
}

/// « 2024-05-01T10:20:30.000000Z » (format de FFmpeg) en secondes Unix. Le fuseau est ignoré :
/// FFmpeg écrit `creation_time` en UTC.
fn parse_utc(text: &str) -> Option<i64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || year < 1971 {
        return None;
    }
    // Jours depuis le 1er janvier 1970 (algorithme « days from civil » de Howard Hinnant).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_date_from_the_container_becomes_unix_seconds() {
        assert_eq!(parse_utc("1970-01-02T00:00:00.000000Z"), None);
        assert_eq!(
            parse_utc("2024-05-01T10:20:30.000000Z"),
            Some(1_714_558_830)
        );
        assert_eq!(parse_utc("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(parse_utc("pas une date"), None);
    }

    fn probe_info(codec: Option<&str>, audio: u32) -> ProbeInfo {
        ProbeInfo {
            duration: Flicks::from_seconds(10),
            video: codec.map(|codec| VideoStreamInfo {
                width: 1920,
                height: 1080,
                fps: Rational::new_unchecked(25, 1),
                codec: codec.into(),
                pixel_format: "yuv420p".into(),
                rotation_degrees: 0,
                variable_frame_rate: false,
                hdr: false,
                color: ColorInfo::default(),
            }),
            audio_stream_count: audio,
        }
    }

    #[test]
    fn a_video_file_becomes_a_video_media_with_its_audio_streams() {
        let info = probe_info(Some("h264"), 2).to_media_info();
        assert_eq!(
            (info.kind, info.audio_streams, info.fps.num),
            (MediaKind::Video, 2, 25)
        );
    }

    #[test]
    fn a_png_becomes_a_still_image() {
        assert_eq!(
            probe_info(Some("png"), 0).to_media_info().kind,
            MediaKind::Image
        );
    }

    #[test]
    fn a_motion_jpeg_movie_stays_a_video_but_a_jpeg_photo_is_an_image() {
        assert_eq!(
            probe_info(Some("mjpeg"), 1).to_media_info().kind,
            MediaKind::Video
        );
        let mut photo = probe_info(Some("mjpeg"), 0);
        photo.duration = Flicks::from_frame(1, Rational::new_unchecked(25, 1));
        assert_eq!(photo.to_media_info().kind, MediaKind::Image);
    }

    #[test]
    fn a_file_without_video_is_audio_only() {
        let info = probe_info(None, 1).to_media_info();
        assert_eq!((info.kind, info.width), (MediaKind::Audio, 0));
    }
}
