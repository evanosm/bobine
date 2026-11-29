//! Recopie d'une plage d'un média SANS réencodage (rendu cloud des plugins,
//! `docs/plugins/cloud-gpu.md` §5.1) : seuls les paquets du flux vidéo sont copiés, depuis l'image
//! clé qui précède le début demandé, dans un fichier Matroska (il accepte tous les codecs). Le son
//! n'est pas envoyé : le rendu cloud n'en rend pas.
//!
//! Le fichier recopié commence à cette image clé, pas au début demandé : `CopiedRange::offset`
//! donne l'écart, pour que le point d'entrée du résultat soit juste.

use crate::MediaError;
use crate::audio::media_origin;
use crate::ffi;
use crate::input::open_input;
use crate::probe::to_rational;
use editor_core::Flicks;
use ffmpeg_next as ff;
use std::path::Path;

/// Ce qui a été recopié.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiedRange {
    /// Écart entre le début du fichier recopié (l'image clé) et le début demandé, toujours ≥ 0.
    pub offset: Flicks,
    /// Durée couverte par le fichier recopié : de l'image clé à la fin demandée (bornée par la
    /// fin du média).
    pub duration: Flicks,
    /// Taille du fichier écrit, en octets.
    pub bytes: u64,
}

/// Recopie la plage `[start, end)` (temps du média, comme `Clip::material_range`) du flux vidéo
/// de `input` dans `output` (Matroska). `output` est écrasé ; il est supprimé en cas d'échec.
pub fn copy_video_range(
    input: &Path,
    output: &Path,
    start: Flicks,
    end: Flicks,
) -> Result<CopiedRange, MediaError> {
    let result = copy(input, output, start, end);
    if result.is_err() {
        let _ = std::fs::remove_file(output);
    }
    result
}

fn copy(
    input: &Path,
    output: &Path,
    start: Flicks,
    end: Flicks,
) -> Result<CopiedRange, MediaError> {
    crate::init()?;
    if end <= start {
        return Err(MediaError::Decode {
            message: "empty range".into(),
        });
    }
    let mut ictx = open_input(input)?;
    let origin = media_origin(&ictx);
    let (index, in_base, parameters) = {
        let stream = ictx
            .streams()
            .best(ff::media::Type::Video)
            .filter(|s| {
                !s.disposition()
                    .contains(ff::format::stream::Disposition::ATTACHED_PIC)
            })
            .ok_or_else(|| MediaError::NoVideoStream {
                path: input.to_owned(),
            })?;
        (stream.index(), stream.time_base(), stream.parameters())
    };
    let base = to_rational(in_base).ok_or_else(|| MediaError::Decode {
        message: "invalid time base".into(),
    })?;
    // Horodatages du flux (unités de `base`) des bornes demandées.
    let start_ts = (origin + start).to_time_base(base);
    let end_ts = (origin + end).to_time_base(base);

    seek_before(&mut ictx, index, start_ts, base, origin.to_time_base(base));

    let mut octx = ff::format::output_as(output, "matroska").map_err(|e| MediaError::Open {
        path: output.to_owned(),
        message: e.to_string(),
    })?;
    {
        let mut stream = octx
            .add_stream(ff::encoder::find(ff::codec::Id::None))
            .map_err(MediaError::decode)?;
        stream.set_parameters(parameters);
        ffi::clear_codec_tag(&mut stream);
        stream.set_time_base(in_base);
    }
    octx.write_header().map_err(MediaError::decode)?;
    let out_base = octx
        .stream(0)
        .map(|s| s.time_base())
        .ok_or_else(|| MediaError::Decode {
            message: "no output stream".into(),
        })?;

    // Paquets gardés depuis la dernière image clé ≤ début : écrits dès que la lecture dépasse le
    // début (une image clé plus proche les remplace d'ici là).
    let mut pending: Vec<ff::Packet> = Vec::new();
    let mut key: Option<i64> = None;
    let mut writing = false;
    let mut last_ts: i64 = i64::MIN;
    // `packets()` lit chaque paquet dans un `Packet` neuf (voir les pièges FFmpeg).
    for (stream, packet) in ictx.packets() {
        if stream.index() != index {
            continue;
        }
        let Some(pts) = packet.pts().or(packet.dts()) else {
            continue;
        };
        let dts = packet.dts().unwrap_or(pts);
        if !writing {
            if packet.is_key() && (pts <= start_ts || key.is_none()) {
                pending.clear();
                key = Some(pts);
            } else if key.is_none() {
                // Rien de décodable avant la première image clé.
                continue;
            }
            pending.push(packet);
            if dts >= start_ts || pts > start_ts {
                writing = true;
                for packet in pending.drain(..) {
                    last_ts = last_ts.max(write(packet, key, in_base, out_base, &mut octx)?);
                }
            }
            continue;
        }
        // Tous les paquets décodés avant la fin (`dts < end`), y compris les images de référence
        // affichées après elle : sans elles, les dernières images demandées ne se décodent pas.
        if dts >= end_ts {
            break;
        }
        last_ts = last_ts.max(write(packet, key, in_base, out_base, &mut octx)?);
    }
    // Plage tout à la fin du média : la lecture s'est arrêtée avant de dépasser le début.
    for packet in pending.drain(..) {
        last_ts = last_ts.max(write(packet, key, in_base, out_base, &mut octx)?);
    }
    let Some(key) = key else {
        return Err(MediaError::Decode {
            message: "no key frame in the range".into(),
        });
    };
    if last_ts == i64::MIN {
        return Err(MediaError::Decode {
            message: "no frame in the range".into(),
        });
    }
    octx.write_trailer().map_err(MediaError::decode)?;

    let key_time = Flicks::from_time_base(key, base) - origin;
    let media_end = Flicks::from_time_base(last_ts, base) - origin;
    let bytes = std::fs::metadata(output)
        .map_err(|e| MediaError::Open {
            path: output.to_owned(),
            message: e.to_string(),
        })?
        .len();
    Ok(CopiedRange {
        offset: (start - key_time).max(Flicks::ZERO),
        duration: (end.min(media_end.max(key_time)) - key_time).max(Flicks::ZERO),
        bytes,
    })
}

