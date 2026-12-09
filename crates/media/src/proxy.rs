//! Proxys : copies légères des sources lourdes, pour une lecture et un scrubbing fluides
//! (knowledge/03, « Proxys »). L'export utilise toujours l'original (M4).
//!
//! - Codec intra-frame : chaque image est indépendante, donc un seek ne décode qu'UNE image,
//!   au lieu de toutes celles depuis la keyframe précédente (jusqu'à 250 en H.264 4K).
//!   MJPEG sous Windows et Linux (décodé en logiciel) ; ProRes 422 Proxy sous macOS (0.3),
//!   encodé par `prores_videotoolbox` (moteur ProRes des puces Apple, repli `prores_ks`) et
//!   décodé par VideoToolbox. Encodeurs de FFmpeg (LGPL). Le codec est dans le nom en cache.
//! - 720p par défaut. L'image est stockée dans le même sens que la source : la rotation
//!   d'affichage et les métadonnées de couleur de l'original restent valables.
//! - Cadence constante, la cadence nominale de la source : une source VFR (smartphone)
//!   devient CFR dans son proxy (knowledge/03, « Cadence variable »).

use crate::MediaError;
use crate::decode::{DecoderOptions, PixelLayout, VideoDecoder, VideoFrame};
use crate::probe::{ProbeInfo, probe};
use editor_core::Flicks;
use ffmpeg_next as ff;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;

/// Quand générer un proxy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProxyPolicy {
    /// Pour toute source au-dessus de 1080p ou en HEVC 10 bits (défaut).
    #[default]
    Auto,
    Always,
    Never,
}

/// Hauteur par défaut des proxys (côté le plus court pour une source verticale).
pub const DEFAULT_PROXY_HEIGHT: u32 = 720;

/// Codec d'un proxy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyCodec {
    /// JPEG par image, plage complète (`yuvj420p`), décodé en logiciel.
    Mjpeg,
    /// ProRes 422 Proxy (10 bits 4:2:2, plage limitée), décodé en matériel sous macOS.
    ProRes,
}

impl ProxyCodec {
    /// Codec des NOUVEAUX proxys sur cette machine. Les proxys MJPEG déjà en cache restent lus.
    pub fn for_this_platform() -> ProxyCodec {
        if cfg!(target_os = "macos") {
            ProxyCodec::ProRes
        } else {
            ProxyCodec::Mjpeg
        }
    }

    /// Fin du nom du fichier en cache (`<empreinte>.<suffixe>`) : le codec fait partie de la clé.
    pub fn file_suffix(self) -> &'static str {
        match self {
            ProxyCodec::Mjpeg => "proxy.mov",
            ProxyCodec::ProRes => "proxy-prores.mov",
        }
    }

    /// Faut-il tenter le décodage matériel ? Aucun décodeur matériel ne prend le MJPEG ;
    /// VideoToolbox décode le ProRes (moteur média des puces Apple).
    pub fn hardware_decode(self) -> bool {
        self == ProxyCodec::ProRes
    }
}

/// Qualité MJPEG (échelle de quantification, 2 = meilleure, 31 = pire). 5 : bon compromis
/// entre netteté à l'écran et taille (~3 Mo/s en 720p30).
const MJPEG_QUALITY: i32 = 5;

/// Faut-il un proxy pour cette source ?
pub fn proxy_wanted(info: &ProbeInfo, policy: ProxyPolicy) -> bool {
    let Some(video) = &info.video else {
        return false; // fichier audio
    };
    if info.to_media_info().kind == editor_core::model::MediaKind::Image {
        return false; // une image fixe est déjà instantanée
    }
    if video.codec == "hyperframes" {
        return false; // une page HyperFrames n'est pas lue par FFmpeg (0.9)
    }
    if video.codec == "hyperframes" {
        return false; // une page HyperFrames n'est pas lue par FFmpeg (0.9)
    }
    match policy {
        ProxyPolicy::Never => false,
        ProxyPolicy::Always => true,
        ProxyPolicy::Auto => {
            let (w, h) = (video.width.max(video.height), video.width.min(video.height));
            let above_1080p = w > 1920 || h > 1080;
            let hevc_10bit = video.codec == "hevc" && video.pixel_format.contains("10");
            above_1080p || hevc_10bit
        }
    }
}

