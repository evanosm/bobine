//! Encodage et mux pour l'export (knowledge/05) : images RGBA rendues par wgpu et son mixé
//! en f32 → fichier MP4, MOV, WAV ou MP3.
//!
//! FFmpeg LGPL uniquement (knowledge/01) : pas de libx264/libx265. H.264 et HEVC passent par
//! les encodeurs matériels (NVENC, AMF, Quick Sync, VideoToolbox, MediaFoundation) ou par
//! les encodeurs logiciels compatibles LGPL (OpenH264, Kvazaar). ProRes : `prores_ks`.
//!
//! Chaque encodeur ne sait pas tout faire : le catalogue (`EncoderInfo`) dit ce qu'il gère,
//! pour que l'UI grise un paramètre non supporté avec une explication, au lieu de l'ignorer
//! en silence.

use crate::{MediaError, ffi};
use editor_core::Rational;
use ffmpeg_next as ff;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    H264,
    Hevc,
    Prores,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AudioCodec {
    Aac,
    /// PCM 24 bits (WAV, MOV).
    Pcm,
    Mp3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Container {
    Mp4,
    Mov,
    Wav,
    Mp3,
}

impl Container {
    pub fn extension(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mov => "mov",
            Container::Wav => "wav",
            Container::Mp3 => "mp3",
        }
    }

    fn ffmpeg_name(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mov => "mov",
            Container::Wav => "wav",
            Container::Mp3 => "mp3",
        }
    }

    pub fn has_video(self) -> bool {
        matches!(self, Container::Mp4 | Container::Mov)
    }
}

/// Mode de débit vidéo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RateControl {
    /// Débit constant.
    Cbr,
    /// Débit variable, avec un maximum.
    Vbr,
    /// Qualité constante (échelle type CRF : 0 = sans perte visible, 51 = la plus faible).
    Quality,
}

/// Ce que sait faire un encodeur vidéo. L'UI grise ce qui n'y figure pas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EncoderInfo {
    /// Nom FFmpeg (`h264_nvenc`…), stable : enregistré dans les préréglages.
    pub name: String,
    /// Nom lisible (« NVIDIA NVENC »).
    pub label: String,
    pub codec: VideoCodec,
    pub hardware: bool,
    pub rate_controls: Vec<RateControl>,
    pub b_frames: bool,
    pub ten_bit: bool,
    /// Profils réglables, vide = profil choisi par l'encodeur.
    pub profiles: Vec<String>,
}

#[allow(clippy::too_many_arguments)] // une ligne du catalogue : plus lisible qu'une struct
fn info(
    name: &str,
    label: &str,
    codec: VideoCodec,
    hardware: bool,
    rate_controls: &[RateControl],
    b_frames: bool,
    ten_bit: bool,
    profiles: &[&str],
) -> EncoderInfo {
    EncoderInfo {
        name: name.into(),
        label: label.into(),
        codec,
        hardware,
        rate_controls: rate_controls.to_vec(),
        b_frames,
        ten_bit,
        profiles: profiles.iter().map(|p| (*p).to_owned()).collect(),
    }
}

/// Encodeurs présents dans le FFmpeg lié, dans l'ordre de préférence du mode « Auto »
/// (matériel d'abord). Seuls ceux qui s'ouvrent sur la machine sont proposés.
pub fn encoder_catalog() -> Vec<EncoderInfo> {
    let mut list = known_encoders();
    list.retain(|e| ff::encoder::find_by_name(&e.name).is_some());
    list
}

