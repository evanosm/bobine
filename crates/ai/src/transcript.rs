//! Transcription locale (knowledge/06, brique 1) : whisper.cpp via `whisper-rs`, horodatage
//! au mot. L'audio est fourni par l'appelant (16 kHz mono, f32) : cette crate ne lit aucun
//! fichier média.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;
use whisper_rs::{
    DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext,
    WhisperContextParameters,
};

/// Fréquence attendue par Whisper.
pub const SAMPLE_RATE: u32 = 16_000;

/// Fils de calcul d'une analyse de fond (transcription, VAD) : deux cœurs restent libres pour
/// l'interface et la lecture (US-10.7, on continue de monter pendant ce temps), 8 au plus.
pub fn background_threads() -> usize {
    threads_leaving_two(std::thread::available_parallelism().map_or(4, |n| n.get()))
}

fn threads_leaving_two(cores: usize) -> usize {
    cores.saturating_sub(2).clamp(1, 8)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Word {
    /// Le mot tel que transcrit (ponctuation comprise).
    pub text: String,
    /// Début et fin, en secondes depuis le début du média. Approximatifs (Whisper) : affinés
    /// par la VAD avant de servir à couper (knowledge/06).
    pub start: f64,
    pub end: f64,
    pub probability: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Segment {
    pub text: String,
    pub start: f64,
    pub end: f64,
    pub words: Vec<Word>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Transcript {
    /// Code de langue détecté (`fr`, `en`…).
    pub language: String,
    pub model: String,
    pub segments: Vec<Segment>,
}

impl Transcript {
    pub fn words(&self) -> Vec<Word> {
        self.segments.iter().flat_map(|s| s.words.clone()).collect()
    }
}

/// Une langue probable d'un enregistrement (détection avant transcription).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct LanguageGuess {
    /// Code Whisper (`fr`, `en`…), celui qu'attend `transcribe`.
    pub code: String,
    /// Probabilité entre 0 et 1.
    pub probability: f32,
}

/// Durée analysée pour reconnaître la langue : la fenêtre d'entrée de Whisper.
const DETECTION_WINDOW_SECONDS: usize = 30;

/// Langues les plus probables de `samples` (16 kHz mono), de la plus probable à la moins
/// (5 au plus). Analyse 30 s à partir du début de la parole : un long silence au début
/// donnerait une langue au hasard.
pub fn detect_language(
    model: &Path,
    samples: &[f32],
) -> Result<Vec<LanguageGuess>, TranscribeError> {
    let start = speech_start(samples);
    let end = (start + DETECTION_WINDOW_SECONDS * SAMPLE_RATE as usize).min(samples.len());
    let context = WhisperContext::new_with_params(model, WhisperContextParameters::default())?;
    let mut state = context.create_state()?;
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(8);
    state.pcm_to_mel(&samples[start..end], threads)?;
    let (_, probabilities) = state.lang_detect(0, threads)?;
    let mut guesses: Vec<LanguageGuess> = probabilities
        .iter()
        .enumerate()
        .filter_map(|(id, p)| {
            let code = whisper_rs::get_lang_str(id as i32)?;
            Some(LanguageGuess {
                code: code.to_owned(),
                probability: *p,
            })
        })
        .collect();
    // `total_cmp` : tri des flottants sans panique sur NaN.
    guesses.sort_by(|a, b| b.probability.total_cmp(&a.probability));
    guesses.truncate(5);
    Ok(guesses)
}

/// Premier échantillon d'une fenêtre de 0,5 s assez forte pour être de la parole (sinon 0).
fn speech_start(samples: &[f32]) -> usize {
    let window = SAMPLE_RATE as usize / 2;
    samples
        .chunks(window)
        .position(|chunk| {
            let energy = chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len().max(1) as f32;
            energy.sqrt() > 0.02
        })
        .map_or(0, |i| i * window)
}

#[derive(Debug, thiserror::Error)]
pub enum TranscribeError {
    #[error("whisper: {0}")]
    Whisper(#[from] whisper_rs::WhisperError),
    #[error("transcription cancelled")]
    Cancelled,
}

/// Transcrit `samples` (16 kHz mono). `progress` reçoit l'avancement dans [0, 1] ;
/// `cancelled` interrompt le calcul. `language` : `None` = détection automatique.
pub fn transcribe(
    model: &Path,
    samples: &[f32],
    language: Option<&str>,
    progress: impl FnMut(f32) + 'static,
    cancelled: impl Fn() -> bool + 'static,
) -> Result<Transcript, TranscribeError> {
    let mut context_params = WhisperContextParameters::default();
    if let Some(model_preset) = dtw_preset(model) {
        // Alignement DTW sur les têtes d'attention du modèle : début de chaque mot à ~20 ms près.
        context_params.dtw_parameters(DtwParameters {
            mode: DtwMode::ModelPreset { model_preset },
            ..DtwParameters::default()
        });
    }
    let context = WhisperContext::new_with_params(model, context_params)?;
    let mut state = context.create_state()?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(language.or(Some("auto")));
    params.set_token_timestamps(true);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    params.set_n_threads(background_threads() as i32);
    let mut progress = progress;
    params.set_progress_callback_safe(move |percent: i32| progress(percent as f32 / 100.0));
    // Bug de whisper-rs 0.16 : `set_abort_callback_safe` relit le pointeur comme `F` alors qu'il
    // a stocké une `Box<dyn FnMut>`. Une closure qui capture (notre `Arc<AtomicBool>`) lit alors
    // n'importe quoi et interrompt l'encodage (« failed to encode », code -6). Passer une
    // `Box<dyn FnMut>` rend `F` identique au type stocké.
    let cancelled: Box<dyn FnMut() -> bool> = Box::new(cancelled);
    params.set_abort_callback_safe(cancelled);

    state.full(params, samples).map_err(|e| {
        // L'interruption remonte comme une erreur de whisper.cpp.
        tracing::info!(error = %e, "transcription interrompue ou en échec");
        TranscribeError::Whisper(e)
    })?;

    let language = whisper_rs::get_lang_str(state.full_lang_id_from_state())
        .unwrap_or("?")
        .to_owned();
    let mut segments = Vec::new();
    for segment in state.as_iter() {
        let text = segment.to_str_lossy()?.into_owned();
        let mut words: Vec<Word> = Vec::new();
        for t in 0..segment.n_tokens() {
            let Some(token) = segment.get_token(t) else {
                continue;
            };
            let piece = token.to_str_lossy()?.into_owned();
            // Jetons spéciaux (`[_BEG_]`, `<|fr|>`…) : pas du texte.
            if piece.starts_with("[_") || piece.starts_with("<|") || piece.trim().is_empty() {
                continue;
            }
            let data = token.token_data();
            // Les temps de whisper.cpp sont en centièmes de seconde. Avec l'alignement DTW, le
            // début du jeton est `t_dtw` (bien plus juste que `t0`) ; -1 = non calculé.
            let t0 = if data.t_dtw >= 0 { data.t_dtw } else { data.t0 } as f64 / 100.0;
            let t1 = data.t1 as f64 / 100.0;
            let starts_word = piece.starts_with(' ') || words.is_empty();
            match words.last_mut() {
                Some(last) if !starts_word => {
                    last.text.push_str(&piece);
                    last.end = last.end.max(t1);
                    last.probability = last.probability.min(token.token_probability());
                }
                _ => words.push(Word {
                    text: piece.trim_start().to_owned(),
                    start: t0,
                    end: t1.max(t0),
                    probability: token.token_probability(),
                }),
            }
        }
        tighten_word_ends(&mut words);
        segments.push(Segment {
            text: text.trim().to_owned(),
            start: segment.start_timestamp() as f64 / 100.0,
            end: segment.end_timestamp() as f64 / 100.0,
            words,
        });
    }
    Ok(Transcript {
        language,
        model: model
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        segments,
    })
}

/// Réglage DTW du modèle d'après son fichier (`ggml-small.bin` → `Small`). `None` : modèle
/// inconnu, on garde les temps de base de Whisper.
fn dtw_preset(model: &Path) -> Option<DtwModelPreset> {
    let name = model.file_stem()?.to_string_lossy().to_lowercase();
    let name = name.trim_start_matches("ggml-");
    Some(match name {
        n if n.starts_with("large-v3-turbo") => DtwModelPreset::LargeV3Turbo,
        n if n.starts_with("large-v3") => DtwModelPreset::LargeV3,
        n if n.starts_with("medium") => DtwModelPreset::Medium,
        n if n.starts_with("small") => DtwModelPreset::Small,
        n if n.starts_with("base") => DtwModelPreset::Base,
        n if n.starts_with("tiny") => DtwModelPreset::Tiny,
        _ => return None,
    })
}

/// Un mot finit au plus tard quand le suivant commence (Whisper fait souvent déborder la fin
/// d'un mot sur le suivant), et dure au moins 50 ms.
fn tighten_word_ends(words: &mut [Word]) {
    for i in 0..words.len() {
        let next_start = words.get(i + 1).map(|w| w.start);
        let word = &mut words[i];
        if let Some(next) = next_start
            && word.end > next
        {
            word.end = next;
        }
        word.end = word.end.max(word.start + 0.05);
    }
}

/// Recale les mots sur la parole détectée par la VAD (`speech`, triée) : Whisper étire souvent un
/// mot sur le silence qui le précède ou le suit : le mot commençait alors avant que la
/// personne parle. Un mot qui touche de la parole est rogné à elle ; un mot posé dans un silence
/// est déplacé au début de la parole suivante (sa durée gardée, sans en sortir).
pub fn align_to_speech(transcript: &mut Transcript, speech: &[crate::silences::Span]) {
    if speech.is_empty() {
        return;
    }
    for segment in &mut transcript.segments {
        for word in &mut segment.words {
            let touching: Vec<&crate::silences::Span> = speech
                .iter()
                .filter(|s| s.end > word.start && s.start < word.end)
                .collect();
            if let (Some(first), Some(last)) = (touching.first(), touching.last()) {
                word.start = word.start.max(first.start);
                word.end = word.end.min(last.end).max(word.start + 0.05);
            } else if let Some(next) = speech.iter().find(|s| s.start >= word.end) {
                let length = (word.end - word.start).max(0.05);
                word.start = next.start;
                word.end = (next.start + length).min(next.end.max(next.start + 0.05));
            }
        }
        if let (Some(first), Some(last)) = (segment.words.first(), segment.words.last()) {
            segment.start = first.start;
            segment.end = last.end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::silences::Span;

    fn word(text: &str, start: f64, end: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end,
            probability: 1.0,
        }
    }

    #[test]
    fn a_background_analysis_leaves_two_cores_for_editing() {
        assert_eq!(threads_leaving_two(8), 6);
        assert_eq!(threads_leaving_two(4), 2);
        assert_eq!(threads_leaving_two(2), 1);
        assert_eq!(threads_leaving_two(1), 1);
        assert_eq!(threads_leaving_two(32), 8);
    }

    #[test]
    fn words_are_pulled_out_of_silences_onto_the_speech() {
        let mut t = Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![Segment {
                text: "bonjour à tous".into(),
                start: 0.0,
                end: 3.0,
                words: vec![
                    // Commence 0,4 s avant la parole (silence de 0 à 1 s).
                    word("bonjour", 0.6, 1.4),
                    // Déborde sur le silence de 2 à 2,5 s.
                    word("à", 1.5, 2.3),
                    // Entièrement dans ce silence : va au début de la parole suivante.
                    word("tous", 2.1, 2.4),
                ],
            }],
        };
        let speech = [Span::new(1.0, 2.0), Span::new(2.5, 3.5)];
        align_to_speech(&mut t, &speech);
        let w = &t.segments[0].words;
        assert_eq!((w[0].start, w[0].end), (1.0, 1.4));
        assert_eq!((w[1].start, w[1].end), (1.5, 2.0));
        assert!((w[2].start - 2.5).abs() < 1e-9 && (w[2].end - 2.8).abs() < 1e-9);
        assert_eq!(t.segments[0].start, 1.0);
    }

    #[test]
    fn a_word_never_ends_after_the_next_one_starts() {
        let mut words = vec![word("a", 0.0, 0.9), word("b", 0.5, 1.0)];
        tighten_word_ends(&mut words);
        assert_eq!(words[0].end, 0.5);
    }
}