/// Taille du proxy : le côté court ramené à `height` (sans agrandir), dimensions paires.
pub fn proxy_size(width: u32, height: u32, target: u32) -> (u32, u32) {
    let short = width.min(height).max(1);
    if short <= target {
        return (even(width), even(height));
    }
    let scale = |v: u32| even((u64::from(v) * u64::from(target) / u64::from(short)) as u32);
    (scale(width), scale(height))
}

fn even(v: u32) -> u32 {
    (v / 2 * 2).max(2)
}

/// Génère le proxy de `source` dans `dest` (un fichier `.mov`). Écrit d'abord dans un
/// fichier temporaire puis le renomme : un proxy interrompu n'est jamais lu.
/// `progress` reçoit l'avancement dans [0, 1] ; `cancelled` permet d'abandonner.
pub fn generate_proxy(
    source: &Path,
    dest: &Path,
    target_height: u32,
    codec_kind: ProxyCodec,
    progress: &mut dyn FnMut(f32),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), MediaError> {
    let _span = tracing::trace_span!("proxy.generate", codec = ?codec_kind).entered();
    let info = probe(source)?;
    let video = info
        .video
        .clone()
        .ok_or_else(|| MediaError::NoVideoStream {
            path: source.to_owned(),
        })?;
    let fps = video.fps;
    let frame_duration = Flicks::from_frame(1, fps);
    let (width, height) = proxy_size(video.width, video.height, target_height);

    let partial = dest.with_extension("mov.part");
    let mut output = ff::format::output_as(&partial, "mov").map_err(MediaError::decode)?;
    let global_header = output
        .format()
        .flags()
        .contains(ff::format::Flags::GLOBAL_HEADER);
    let time_base = ff::Rational(fps.den as i32, fps.num as i32);
    let rate = ff::Rational(fps.num as i32, fps.den as i32);
    let (mut encoder, codec, pixel) =
        open_encoder(codec_kind, (width, height), time_base, rate, global_header)?;
    let mut stream = output.add_stream(codec).map_err(MediaError::decode)?;
    stream.set_parameters(&encoder);
    stream.set_time_base(time_base);
    output.write_header().map_err(MediaError::decode)?;
    let stream_time_base = output.stream(0).map(|s| s.time_base()).unwrap_or(time_base);

    // `prores_ks` est en 10 bits : une source 10 bits (HDR) le reste dans son proxy.
    let mut decoder = VideoDecoder::open(
        source,
        DecoderOptions {
            keep_10bit: pixel == ff::format::Pixel::YUV422P10LE,
            ..DecoderOptions::default()
        },
    )?;
    let mut scaler: Option<ff::software::scaling::Context> = None;
    let duration = info.duration;
    let mut current: Option<VideoFrame> = None;
    let mut upcoming = decoder.next_frame()?;
    let mut index: i64 = 0;

    loop {
        if cancelled() {
            drop(output);
            let _ = std::fs::remove_file(&partial);
            return Err(MediaError::decode("proxy generation cancelled"));
        }
        let time = Flicks::from_frame(index, fps);
        // Cadence constante : pour chaque instant n / fps, la dernière frame source déjà
        // commencée. Une source VFR voit ainsi certaines images dupliquées ou sautées.
        while upcoming.as_ref().is_some_and(|f| f.pts <= time) {
            current = upcoming.take();
            upcoming = decoder.next_frame()?;
        }
        let ended = upcoming.is_none()
            && current
                .as_ref()
                .is_none_or(|f| time >= f.pts + frame_duration);
        if ended || (duration > Flicks::ZERO && time >= duration) {
            break;
        }
        // Avant la première image (source qui commence un peu après 0) : la première.
        let Some(frame) = current.as_ref().or(upcoming.as_ref()) else {
            break;
        };
        let source_frame = to_ffmpeg_frame(frame);
        let scaler = match &mut scaler {
            Some(s) => s,
            None => scaler.insert(
                ff::software::scaling::Context::get(
                    source_frame.format(),
                    frame.width,
                    frame.height,
                    pixel,
                    width,
                    height,
                    ff::software::scaling::Flags::BILINEAR,
                )
                .map_err(MediaError::decode)?,
            ),
        };
        let mut scaled = ff::frame::Video::empty();
        scaler
            .run(&source_frame, &mut scaled)
            .map_err(MediaError::decode)?;
        scaled.set_pts(Some(index));
        encoder.send_frame(&scaled).map_err(MediaError::decode)?;
        write_packets(&mut encoder, &mut output, time_base, stream_time_base)?;

        index += 1;
        if duration > Flicks::ZERO {
            progress((time.0 as f64 / duration.0 as f64).clamp(0.0, 1.0) as f32);
        }
    }
    encoder.send_eof().map_err(MediaError::decode)?;
    write_packets(&mut encoder, &mut output, time_base, stream_time_base)?;
    output.write_trailer().map_err(MediaError::decode)?;
    drop(output);
    std::fs::rename(&partial, dest).map_err(|e| MediaError::Open {
        path: dest.to_owned(),
        message: e.to_string(),
    })?;
    progress(1.0);
    Ok(())
}