/// Tous les encodeurs que l'app sait piloter, présents ou non dans ce FFmpeg (les tests
/// simulent ainsi une machine NVIDIA depuis un Mac).
pub fn known_encoders() -> Vec<EncoderInfo> {
    use RateControl::*;
    use VideoCodec::*;
    let all = &[Cbr, Vbr, Quality];
    vec![
        info(
            "h264_nvenc",
            "NVIDIA NVENC",
            H264,
            true,
            all,
            true,
            false,
            &["baseline", "main", "high"],
        ),
        info(
            "hevc_nvenc",
            "NVIDIA NVENC",
            Hevc,
            true,
            all,
            true,
            true,
            &["main", "main10"],
        ),
        info(
            "h264_videotoolbox",
            "Apple VideoToolbox",
            H264,
            true,
            &[Cbr, Vbr],
            true,
            false,
            &["baseline", "main", "high"],
        ),
        info(
            "hevc_videotoolbox",
            "Apple VideoToolbox",
            Hevc,
            true,
            &[Cbr, Vbr],
            false,
            true,
            &["main", "main10"],
        ),
        info(
            "h264_amf",
            "AMD AMF",
            H264,
            true,
            all,
            true,
            false,
            &["constrained_baseline", "main", "high"],
        ),
        info(
            "hevc_amf",
            "AMD AMF",
            Hevc,
            true,
            all,
            false,
            true,
            &["main", "main10"],
        ),
        info(
            "h264_qsv",
            "Intel Quick Sync",
            H264,
            true,
            all,
            true,
            false,
            &["baseline", "main", "high"],
        ),
        info(
            "hevc_qsv",
            "Intel Quick Sync",
            Hevc,
            true,
            all,
            true,
            true,
            &["main", "main10"],
        ),
        info(
            "h264_mf",
            "Windows Media Foundation",
            H264,
            false,
            all,
            false,
            false,
            &[],
        ),
        info(
            "hevc_mf",
            "Windows Media Foundation",
            Hevc,
            false,
            all,
            false,
            false,
            &[],
        ),
        info(
            "libopenh264",
            "OpenH264 (logiciel)",
            H264,
            false,
            &[Cbr],
            false,
            false,
            &["constrained_baseline", "main", "high"],
        ),
        info(
            "libkvazaar",
            "Kvazaar (logiciel)",
            Hevc,
            false,
            &[Cbr, Quality],
            false,
            false,
            &[],
        ),
        info(
            "prores_ks",
            "ProRes (logiciel)",
            Prores,
            false,
            &[],
            false,
            true,
            &["proxy", "lt", "standard", "hq"],
        ),
    ]
}

/// Test d'un encodeur choisi par l'app à la place de `try_open` (voir `set_encoder_probe`).
static ENCODER_PROBE: OnceLock<fn(&EncoderInfo) -> bool> = OnceLock::new();

/// Remplace le test des encodeurs, à appeler avant le premier `available_video_encoders`.
/// L'app teste chaque encodeur dans un processus enfant : un pilote ou une bibliothèque qui
/// plante pendant le test (Kvazaar sous Windows en 0.3.1) ne doit pas emporter l'app.
pub fn set_encoder_probe(probe: fn(&EncoderInfo) -> bool) {
    let _ = ENCODER_PROBE.set(probe);
}

/// Teste un encodeur du catalogue par son nom, dans CE processus (celui de l'enfant lancé
/// par l'app). Faux si FFmpeg ne s'initialise pas ou si l'encodeur est inconnu.
pub fn probe_encoder(name: &str) -> bool {
    if crate::init().is_err() {
        return false;
    }
    encoder_catalog()
        .iter()
        .find(|e| e.name == name)
        .is_some_and(try_open)
}

/// Encodeurs vidéo utilisables sur cette machine : présents dans FFmpeg ET qui s'ouvrent
/// (un encodeur NVIDIA est compilé partout, mais ne s'ouvre qu'avec une carte NVIDIA).
/// Calculé une fois (environ une seconde), puis gardé.
pub fn available_video_encoders() -> Vec<EncoderInfo> {
    static CACHE: OnceLock<Vec<EncoderInfo>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            if crate::init().is_err() {
                return Vec::new();
            }
            let probe = ENCODER_PROBE.get().copied().unwrap_or(try_open);
            encoder_catalog()
                .into_iter()
                .filter(|e| {
                    let ok = probe(e);
                    tracing::info!(encoder = e.name, ok, "test d'encodeur");
                    ok
                })
                .collect()
        })
        .clone()
}

