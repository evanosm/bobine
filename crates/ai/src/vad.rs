//! Détection de la parole (VAD) : le modèle Silero, exécuté par whisper.cpp (version ggml du
//! même modèle). Repli sans modèle : seuil d'énergie (`silences::rms_speech`).

use crate::silences::Span;
use std::path::Path;
use whisper_rs::{WhisperVadContext, WhisperVadContextParams, WhisperVadParams};

/// Passages parlés de `samples` (16 kHz mono), en secondes.
pub fn detect_speech(model: &Path, samples: &[f32]) -> Result<Vec<Span>, whisper_rs::WhisperError> {
    let mut context_params = WhisperVadContextParams::new();
    context_params.set_n_threads(crate::transcript::background_threads() as i32);
    let mut vad = WhisperVadContext::new(&model.to_string_lossy(), context_params)?;
    let mut params = WhisperVadParams::new();
    // Réglages fins laissés à la suppression des silences : ici, la parole brute.
    params.set_min_silence_duration(100);
    params.set_min_speech_duration(100);
    params.set_speech_pad(0);
    let segments = vad.segments_from_samples(params, samples)?;
    // Les temps de whisper.cpp sont en centièmes de seconde.
    Ok(segments
        .map(|s| Span::new(f64::from(s.start) / 100.0, f64::from(s.end) / 100.0))
        .collect())
}
