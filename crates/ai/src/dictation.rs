//! Dictée à l'agent (V2, knowledge/12 « Voix ») : une commande courte, transcrite au
//! relâchement de la touche par whisper.cpp, en local. L'audio ne quitte jamais la machine.
//!
//! Le modèle est chargé au DÉBUT de l'écoute (pendant que l'utilisateur parle) : au
//! relâchement, il ne reste que la transcription. Les échantillons sont fournis par
//! l'appelant (micro, crate `audio`) ; cette crate n'ouvre aucun périphérique.

use crate::transcript::SAMPLE_RATE;
use std::path::Path;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

/// Un modèle whisper chargé, prêt à transcrire une phrase.
pub struct Dictation {
    context: WhisperContext,
}

impl Dictation {
    /// Charge le modèle (quelques centaines de ms pour `base`).
    pub fn load(model: &Path) -> Result<Dictation, whisper_rs::WhisperError> {
        let context = WhisperContext::new_with_params(model, WhisperContextParameters::default())?;
        Ok(Dictation { context })
    }

    /// Transcrit une phrase (16 kHz mono). `language` : `None` = détection automatique.
    /// Renvoie le texte, espaces de début et de fin retirés.
    pub fn transcribe(
        &self,
        samples: &[f32],
        language: Option<&str>,
    ) -> Result<String, whisper_rs::WhisperError> {
        // Moins d'un dixième de seconde : rien à transcrire (appui trop bref).
        if samples.len() < SAMPLE_RATE as usize / 10 {
            return Ok(String::new());
        }
        let mut state = self.context.create_state()?;
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(language.or(Some("auto")));
        // Une commande tient en un segment : plus rapide, et pas d'horodatage au mot.
        params.set_single_segment(true);
        params.set_no_context(true);
        // Whisper encode toujours une fenêtre de 30 s (1 500 positions) ; une commande en dure
        // quelques-unes. On réduit la fenêtre à la durée réelle (+ 2 s de marge ;
        // avec 1 s, les derniers mots sautaient parfois) : c'est ce qui
        // tient la latence (knowledge/12 : relâchement → texte < 1,5 s).
        let seconds = samples.len() as f32 / SAMPLE_RATE as f32;
        let audio_ctx = (((seconds + 2.0) * 50.0).ceil() as i32).min(1500);
        params.set_audio_ctx(audio_ctx);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_print_timestamps(false);
        let threads = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(8);
        params.set_n_threads(threads as i32);
        state.full(params, samples)?;
        let mut text = String::new();
        for segment in state.as_iter() {
            text.push_str(&segment.to_str_lossy()?);
        }
        Ok(clean(&text))
    }
}

/// Retire ce que whisper ajoute sur du silence (« [Musique] », « (rires) ») et les espaces.
pub fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Ramène un son entrelacé (`channels` canaux à `rate` Hz) en 16 kHz mono, le format de
/// whisper. Moyenne des canaux puis interpolation linéaire : suffisant pour la voix.
pub fn to_whisper_format(samples: &[f32], rate: u32, channels: u16) -> Vec<f32> {
    let channels = usize::from(channels.max(1));
    let mono: Vec<f32> = samples
        .chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32)
        .collect();
    if rate == SAMPLE_RATE || mono.is_empty() {
        return mono;
    }
    let ratio = f64::from(rate) / f64::from(SAMPLE_RATE);
    let len = (mono.len() as f64 / ratio).floor() as usize;
    (0..len)
        .map(|i| {
            let position = i as f64 * ratio;
            let index = position.floor() as usize;
            let fraction = (position - index as f64) as f32;
            let a = mono[index];
            let b = mono.get(index + 1).copied().unwrap_or(a);
            a + (b - a) * fraction
        })
        .collect()
}

/// Niveau d'un bloc pour le vumètre : valeur efficace (RMS) ramenée dans [0, 1] sur une
/// échelle en décibels (−60 dB → 0, 0 dB → 1).
pub fn level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
    if rms <= 0.0 {
        return 0.0;
    }
    let db = 20.0 * rms.log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_48k_becomes_16k_mono() {
        // 0,1 s de stéréo à 48 kHz : canal gauche 1, canal droit 0 → moyenne 0,5.
        let stereo: Vec<f32> = (0..4800).flat_map(|_| [1.0, 0.0]).collect();
        let out = to_whisper_format(&stereo, 48_000, 2);
        assert_eq!(out.len(), 1600);
        assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-6));
    }

    #[test]
    fn whisper_noise_tags_are_removed() {
        assert_eq!(clean(" [Musique] Coupe  l'intro (rires) "), "Coupe l'intro");
    }

    #[test]
    fn level_is_zero_for_silence_and_one_at_full_scale() {
        assert_eq!(level(&[0.0; 100]), 0.0);
        assert!((level(&[1.0, -1.0, 1.0, -1.0]) - 1.0).abs() < 1e-6);
        // −20 dB efficaces : au deux tiers du vumètre.
        let quiet = level(&[0.1, -0.1, 0.1, -0.1]);
        assert!((quiet - 2.0 / 3.0).abs() < 1e-3);
    }
}