/// Ouvre l'encodeur sur une petite image : c'est le seul moyen fiable de savoir s'il marche.
fn try_open(info: &EncoderInfo) -> bool {
    let config = VideoEncodeConfig {
        encoder: info.name.clone(),
        width: 640,
        height: 360,
        fps: Rational::new_unchecked(30, 1),
        ten_bit: info.codec == VideoCodec::Prores,
        rate_control: info
            .rate_controls
            .first()
            .copied()
            .unwrap_or(RateControl::Cbr),
        bitrate: 2_000_000,
        max_bitrate: None,
        quality: 23,
        gop: 60,
        b_frames: 0,
        profile: None,
    };
    // Ouvrir ne suffit pas (AMF s'ouvre sans carte AMD, Media Foundation HEVC échoue à la
    // première image) : on encode quelques images vides et on attend au moins un paquet.
    let Ok((mut encoder, format)) = open_video_encoder(&config, false) else {
        return false;
    };
    let mut packets = 0;
    // Les paquets sont lus après chaque image : certains encodeurs (multi-threads) refusent
    // une nouvelle image tant que la précédente n'a pas été récupérée.
    let mut drain = |encoder: &mut ff::encoder::Video| {
        let mut packet = ff::Packet::empty();
        while encoder.receive_packet(&mut packet).is_ok() {
            packets += 1;
            packet = ff::Packet::empty();
        }
    };
    for pts in 0..3 {
        let mut frame = ff::frame::Video::new(format, config.width, config.height);
        frame.set_pts(Some(pts));
        if encoder.send_frame(&frame).is_err() {
            return false;
        }
        drain(&mut encoder);
    }
    if encoder.send_eof().is_err() {
        return false;
    }
    drain(&mut encoder);
    packets > 0
}

/// Réglages de l'encodeur vidéo (déjà résolus par l'app : plus de « celle de la séquence »).
#[derive(Debug, Clone, PartialEq)]
pub struct VideoEncodeConfig {
    pub encoder: String,
    pub width: u32,
    pub height: u32,
    pub fps: Rational,
    pub ten_bit: bool,
    pub rate_control: RateControl,
    /// Débit cible en bits/s (CBR, VBR).
    pub bitrate: u64,
    /// Débit maximum (VBR), `None` = 1,5 × la cible.
    pub max_bitrate: Option<u64>,
    /// Qualité constante, 0-51 (plus bas = meilleur).
    pub quality: u8,
    /// Intervalle entre images clés, en images.
    pub gop: u32,
    pub b_frames: u32,
    pub profile: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioEncodeConfig {
    pub codec: AudioCodec,
    pub sample_rate: u32,
    pub channels: u16,
    /// Bits/s (AAC, MP3). Ignoré en PCM.
    pub bitrate: u64,
}

/// Options propres à chaque encodeur (`-rc`, `-cq`, `-profile`…).
fn encoder_options(config: &VideoEncodeConfig) -> ff::Dictionary<'static> {
    let mut o = ff::Dictionary::new();
    let name = config.encoder.as_str();
    let quality = config.quality.min(51);
    let profile = config.profile.clone().or_else(|| {
        // 10 bits en HEVC = profil Main 10.
        (config.ten_bit && name.starts_with("hevc")).then(|| "main10".to_owned())
    });
    if name.ends_with("_nvenc") {
        o.set("preset", "p5");
        match config.rate_control {
            RateControl::Cbr => o.set("rc", "cbr"),
            RateControl::Vbr => o.set("rc", "vbr"),
            RateControl::Quality => {
                o.set("rc", "vbr");
                o.set("cq", &quality.to_string());
            }
        }
    } else if name.ends_with("_amf") {
        o.set("quality", "quality");
        match config.rate_control {
            RateControl::Cbr => o.set("rc", "cbr"),
            RateControl::Vbr => o.set("rc", "vbr_peak"),
            RateControl::Quality => {
                o.set("rc", "cqp");
                for key in ["qp_i", "qp_p", "qp_b"] {
                    o.set(key, &quality.to_string());
                }
            }
        }
    } else if name.ends_with("_qsv") {
        if config.rate_control == RateControl::Quality {
            o.set("global_quality", &quality.to_string());
        }
    } else if name.ends_with("_mf") {
        match config.rate_control {
            RateControl::Cbr => o.set("rate_control", "cbr"),
            RateControl::Vbr => o.set("rate_control", "pc_vbr"),
            RateControl::Quality => {
                o.set("rate_control", "quality");
                // Media Foundation : 0-100, plus haut = meilleur.
                let mf = 100 - u32::from(quality) * 100 / 51;
                o.set("quality", &mf.to_string());
            }
        }
    } else if name == "libopenh264" {
        o.set("rc_mode", "bitrate");
        o.set("allow_skip_frames", "0");
    } else if name == "libkvazaar" && config.rate_control == RateControl::Quality {
        o.set("kvazaar-params", &format!("qp={quality}"));
    } else if name.ends_with("_videotoolbox") && config.rate_control == RateControl::Cbr {
        o.set("constant_bit_rate", "1");
    }
    if let Some(profile) = profile {
        o.set("profile", &profile);
    }
    o
}

