use serde::Serialize;
use specta::Type;
use std::path::PathBuf;

/// Erreurs média. Chaque variante a un `code` stable que l'UI traduit (FR/EN) ;
/// le message anglais (via `Display`) sert aux logs et au LLM.
// `thiserror` génère `Display` et `std::error::Error` à partir des attributs `#[error]`.
#[derive(Debug, Clone, thiserror::Error, Serialize, Type)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum MediaError {
    #[error("FFmpeg initialization failed: {message}")]
    Init { message: String },

    #[error("cannot open {path:?}: {message}")]
    Open { path: PathBuf, message: String },

    #[error("{path:?} has no video stream")]
    NoVideoStream { path: PathBuf },

    #[error("{path:?} has no audio stream")]
    NoAudioStream { path: PathBuf },

    #[error("unsupported codec in {path:?}: {codec}")]
    UnsupportedCodec { path: PathBuf, codec: String },

    #[error("decoding failed: {message}")]
    Decode { message: String },

    /// SVG refusé (0.6-D) : trop gros, trop complexe, trop imbriqué ou illisible.
    #[error("SVG refused ({reason}): {path:?}")]
    SvgRefused {
        path: PathBuf,
        reason: crate::vector::SvgRefusal,
    },

    /// Page HyperFrames refusée (0.9) : trop grosse, pas une composition, réglages hors bornes.
    #[error("composition refused ({reason}): {path:?}")]
    CompositionRefused {
        path: PathBuf,
        reason: crate::composition::CompositionRefusal,
    },
}

impl MediaError {
    pub(crate) fn decode(e: impl std::fmt::Display) -> MediaError {
        MediaError::Decode {
            message: e.to_string(),
        }
    }
}