/// Ouvre l'encodeur du proxy. ProRes : d'abord l'encodeur matériel d'Apple
/// (`prores_videotoolbox`, ~5 fois plus rapide que `prores_ks` sur un M1 Pro, entrée NV12), puis
/// `prores_ks` (logiciel, 10 bits 4:2:2) s'il est absent ou refuse de s'ouvrir.
fn open_encoder(
    kind: ProxyCodec,
    size: (u32, u32),
    time_base: ff::Rational,
    rate: ff::Rational,
    global_header: bool,
) -> Result<(ff::encoder::Video, ff::Codec, ff::format::Pixel), MediaError> {
    let candidates: &[(&str, ff::format::Pixel)] = match kind {
        ProxyCodec::Mjpeg => &[("mjpeg", ff::format::Pixel::YUVJ420P)],
        ProxyCodec::ProRes => &[
            ("prores_videotoolbox", ff::format::Pixel::NV12),
            ("prores_ks", ff::format::Pixel::YUV422P10LE),
        ],
    };
    let mut last_error = MediaError::decode(format!("no encoder for {kind:?} proxies"));
    for &(name, pixel) in candidates {
        let Some(codec) = ff::encoder::find_by_name(name) else {
            continue;
        };
        let mut settings = ff::codec::context::Context::new_with_codec(codec)
            .encoder()
            .video()
            .map_err(MediaError::decode)?;
        settings.set_width(size.0);
        settings.set_height(size.1);
        settings.set_format(pixel);
        settings.set_time_base(time_base);
        settings.set_frame_rate(Some(rate));
        let mut flags = ff::codec::Flags::empty();
        if global_header {
            flags |= ff::codec::Flags::GLOBAL_HEADER;
        }
        let mut options = ff::Dictionary::new();
        match kind {
            ProxyCodec::Mjpeg => {
                flags |= ff::codec::Flags::QSCALE;
                // FF_QP2LAMBDA = 118 : conversion de l'échelle de quantification vers la valeur attendue.
                settings.set_global_quality(MJPEG_QUALITY * 118);
            }
            ProxyCodec::ProRes => {
                // Plage limitée, écrite dans le fichier : le lecteur la relit dans le proxy.
                settings.set_color_range(ff::color::Range::MPEG);
                // `prores_ks` : un thread par cœur (tranches d'image).
                settings.set_threading(ff::threading::Config {
                    kind: ff::threading::Type::Slice,
                    count: 0,
                });
                options.set("profile", "proxy");
            }
        }
        settings.set_flags(flags);
        match settings.open_as_with(codec, options) {
            Ok(encoder) => {
                tracing::debug!(encoder = name, "encodeur de proxy");
                return Ok((encoder, codec, pixel));
            }
            Err(e) => {
                tracing::info!(encoder = name, error = %e, "encodeur de proxy indisponible");
                last_error = MediaError::decode(e);
            }
        }
    }
    Err(last_error)
}

fn write_packets(
    encoder: &mut ff::encoder::Video,
    output: &mut ff::format::context::Output,
    encoder_time_base: ff::Rational,
    stream_time_base: ff::Rational,
) -> Result<(), MediaError> {
    let mut packet = ff::Packet::empty();
    while encoder.receive_packet(&mut packet).is_ok() {
        packet.set_stream(0);
        // prores_ks laisse la durée à 0 : le MOV perdrait sa dernière image (une image = 1
        // dans la base de temps de l'encodeur, 1 / cadence).
        if packet.duration() == 0 {
            packet.set_duration(1);
        }
        packet.rescale_ts(encoder_time_base, stream_time_base);
        packet
            .write_interleaved(output)
            .map_err(MediaError::decode)?;
        packet = ff::Packet::empty(); // neuf : `Packet::read` ne libère pas l'ancien
    }
    Ok(())
}

