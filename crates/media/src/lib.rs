//! Accès aux fichiers média via FFmpeg. Voir `README.md`.

mod analysis;
mod audio;
mod color;
mod composition;
mod decode;
mod encode;
mod error;
mod ffi;
mod fingerprint;
mod input;
#[cfg(target_os = "macos")]
mod macos_surface;
mod probe;
mod proxy;
mod remux;
mod rgba_video;
mod still;
mod tempo;
mod thumbnail;
mod vector;
mod web;

pub use analysis::{
    AudioAnalysis, Loudness, LoudnessMeter, Waveform, analyze_audio, normalization_gain_db,
};
pub use audio::{AudioChunk, AudioDecoder};
pub use color::{ColorInfo, ColorMatrix, Transfer};
pub use composition::{
    CompositionRefusal, MAX_PAGE_BYTES, is_composition, probe_composition, read_page,
};
pub use decode::{
    DecoderOptions, GpuSurface, PixelLayout, VideoDecoder, VideoFrame, live_gpu_frames,
};
pub use encode::{
    AudioCodec, AudioEncodeConfig, Container, EncoderInfo, Muxer, RateControl, VideoCodec,
    VideoEncodeConfig, available_video_encoders, encoder_catalog, known_encoders, probe_encoder,
    set_encoder_probe,
};
pub use error::MediaError;
pub use fingerprint::fingerprint;
pub use input::{check_local_file, is_local_file, is_remote_path};
#[cfg(target_os = "macos")]
pub use macos_surface::MacSurface;
pub use probe::{
    AudioStreamDetails, ProbeInfo, VideoStreamInfo, probe, probe_svg, probe_with_audio, recorded_at,
};
pub use proxy::{
    DEFAULT_PROXY_HEIGHT, ProxyCodec, ProxyPolicy, generate_proxy, proxy_size, proxy_wanted,
};
pub use remux::{CopiedRange, copy_video_range};
pub use rgba_video::{RgbaFrame, RgbaVideo, rgba_video_thumbnail};
pub use still::{RgbaImage, decode_still_rgba};
pub use tempo::Tempo;
pub use thumbnail::{displayed_size, frame_to_rgba, nv12_to_thumbnail, scale_rgba, thumbnail};
pub use vector::{
    Drawing, DrawnPart, MAX_EXPANDED_NODES, Svg, SvgLayer, SvgRaster, SvgRefusal, SvgShape,
    SvgText, is_svg, parse_svg, read_svg,
};

/// Initialise FFmpeg une fois pour tout le processus. Appels suivants sans effet.
pub fn init() -> Result<(), MediaError> {
    // `OnceLock` garantit qu'un bloc ne s'exécute qu'une fois, même entre threads.
    static INIT: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    INIT.get_or_init(|| {
        ffmpeg_next::init().map_err(|e| e.to_string())?;
        ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Error);
        Ok(())
    })
    .clone()
    .map_err(|message| MediaError::Init { message })
}
pub use web::{
    WEB_AUDIO_BITRATE, WEB_BITRATE, WebFacts, WebPlan, index_before_data, inspect_for_web,
    is_cancelled as web_cancelled, jpeg_from_rgba, poster_jpeg, remux_faststart, transcode_for_web,
    web_encoder, web_fps, web_plan, web_size,
};