/// Pixel format d'entrée de l'encodeur, choisi parmi ceux qu'il accepte.
fn pixel_format(codec: &ff::Codec, ten_bit: bool, prores: bool) -> Option<ff::format::Pixel> {
    use ff::format::Pixel;
    let accepted: Vec<Pixel> = codec.video().ok()?.formats()?.collect();
    let wanted: &[Pixel] = if prores {
        // `prores_ks` : planaire 10 bits ; `prores_videotoolbox` : biplanaire 10 bits (P210).
        &[Pixel::YUV422P10LE, Pixel::P210LE]
    } else if ten_bit {
        &[Pixel::P010LE, Pixel::YUV420P10LE]
    } else {
        &[Pixel::NV12, Pixel::YUV420P]
    };
    wanted.iter().copied().find(|p| accepted.contains(p))
}

struct VideoTrack {
    encoder: ff::encoder::Video,
    stream_index: usize,
    time_base: ff::Rational,
    width: u32,
    height: u32,
    format: ff::format::Pixel,
    /// RGBA (8 ou 16 bits) → format de l'encodeur, matrice BT.709, plage limitée.
    scaler: Option<(bool, ff::software::scaling::Context)>,
    next_pts: i64,
}

struct AudioTrack {
    encoder: ff::encoder::Audio,
    stream_index: usize,
    time_base: ff::Rational,
    channels: u16,
    rate: u32,
    /// Échantillons par trame d'encodeur (1024 en AAC, 1152 en MP3, libre en PCM).
    frame_size: usize,
    resampler: ff::software::resampling::Context,
    pending: VecDeque<f32>,
    next_pts: i64,
}

