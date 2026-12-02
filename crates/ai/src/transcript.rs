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

/// Le mot finit une phrase : point, `!` ou `?`, guillemet fermant accepté après. Des points de
/// suspension (« comme d'une… ») laissent la phrase EN SUSPENS : ce n'est pas une fin. Règle
/// commune à l'assemblage, l'autocritique, les faux départs et le banc.
pub fn ends_sentence(word: &str) -> bool {
    let w = word.trim_end().trim_end_matches(['»', '"', '\u{a0}', ' ']);
    w.ends_with(['.', '!', '?']) && !w.ends_with("..")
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

/// Le texte d'un segment refait depuis ses mots, séparés par une espace (les mots recalés n'en
/// portent pas toujours : « Etc'estexactement… » après une correction, 0.8.8).
pub fn spoken_text(words: &[Word]) -> String {
    let joined = words
        .iter()
        .map(|w| w.text.trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    format!(" {joined}")
}

impl Transcript {
    /// Répare les segments collés par la 0.8.8 : un texte qui compte moins de mots séparés que le
    /// segment n'a de mots (« Etc'estexactement… Wesur? » : l'espace remise devant un nom corrigé
    /// faisait passer le test « aucune espace », 2026-12-02). Rendu vrai si quelque chose a changé.
    pub fn heal(&mut self) -> bool {
        let mut changed = false;
        for segment in &mut self.segments {
            let glued = segment.words.len() > 1
                && segment.text.split_whitespace().count() < segment.words.len()
                && segment.text.trim() != spoken_text(&segment.words).trim();
            if glued {
                segment.text = spoken_text(&segment.words);
                changed = true;
            }
        }
        changed
    }

    /// Les mots DITS : les bruits que whisper transcrit (« *Bruit de la porte* », « [Musique] »,
    /// « (rires) ») n'en sont pas, ni pour couper ni pour sous-titrer (essai du 2026-12-02 : un
    /// sous-titre « *Bruit » laissé à l'écran).
    pub fn words(&self) -> Vec<Word> {
        without_sound_tags(self.segments.iter().flat_map(|s| s.words.clone()))
    }
}

/// Un silence plus long que ça entre deux mots sépare deux phrases, même sans ponctuation
/// (prises successives : whisper n'en met pas toujours).
const SENTENCE_PAUSE_S: f64 = 1.0;

/// Les mots regroupés en PHRASES : après un mot qui finit une phrase (`ends_sentence`) ou avant
/// une pause. Jamais les segments de whisper, qui chevauchent deux prises (« …wesur.fr, bah. Si
/// tu veux comparer tes assurances, rendez-vous » : Bob croyait la phrase commencée ailleurs).
pub fn sentences(words: &[Word]) -> Vec<&[Word]> {
    let mut out = Vec::new();
    let mut first = 0;
    for i in 0..words.len() {
        let pause = words
            .get(i + 1)
            .is_some_and(|next| next.start - words[i].end > SENTENCE_PAUSE_S);
        if i + 1 == words.len() || ends_sentence(&words[i].text) || pause {
            out.push(&words[first..=i]);
            first = i + 1;
        }
    }
    out
}

/// Retire les mots compris entre `*…*`, `[…]` ou `(…)`, même étalés sur plusieurs mots.
pub fn without_sound_tags(words: impl IntoIterator<Item = Word>) -> Vec<Word> {
    let mut out = Vec::new();
    // Le caractère qui ferme le bruit en cours (`None` : on est dans la parole).
    let mut closing: Option<char> = None;
    for word in words {
        let text = word.text.trim();
        if closing.is_none() {
            closing = match text.chars().next() {
                Some('*') => Some('*'),
                Some('[') => Some(']'),
                Some('(') => Some(')'),
                _ => None,
            };
            if closing.is_none() {
                out.push(word);
                continue;
            }
        }
        // Le mot qui porte le caractère fermant clôt le bruit (« *Bruit* » tient en un mot).
        let rest = text.trim_end_matches(|c: char| c.is_ascii_punctuation() && !"*])".contains(c));
        let body = rest.get(1..).unwrap_or("");
        let opens_here = text.starts_with(['*', '[', '(']);
        let closes = match closing {
            Some(c) if opens_here => body.ends_with(c),
            Some(c) => rest.ends_with(c),
            None => true,
        };
        if closes {
            closing = None;
        }
    }
    out
}

/// Durée analysée pour reconnaître la langue : la fenêtre d'entrée de Whisper.
const DETECTION_WINDOW_SECONDS: usize = 30;

/// Code Whisper de la langue de `samples` (16 kHz mono), sur 30 s à partir du début de la
/// parole : un long silence au début donnerait une langue au hasard. `None` si Whisper n'en
/// reconnaît aucune.
fn detect_language_code(
    state: &mut whisper_rs::WhisperState,
    samples: &[f32],
) -> Result<Option<String>, TranscribeError> {
    let start = speech_start(samples);
    let end = (start + DETECTION_WINDOW_SECONDS * SAMPLE_RATE as usize).min(samples.len());
    state.pcm_to_mel(&samples[start..end], background_threads())?;
    let (id, _) = state.lang_detect(0, background_threads())?;
    Ok(whisper_rs::get_lang_str(id).map(str::to_owned))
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

/// Amorce qui pousse whisper à garder les hésitations (« euh », mots repris) : sans elle, il les
/// efface et rien ne peut plus les couper (aucune sur 45 min de `podcast-1`, 2026-11-27).
fn verbatim_prompt(language: Option<&str>) -> Option<&'static str> {
    match language {
        Some(l) if l.starts_with("fr") => {
            Some("Euh, alors... euh, bon, hum, voilà. Je, je pense que... euh, tu vois.")
        }
        Some(l) if l.starts_with("en") => {
            Some("Um, so... uh, well, hmm. I, I think that... uh, you know.")
        }
        _ => None,
    }
}

/// Longueur visée d'une tranche (secondes). L'amorce ne vaut que pour la première fenêtre de
/// 30 s : ensuite whisper se conditionne sur son propre texte, redevenu propre (mesuré : 4
/// « euh » sur un extrait de 70 s, 0 sur 45 min d'un seul tenant). whisper-rs 0.16 n'expose pas
/// `carry_initial_prompt` : on recommence l'amorce à chaque tranche.
const CHUNK_S: usize = 60;

/// Bornes des tranches (échantillons), coupées dans le passage le plus calme (0,3 s) entre 45 et
/// 75 s après le début de la tranche. Un son de moins de 75 s reste d'un seul tenant.
fn chunk_bounds(samples: &[f32]) -> Vec<(usize, usize)> {
    let rate = SAMPLE_RATE as usize;
    let (window, step) = (rate * 3 / 10, rate / 10);
    let mut bounds = Vec::new();
    let mut from = 0;
    while samples.len() - from > (CHUNK_S + 15) * rate {
        let search = (from + (CHUNK_S - 15) * rate)..(from + (CHUNK_S + 15) * rate - window);
        let energy = |at: usize| samples[at..at + window].iter().map(|s| s * s).sum::<f32>();
        let quietest = search
            .step_by(step)
            .min_by(|a, b| energy(*a).total_cmp(&energy(*b)))
            .map_or(from + CHUNK_S * rate, |at| at + window / 2);
        bounds.push((from, quietest));
        from = quietest;
    }
    bounds.push((from, samples.len()));
    bounds
}

/// Transcrit `samples` (16 kHz mono). `progress` reçoit l'avancement dans [0, 1] ;
/// `cancelled` interrompt le calcul. `language` : `None` = Whisper la détecte lui-même sur les
/// 30 premières secondes de parole, puis la transcription suit comme pour une langue connue
/// (tranches d'une minute avec l'amorce mot pour mot, si la langue en a une).
pub fn transcribe(
    model: &Path,
    samples: &[f32],
    language: Option<&str>,
    progress: impl FnMut(f32) + 'static,
    cancelled: impl Fn() -> bool + 'static,
) -> Result<Transcript, TranscribeError> {
    transcribe_reporting(model, samples, language, |_| {}, progress, cancelled)
}

/// Comme `transcribe`, et `on_language` reçoit le code de la langue dès qu'elle est connue
/// (choisie, ou détectée par Whisper) : l'interface l'affiche pendant le calcul.
pub fn transcribe_reporting(
    model: &Path,
    samples: &[f32],
    language: Option<&str>,
    on_language: impl FnOnce(&str),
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
    let detected = match language {
        Some(code) => Some(code.to_owned()),
        None => detect_language_code(&mut state, samples)?,
    };
    let language = detected.as_deref();
    if let Some(code) = language {
        on_language(code);
    }
    let prompt = verbatim_prompt(language);
    let chunks = if prompt.is_some() {
        chunk_bounds(samples)
    } else {
        vec![(0, samples.len())]
    };
    // Partagés par les rappels de chaque tranche (`Rc` : tout reste sur ce thread).
    let progress = std::rc::Rc::new(std::cell::RefCell::new(progress));
    let cancelled = std::rc::Rc::new(cancelled);
    let total = chunks.len() as f32;
    let mut segments = Vec::new();
    for (n, (from, to)) in chunks.iter().enumerate() {
        if cancelled() {
            return Err(TranscribeError::Cancelled);
        }
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(language.or(Some("auto")));
        params.set_token_timestamps(true);
        if let Some(prompt) = prompt {
            params.set_initial_prompt(prompt);
        }
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_print_timestamps(false);
        params.set_n_threads(background_threads() as i32);
        let shared = std::rc::Rc::clone(&progress);
        params.set_progress_callback_safe(move |percent: i32| {
            (shared.borrow_mut())((n as f32 + percent as f32 / 100.0) / total)
        });
        // Bug de whisper-rs 0.16 : `set_abort_callback_safe` relit le pointeur comme `F` alors
        // qu'il a stocké une `Box<dyn FnMut>`. Une closure qui capture lit alors n'importe quoi et
        // interrompt l'encodage (« failed to encode », code -6). Passer une `Box<dyn FnMut>` rend
        // `F` identique au type stocké.
        let stop = std::rc::Rc::clone(&cancelled);
        let stop: Box<dyn FnMut() -> bool> = Box::new(move || stop());
        params.set_abort_callback_safe(stop);
        state.full(params, &samples[*from..*to]).map_err(|e| {
            // L'interruption remonte comme une erreur de whisper.cpp.
            tracing::info!(error = %e, "transcription interrompue ou en échec");
            TranscribeError::Whisper(e)
        })?;
        segments.extend(read_segments(&state, *from as f64 / SAMPLE_RATE as f64)?);
    }
    Ok(Transcript {
        language: detected.unwrap_or_else(|| "?".into()),
        model: model
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        segments,
    })
}

/// Phrases et mots de la dernière passe de `state`, décalés de `offset` secondes (début de la
/// tranche dans le média).
fn read_segments(
    state: &whisper_rs::WhisperState,
    offset: f64,
) -> Result<Vec<Segment>, TranscribeError> {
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
            let t0 = offset + if data.t_dtw >= 0 { data.t_dtw } else { data.t0 } as f64 / 100.0;
            let t1 = offset + data.t1 as f64 / 100.0;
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
            start: offset + segment.start_timestamp() as f64 / 100.0,
            end: offset + segment.end_timestamp() as f64 / 100.0,
            words,
        });
    }
    Ok(segments)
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

    fn said(text: &str) -> Vec<Word> {
        text.split(' ')
            .enumerate()
            .map(|(i, w)| Word {
                text: format!(" {w}"),
                start: i as f64,
                end: i as f64 + 0.5,
                probability: 1.0,
            })
            .collect()
    }

    fn kept(words: Vec<Word>) -> String {
        words
            .iter()
            .map(|w| w.text.trim())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn transcribed_noises_are_not_words_said() {
        let words = said(
            "*Bruit de la porte* Ton contrat d'assurance, [Musique] tu l'as lu ? (rires) Non.",
        );
        assert_eq!(
            kept(without_sound_tags(words)),
            "Ton contrat d'assurance, tu l'as lu ? Non."
        );
        let words = said("Bonjour *Bruit*. Ça va ?");
        assert_eq!(kept(without_sound_tags(words)), "Bonjour Ça va ?");
    }

    #[test]
    fn a_segment_glued_by_a_name_fix_gets_its_spaces_back() {
        // Mots recalés sans espace devant (cas réel), texte collé par la 0.8.8.
        let words: Vec<Word> = ["Et", "c'est", "Wesur."]
            .iter()
            .enumerate()
            .map(|(i, w)| Word {
                text: (*w).into(),
                start: i as f64,
                end: i as f64 + 0.5,
                probability: 1.0,
            })
            .collect();
        let mut t = Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![Segment {
                text: "Etc'estWesur.".into(),
                start: 0.0,
                end: 2.5,
                words,
            }],
        };
        assert!(t.heal());
        assert_eq!(t.segments[0].text.trim(), "Et c'est Wesur.");
        assert!(!t.heal(), "un transcript sain ne change pas");
        // Collé SAUF devant le nom corrigé (cas réel : « Etc'estexactement… Wesur? »).
        t.segments[0].text = "Etc'est Wesur.".into();
        assert!(t.heal());
        assert_eq!(t.segments[0].text.trim(), "Et c'est Wesur.");
    }

    #[test]
    fn sentences_follow_the_words_not_the_segments_of_whisper() {
        let mut words = said("wesur.fr, bah. Si tu veux comparer tes assurances, rendez-vous");
        // Une pause de 2 s, puis la suite de la phrase sans majuscule.
        words.extend(said("sur wesur.fr. Merci").into_iter().map(|mut w| {
            w.start += 20.0;
            w.end += 20.0;
            w
        }));
        let texts: Vec<String> = sentences(&words)
            .into_iter()
            .map(|s| kept(s.to_vec()))
            .collect();
        assert_eq!(
            texts,
            [
                "wesur.fr, bah.",
                "Si tu veux comparer tes assurances, rendez-vous",
                "sur wesur.fr.",
                "Merci"
            ]
        );
    }

    #[test]
    fn words_left_hanging_do_not_end_a_sentence() {
        assert!(ends_sentence("époque."));
        assert!(ends_sentence("vrai ?"));
        assert!(ends_sentence("fin.»"));
        assert!(!ends_sentence("d'une..."));
        assert!(!ends_sentence("la…"));
        assert!(!ends_sentence("comme"));
    }

    #[test]
    fn long_audio_is_split_about_every_minute_in_its_quietest_moment() {
        let rate = SAMPLE_RATE as usize;
        // 150 s de « parole » (signal constant), un silence à 62 s, un autre à 118 s.
        let mut samples = vec![0.2f32; 150 * rate];
        for s in [62, 118] {
            samples[s * rate..s * rate + rate / 2].fill(0.0);
        }
        let bounds = chunk_bounds(&samples);
        assert_eq!(bounds.len(), 3, "{bounds:?}");
        let cut = bounds[0].1 as f64 / rate as f64;
        assert!((62.0..62.5).contains(&cut), "{cut}");
        assert_eq!(bounds[1].0, bounds[0].1);
        assert_eq!(bounds[2].1, samples.len());
        // Moins de 75 s : un seul morceau.
        assert_eq!(chunk_bounds(&samples[..70 * rate]), vec![(0, 70 * rate)]);
    }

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