/// Place la lecture sur une image clé à ou avant `start_ts`. Sans index (MPEG-TS), le seek peut
/// tomber APRÈS la cible : on recule alors de plus en plus loin, jusqu'au début du flux.
fn seek_before(
    ictx: &mut ff::format::context::Input,
    index: usize,
    start_ts: i64,
    base: editor_core::Rational,
    first_ts: i64,
) {
    for back_s in [0, 1, 3, 10, 30, 120] {
        let back = Flicks::from_seconds(back_s).to_time_base(base);
        let target = start_ts.saturating_sub(back).max(first_ts);
        if ffi::seek_stream(ictx, index, target).is_err() {
            continue;
        }
        let first_key = ictx
            .packets()
            .filter(|(s, p)| s.index() == index && p.is_key())
            .find_map(|(_, p)| p.pts().or(p.dts()));
        let landed = first_key.is_some_and(|pts| pts <= start_ts);
        // Le seek est refait pour que la recopie relise depuis ce point.
        if (landed || target == first_ts) && ffi::seek_stream(ictx, index, target).is_ok() {
            return;
        }
    }
    tracing::debug!("recopie : seek refusé, lecture depuis le début");
    let _ = ffi::seek_stream(ictx, index, first_ts);
}

/// Écrit un paquet décalé pour que l'image clé soit à 0 ; renvoie la fin de son image (pts +
/// durée, horodatage d'origine) pour suivre la fin couverte. Une image affichée avant l'image clé (GOP
/// ouvert) ne se décode pas sans le GOP précédent : elle est sautée.
fn write(
    mut packet: ff::Packet,
    key: Option<i64>,
    in_base: ff::Rational,
    out_base: ff::Rational,
    octx: &mut ff::format::context::Output,
) -> Result<i64, MediaError> {
    let key = key.unwrap_or(0);
    let pts = packet.pts().or(packet.dts()).unwrap_or(key);
    if pts < key {
        return Ok(i64::MIN);
    }
    let image_end = pts.saturating_add(packet.duration().max(0));
    packet.set_pts(packet.pts().map(|t| t - key));
    packet.set_dts(packet.dts().map(|t| t - key));
    packet.rescale_ts(in_base, out_base);
    packet.set_stream(0);
    packet.set_position(-1);
    packet.write_interleaved(octx).map_err(MediaError::decode)?;
    Ok(image_end)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use editor_core::Rational;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    fn out(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("bobine-remux-tests");
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn ms(value: i64) -> Flicks {
        Flicks::from_time_base(value, Rational::new_unchecked(1, 1000))
    }

    #[test]
    fn the_copy_starts_at_the_previous_key_frame_and_gives_the_offset_to_the_asked_start() {
        // Images clés toutes les 0,48 s (12 images à 25 i/s), horloge de l'appareil à 1 h.
        let output = out("avchd-range.mkv");
        let copied = copy_video_range(
            &fixture("avchd-interlaced.mts"),
            &output,
            ms(1000),
            ms(2000),
        )
        .unwrap();
        assert_eq!(copied.offset, ms(40), "image clé à 0,96 s");
        assert_eq!(copied.duration, ms(1040));
        assert_eq!(copied.bytes, std::fs::metadata(&output).unwrap().len());

        let probe = crate::probe(&output).unwrap();
        let info = probe.to_media_info();
        assert!(info.has_video());
        assert_eq!(info.audio_streams, 0, "le son n'est pas envoyé");
        // Au moins la plage demandée, au plus une image de référence de plus (GOP de 12).
        let frames = info
            .duration
            .to_frame_nearest(Rational::new_unchecked(25, 1));
        assert!((26..=26 + 12).contains(&frames), "{frames} images");
    }

    #[test]
    fn a_media_with_a_single_key_frame_is_copied_from_its_start() {
        let output = out("camera-range.mkv");
        let copied = copy_video_range(
            &fixture("camera-1080p-h264-aac.mp4"),
            &output,
            ms(1000),
            ms(2000),
        )
        .unwrap();
        assert_eq!(copied.offset, ms(1000));
        assert_eq!(copied.duration, ms(2000));
        let info = crate::probe(&output).unwrap().to_media_info();
        assert_eq!((info.width, info.height), (1920, 1080));
    }

    #[test]
    fn a_range_past_the_end_of_the_media_is_bounded_by_it() {
        let output = out("camera-tail.mkv");
        let copied = copy_video_range(
            &fixture("camera-1080p-h264-aac.mp4"),
            &output,
            ms(2500),
            ms(60_000),
        )
        .unwrap();
        assert_eq!(copied.offset, ms(2500));
        assert_eq!(copied.duration, ms(3000));
    }

    #[test]
    fn an_empty_range_or_a_file_without_video_writes_nothing() {
        let output = out("empty.mkv");
        assert!(
            copy_video_range(
                &fixture("camera-1080p-h264-aac.mp4"),
                &output,
                ms(1000),
                ms(1000)
            )
            .is_err()
        );
        assert!(copy_video_range(&fixture("sine-440.mp3"), &output, ms(0), ms(1000)).is_err());
        assert!(!output.exists());
    }
}