fn open_video_encoder(
    config: &VideoEncodeConfig,
    global_header: bool,
) -> Result<(ff::encoder::Video, ff::format::Pixel), MediaError> {
    crate::init()?;
    let codec = ff::encoder::find_by_name(&config.encoder)
        .ok_or_else(|| MediaError::decode(format!("encoder {} not found", config.encoder)))?;
    let prores = config.encoder.starts_with("prores");
    let format = pixel_format(&codec, config.ten_bit, prores).ok_or_else(|| {
        MediaError::decode(format!("no usable pixel format for {}", config.encoder))
    })?;
    let mut settings = ff::codec::context::Context::new_with_codec(codec)
        .encoder()
        .video()
        .map_err(MediaError::decode)?;
    settings.set_width(config.width);
    settings.set_height(config.height);
    settings.set_format(format);
    let time_base = ff::Rational(config.fps.den as i32, config.fps.num as i32);
    settings.set_time_base(time_base);
    settings.set_frame_rate(Some(ff::Rational(
        config.fps.num as i32,
        config.fps.den as i32,
    )));
    settings.set_gop(config.gop.max(1));
    // VideoToolbox (FFmpeg 9) range ses images B en pyramide mais ne recule les dts que d'une
    // image : le mux MP4 refuse alors le paquet (« pts < dts », export impossible sous macOS).
    let b_frames = if config.encoder.ends_with("_videotoolbox") {
        0
    } else {
        config.b_frames
    };
    settings.set_max_b_frames(b_frames as usize);
    if config.rate_control != RateControl::Quality && !prores {
        settings.set_bit_rate(config.bitrate as usize);
        let max = match config.rate_control {
            RateControl::Cbr => config.bitrate,
            _ => config.max_bitrate.unwrap_or(config.bitrate * 3 / 2),
        };
        settings.set_max_bit_rate(max as usize);
    }
    // Rec.709, plage limitée (knowledge/05 : HDR hors POC).
    settings.set_colorspace(ff::color::Space::BT709);
    settings.set_color_range(ff::color::Range::MPEG);
    settings.set_color_primaries(ff::color::Primaries::BT709);
    settings.set_color_transfer_characteristic(ff::color::TransferCharacteristic::BT709);
    if global_header {
        settings.set_flags(ff::codec::Flags::GLOBAL_HEADER);
    }
    let encoder = settings
        .open_as_with(codec, encoder_options(config))
        .map_err(|e| MediaError::decode(format!("{}: {e}", config.encoder)))?;
    Ok((encoder, format))
}

/// Fichier en cours d'écriture. Les images et le son doivent arriver dans l'ordre du temps
/// (le mux entrelace les deux flux au fil de l'eau).
pub struct Muxer {
    output: ff::format::context::Output,
    video: Option<VideoTrack>,
    audio: Option<AudioTrack>,
}

impl Muxer {
    pub fn create(
        path: &Path,
        container: Container,
        video: Option<&VideoEncodeConfig>,
        audio: Option<&AudioEncodeConfig>,
    ) -> Result<Muxer, MediaError> {
        Muxer::create_with(path, container, video, audio, false)
    }

    /// MP4 lisible pendant le téléchargement (`faststart` : index en tête, recopié à la fin
    /// par FFmpeg) : version web d'un partage (`docs/compte/partage.md` §9).
    pub fn create_faststart(
        path: &Path,
        video: Option<&VideoEncodeConfig>,
        audio: Option<&AudioEncodeConfig>,
    ) -> Result<Muxer, MediaError> {
        Muxer::create_with(path, Container::Mp4, video, audio, true)
    }