/// Recopie une frame CPU (plans compacts) dans une frame FFmpeg (lignes avec padding).
pub(crate) fn to_ffmpeg_frame(frame: &VideoFrame) -> ff::frame::Video {
    let format = match frame.layout {
        PixelLayout::Nv12 => ff::format::Pixel::NV12,
        PixelLayout::P010 => ff::format::Pixel::P010LE,
    };
    let mut out = ff::frame::Video::new(format, frame.width, frame.height);
    let bytes = frame.layout.bytes_per_sample() as usize;
    let y_row = frame.width as usize * bytes;
    let uv_row = frame.width.div_ceil(2) as usize * 2 * bytes;
    for (plane, source, row) in [(0, &frame.y, y_row), (1, &frame.uv, uv_row)] {
        let stride = out.stride(plane);
        let data = out.data_mut(plane);
        // Une ligne source compacte → une ligne destination de `stride` octets.
        for (index, line) in source.chunks_exact(row).enumerate() {
            let start = index * stride;
            if let Some(target) = data.get_mut(start..start + row) {
                target.copy_from_slice(line);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::VideoStreamInfo;
    use editor_core::Rational;

    fn info(width: u32, height: u32, codec: &str, pixel_format: &str) -> ProbeInfo {
        ProbeInfo {
            duration: Flicks::from_seconds(10),
            video: Some(VideoStreamInfo {
                width,
                height,
                fps: Rational::new_unchecked(30, 1),
                codec: codec.into(),
                pixel_format: pixel_format.into(),
                rotation_degrees: 0,
                variable_frame_rate: false,
                hdr: false,
                color: Default::default(),
            }),
            audio_stream_count: 1,
        }
    }

    #[test]
    fn auto_makes_a_proxy_for_4k_but_not_for_1080p() {
        assert!(proxy_wanted(
            &info(3840, 2160, "h264", "yuv420p"),
            ProxyPolicy::Auto
        ));
        assert!(!proxy_wanted(
            &info(1920, 1080, "h264", "yuv420p"),
            ProxyPolicy::Auto
        ));
    }

    #[test]
    fn auto_makes_a_proxy_for_hevc_10_bits_even_in_1080p() {
        assert!(proxy_wanted(
            &info(1920, 1080, "hevc", "yuv420p10le"),
            ProxyPolicy::Auto
        ));
    }

    #[test]
    fn a_vertical_4k_video_gets_a_proxy() {
        assert!(proxy_wanted(
            &info(2160, 3840, "h264", "yuv420p"),
            ProxyPolicy::Auto
        ));
    }

    #[test]
    fn never_and_always_override_auto() {
        assert!(!proxy_wanted(
            &info(3840, 2160, "h264", "yuv420p"),
            ProxyPolicy::Never
        ));
        assert!(proxy_wanted(
            &info(640, 360, "h264", "yuv420p"),
            ProxyPolicy::Always
        ));
    }

    #[test]
    fn audio_files_and_images_never_get_a_proxy() {
        let audio = ProbeInfo {
            video: None,
            ..info(0, 0, "", "")
        };
        assert!(!proxy_wanted(&audio, ProxyPolicy::Always));
        assert!(!proxy_wanted(
            &info(4000, 3000, "png", "rgba"),
            ProxyPolicy::Always
        ));
    }

    #[test]
    fn the_proxy_keeps_the_aspect_ratio_with_a_720_pixel_short_side() {
        assert_eq!(proxy_size(3840, 2160, 720), (1280, 720));
        assert_eq!(proxy_size(2160, 3840, 720), (720, 1280));
    }

    #[test]
    fn a_small_source_is_not_enlarged() {
        assert_eq!(proxy_size(640, 360, 720), (640, 360));
    }

    #[test]
    fn proxy_dimensions_are_even() {
        let (w, h) = proxy_size(1921, 1081, 720);
        assert_eq!((w % 2, h % 2), (0, 0));
    }
}