    fn create_with(
        path: &Path,
        container: Container,
        video: Option<&VideoEncodeConfig>,
        audio: Option<&AudioEncodeConfig>,
        faststart: bool,
    ) -> Result<Muxer, MediaError> {
        crate::init()?;
        let mut output =
            ff::format::output_as(path, container.ffmpeg_name()).map_err(|e| MediaError::Open {
                path: path.to_owned(),
                message: e.to_string(),
            })?;
        let global_header = output
            .format()
            .flags()
            .contains(ff::format::Flags::GLOBAL_HEADER);

        let mut video_track = None;
        if let Some(config) = video.filter(|_| container.has_video()) {
            let (encoder, format) = open_video_encoder(config, global_header)?;
            let codec = ff::encoder::find_by_name(&config.encoder)
                .ok_or_else(|| MediaError::decode("encoder vanished"))?;
            let mut stream = output.add_stream(codec).map_err(MediaError::decode)?;
            stream.set_parameters(&encoder);
            let time_base = ff::Rational(config.fps.den as i32, config.fps.num as i32);
            stream.set_time_base(time_base);
            video_track = Some(VideoTrack {
                encoder,
                stream_index: stream.index(),
                time_base,
                width: config.width,
                height: config.height,
                format,
                scaler: None,
                next_pts: 0,
            });
        }

        let mut audio_track = None;
        if let Some(config) = audio {
            let (name, formats): (&str, &[ff::format::Sample]) = match config.codec {
                AudioCodec::Aac => (
                    "aac",
                    &[ff::format::Sample::F32(ff::format::sample::Type::Planar)],
                ),
                AudioCodec::Mp3 => (
                    "libmp3lame",
                    &[
                        ff::format::Sample::F32(ff::format::sample::Type::Planar),
                        ff::format::Sample::I16(ff::format::sample::Type::Planar),
                    ],
                ),
                // 24 bits, rangés dans des entiers de 32 bits par FFmpeg.
                AudioCodec::Pcm => (
                    "pcm_s24le",
                    &[ff::format::Sample::I32(ff::format::sample::Type::Packed)],
                ),
            };
            let codec = ff::encoder::find_by_name(name)
                .ok_or_else(|| MediaError::decode(format!("audio encoder {name} not found")))?;
            let accepted: Vec<ff::format::Sample> = codec
                .audio()
                .ok()
                .and_then(|a| a.formats())
                .map(|f| f.collect())
                .unwrap_or_default();
            let sample_format = formats
                .iter()
                .copied()
                .find(|f| accepted.contains(f))
                .or_else(|| accepted.first().copied())
                .ok_or_else(|| MediaError::decode("no audio sample format"))?;
            let layout = ff::ChannelLayout::default(i32::from(config.channels));
            let mut settings = ff::codec::context::Context::new_with_codec(codec)
                .encoder()
                .audio()
                .map_err(MediaError::decode)?;
            settings.set_rate(config.sample_rate as i32);
            settings.set_format(sample_format);
            settings.set_channel_layout(layout);
            let time_base = ff::Rational(1, config.sample_rate as i32);
            settings.set_time_base(time_base);
            if config.codec != AudioCodec::Pcm {
                settings.set_bit_rate(config.bitrate as usize);
            }
            if global_header {
                settings.set_flags(ff::codec::Flags::GLOBAL_HEADER);
            }
            let encoder = settings
                .open_as(codec)
                .map_err(|e| MediaError::decode(format!("{name}: {e}")))?;
            let mut stream = output.add_stream(codec).map_err(MediaError::decode)?;
            stream.set_parameters(&encoder);
            stream.set_time_base(time_base);
            let frame_size = match encoder.frame_size() {
                0 => 1024,
                n => n as usize,
            };
            let resampler = ff::software::resampling::Context::get(
                ff::format::Sample::F32(ff::format::sample::Type::Packed),
                layout,
                config.sample_rate,
                sample_format,
                layout,
                config.sample_rate,
            )
            .map_err(MediaError::decode)?;
            audio_track = Some(AudioTrack {
                encoder,
                stream_index: stream.index(),
                time_base,
                channels: config.channels,
                rate: config.sample_rate,
                frame_size,
                resampler,
                pending: VecDeque::new(),
                next_pts: 0,
            });
        }

        if faststart {
            let mut options = ff::Dictionary::new();
            options.set("movflags", "+faststart");
            output
                .write_header_with(options)
                .map_err(MediaError::decode)?;
        } else {
            output.write_header().map_err(MediaError::decode)?;
        }
        Ok(Muxer {
            output,
            video: video_track,
            audio: audio_track,
        })
    }

    pub fn has_video(&self) -> bool {
        self.video.is_some()
    }

    /// Format de pixels et taille qu'attend l'encodeur vidéo (`write_frame`).
    pub(crate) fn video_input(&self) -> Option<(ff::format::Pixel, u32, u32)> {
        self.video.as_ref().map(|t| (t.format, t.width, t.height))
    }

    /// Ajoute une image déjà au format et à la taille de l'encodeur (`video_input`), en BT.709
    /// plage limitée : version web d'un partage, sans passer par le RGBA.
    pub(crate) fn write_frame(&mut self, mut frame: ff::frame::Video) -> Result<(), MediaError> {
        let Some(track) = self.video.as_mut() else {
            return Ok(());
        };
        frame.set_pts(Some(track.next_pts));
        frame.set_color_space(ff::color::Space::BT709);
        frame.set_color_range(ff::color::Range::MPEG);
        track.next_pts += 1;
        track
            .encoder
            .send_frame(&frame)
            .map_err(MediaError::decode)?;
        let (index, time_base) = (track.stream_index, track.time_base);
        drain_video(&mut track.encoder, &mut self.output, index, time_base)
    }

    /// Ajoute une image RGBA (lignes compactes ; 16 bits par composante si `sixteen_bit`).
    pub fn write_video(&mut self, rgba: &[u8], sixteen_bit: bool) -> Result<(), MediaError> {
        let Some(track) = self.video.as_mut() else {
            return Ok(());
        };
        let input_format = if sixteen_bit {
            ff::format::Pixel::RGBA64LE
        } else {
            ff::format::Pixel::RGBA
        };
        let mut input = ff::frame::Video::new(input_format, track.width, track.height);
        let row = track.width as usize * if sixteen_bit { 8 } else { 4 };
        let stride = input.stride(0);
        {
            let data = input.data_mut(0);
            for (index, line) in rgba
                .chunks_exact(row)
                .take(track.height as usize)
                .enumerate()
            {
                if let Some(target) = data.get_mut(index * stride..index * stride + row) {
                    target.copy_from_slice(line);
                }
            }
        }
        let rebuild = track
            .scaler
            .as_ref()
            .is_none_or(|(sb, _)| *sb != sixteen_bit);
        if rebuild {
            let mut scaler = ff::software::scaling::Context::get(
                input_format,
                track.width,
                track.height,
                track.format,
                track.width,
                track.height,
                ff::software::scaling::Flags::BICUBIC,
            )
            .map_err(MediaError::decode)?;
            // L'image rendue est en RGB plage complète ; la vidéo en BT.709 plage limitée.
            ffi::scaler_rgb_to_bt709(&mut scaler);
            track.scaler = Some((sixteen_bit, scaler));
        }
        let mut converted = ff::frame::Video::empty();
        if let Some((_, scaler)) = track.scaler.as_mut() {
            scaler
                .run(&input, &mut converted)
                .map_err(MediaError::decode)?;
        }
        converted.set_pts(Some(track.next_pts));
        converted.set_color_space(ff::color::Space::BT709);
        converted.set_color_range(ff::color::Range::MPEG);
        track.next_pts += 1;
        track
            .encoder
            .send_frame(&converted)
            .map_err(MediaError::decode)?;
        let (index, time_base) = (track.stream_index, track.time_base);
        drain_video(&mut track.encoder, &mut self.output, index, time_base)
    }

    /// Ajoute du son (f32 entrelacé, au format donné à `create`).
    pub fn write_audio(&mut self, samples: &[f32]) -> Result<(), MediaError> {
        let Some(track) = self.audio.as_mut() else {
            return Ok(());
        };
        track.pending.extend(samples.iter().copied());
        let chunk = track.frame_size * usize::from(track.channels);
        while track.pending.len() >= chunk {
            let block: Vec<f32> = track.pending.drain(..chunk).collect();
            encode_audio_block(track, &block, &mut self.output)?;
        }
        Ok(())
    }

    /// Vide les encodeurs et termine le fichier. Sans cet appel, le fichier est illisible.
    pub fn finish(mut self) -> Result<(), MediaError> {
        if let Some(track) = self.audio.as_mut() {
            // Dernière trame, plus courte : autorisée par FFmpeg pour la dernière seulement.
            if !track.pending.is_empty() {
                let block: Vec<f32> = track.pending.drain(..).collect();
                encode_audio_block(track, &block, &mut self.output)?;
            }
            track.encoder.send_eof().map_err(MediaError::decode)?;
            let (index, time_base) = (track.stream_index, track.time_base);
            drain_audio(&mut track.encoder, &mut self.output, index, time_base)?;
        }
        if let Some(track) = self.video.as_mut() {
            track.encoder.send_eof().map_err(MediaError::decode)?;
            let (index, time_base) = (track.stream_index, track.time_base);
            drain_video(&mut track.encoder, &mut self.output, index, time_base)?;
        }
        self.output.write_trailer().map_err(MediaError::decode)
    }
}

fn encode_audio_block(
    track: &mut AudioTrack,
    block: &[f32],
    output: &mut ff::format::context::Output,
) -> Result<(), MediaError> {
    let channels = usize::from(track.channels);
    let frames = block.len() / channels;
    let layout = ff::ChannelLayout::default(i32::from(track.channels));
    let mut input = ff::frame::Audio::new(
        ff::format::Sample::F32(ff::format::sample::Type::Packed),
        frames,
        layout,
    );
    input.set_rate(track.rate);
    {
        let data = input.data_mut(0);
        // `as_chunks_mut` : la mémoire vue par paquets de 4 octets (un f32 chacun).
        for (target, sample) in data.as_chunks_mut::<4>().0.iter_mut().zip(block) {
            *target = sample.to_ne_bytes();
        }
    }
    let mut converted = ff::frame::Audio::empty();
    track
        .resampler
        .run(&input, &mut converted)
        .map_err(MediaError::decode)?;
    converted.set_pts(Some(track.next_pts));
    track.next_pts += frames as i64;
    track
        .encoder
        .send_frame(&converted)
        .map_err(MediaError::decode)?;
    let (index, time_base) = (track.stream_index, track.time_base);
    drain_audio(&mut track.encoder, output, index, time_base)
}

fn drain_video(
    encoder: &mut ff::encoder::Video,
    output: &mut ff::format::context::Output,
    stream_index: usize,
    time_base: ff::Rational,
) -> Result<(), MediaError> {
    let stream_time_base = output
        .stream(stream_index)
        .map(|s| s.time_base())
        .unwrap_or(time_base);
    let mut packet = ff::Packet::empty();
    while encoder.receive_packet(&mut packet).is_ok() {
        packet.set_stream(stream_index);
        // Base de temps de l'encodeur = 1 / cadence : une image dure 1. prores_ks laisse la
        // durée à 0 ; le MOV excluait alors la dernière image de sa liste de montage.
        if packet.duration() <= 0 {
            packet.set_duration(1);
        }
        packet.rescale_ts(time_base, stream_time_base);
        packet
            .write_interleaved(output)
            .map_err(MediaError::decode)?;
        packet = ff::Packet::empty(); // neuf : `Packet::read` ne libère pas l'ancien
    }
    Ok(())
}

fn drain_audio(
    encoder: &mut ff::encoder::Audio,
    output: &mut ff::format::context::Output,
    stream_index: usize,
    time_base: ff::Rational,
) -> Result<(), MediaError> {
    let stream_time_base = output
        .stream(stream_index)
        .map(|s| s.time_base())
        .unwrap_or(time_base);
    let mut packet = ff::Packet::empty();
    while encoder.receive_packet(&mut packet).is_ok() {
        packet.set_stream(stream_index);
        packet.rescale_ts(time_base, stream_time_base);
        packet
            .write_interleaved(output)
            .map_err(MediaError::decode)?;
        packet = ff::Packet::empty();
    }
    Ok(())
}
