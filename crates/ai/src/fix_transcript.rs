//! `fix_transcripts` (2026-12-02, décision de l'utilisateur) : une passe d'un petit modèle
//! (`bobine-light`, Haiku) sur les transcripts d'un tournage, AVANT de monter. Whisper écrit un
//! même nom de quatre façons (« Wichur », « Wissure », « WeeSure », « oui sûr ») et entend mal
//! des mots (« coup de pied augmenté » pour « courtier augmenté ») : Bob raisonnait sur des mots
//! faux et les sous-titres les gardaient. Le modèle rend des corrections « entendu → corrigé » ;
//! Rust les applique mot à mot sans toucher aux temps. Jamais de reformulation : une correction
//! fait 4 mots au plus et en ajoute 2 au plus.

use crate::llm::{self, LlmConfig, ToolDef, Transport, Turn, Usage};
use crate::transcript::{Transcript, Word, spoken_text};
use serde_json::{Value, json};

pub const FIX_TRANSCRIPTS: &str = "fix_transcripts";
/// Modèle de la passe : le tier léger du proxy.
pub const MODEL: &str = "bobine-light";
/// Texte envoyé par média au plus (caractères) : un rush d'une heure reste sous ~15 000 tokens.
const MAX_CHARS_PER_MEDIA: usize = 60_000;
/// Mots d'une correction au plus (entendu), et mots ajoutés au plus.
const MAX_HEARD_WORDS: usize = 4;
const MAX_ADDED_WORDS: usize = 2;

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: FIX_TRANSCRIPTS.into(),
        description: "Fix the speech-to-text of the transcribed media of the active sequence \
            (or `media`) before editing spoken media: names and brands spelled one way (the \
            user's spelling in `names`), clearly misheard words. Timings are kept."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "media": {"type": "array", "items": {"type": "string"}},
                "names": {"type": "array", "items": {"type": "string"},
                    "description": "Names as the user writes them (request, brand kit)."}
            }
        }),
    }
}

const INSTRUCTIONS: &str = "You correct speech-to-text errors in transcripts of one video \
shoot. Reply with JSON only: {\"fixes\": [{\"heard\": \"...\", \"fixed\": \"...\"}]}. Fix only: \
proper nouns, brand and product names (always the spelling the user gives; one spelling for \
every variant of the same name, including split ones like \"oui sûr\"), web addresses, and words \
clearly misheard given the context. \"heard\" is copied exactly from the transcript (1 to 4 \
words). Never rephrase, never fix the speaker's grammar, never remove hesitations or repeated \
words, never translate. When unsure, leave it out. No fixes: {\"fixes\": []}.";

/// Une correction : mots entendus (normalisés) → mots écrits.
#[derive(Debug, Clone, PartialEq)]
pub struct Fix {
    pub heard: Vec<String>,
    pub fixed: Vec<String>,
}

/// Minuscules, sans ponctuation autour, apostrophe typographique ramenée à la droite.
fn normalize(word: &str) -> String {
    word.trim()
        .replace('’', "'")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// Les corrections lisibles de la réponse du modèle ; une correction hors des garde-fous est
/// écartée (reformulation, mot inchangé).
pub fn parse_fixes(text: &str) -> Vec<Fix> {
    let json = text
        .find('{')
        .and_then(|a| text.rfind('}').map(|b| &text[a..=b]))
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .unwrap_or(Value::Null);
    json["fixes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let heard: Vec<String> = f["heard"]
                .as_str()?
                .split_whitespace()
                .map(normalize)
                .filter(|w| !w.is_empty())
                .collect();
            let fixed: Vec<String> = f["fixed"]
                .as_str()?
                .split_whitespace()
                .map(str::to_string)
                .collect();
            let same = heard.iter().eq(fixed
                .iter()
                .map(|w| normalize(w))
                .collect::<Vec<_>>()
                .iter());
            (!heard.is_empty()
                && !fixed.is_empty()
                && heard.len() <= MAX_HEARD_WORDS
                && fixed.len() <= heard.len() + MAX_ADDED_WORDS
                && !same)
                .then_some(Fix { heard, fixed })
        })
        .collect()
}

/// La ponctuation qui suit un mot (« Wissure, » → « , »).
fn trailing_punctuation(word: &str) -> &str {
    let trimmed = word.trim_end();
    let body = trimmed.trim_end_matches(|c: char| !c.is_alphanumeric());
    &trimmed[body.len()..]
}

/// Remplace dans `words` chaque suite qui correspond à une correction. Les nouveaux mots se
/// partagent la durée des anciens ; la ponctuation du dernier est gardée. Rend le nombre de
/// remplacements.
fn apply_to_words(words: &mut Vec<Word>, fixes: &[Fix]) -> usize {
    let mut count = 0;
    for fix in fixes {
        let n = fix.heard.len();
        let mut i = 0;
        while i + n <= words.len() {
            let matches = (0..n).all(|k| normalize(&words[i + k].text) == fix.heard[k]);
            if !matches {
                i += 1;
                continue;
            }
            let (start, end) = (words[i].start, words[i + n - 1].end);
            let punctuation = trailing_punctuation(&words[i + n - 1].text).to_string();
            let m = fix.fixed.len();
            let step = (end - start) / m as f64;
            let replaced: Vec<Word> = fix
                .fixed
                .iter()
                .enumerate()
                .map(|(k, text)| {
                    let mut text = format!(" {text}");
                    if k + 1 == m && trailing_punctuation(&text).is_empty() {
                        text.push_str(&punctuation);
                    }
                    let (a, b) = if m == n {
                        (words[i + k].start, words[i + k].end)
                    } else {
                        (start + step * k as f64, start + step * (k + 1) as f64)
                    };
                    Word {
                        text,
                        start: a,
                        end: b,
                        probability: 1.0,
                    }
                })
                .collect();
            words.splice(i..i + n, replaced);
            count += 1;
            i += m;
        }
    }
    count
}

/// Le transcript corrigé, segment par segment (texte du segment refait), et le nombre de
/// remplacements.
pub fn apply(transcript: &Transcript, fixes: &[Fix]) -> (Transcript, usize) {
    let mut out = transcript.clone();
    let mut count = 0;
    for segment in &mut out.segments {
        let changed = apply_to_words(&mut segment.words, fixes);
        if changed > 0 {
            count += changed;
            segment.text = spoken_text(&segment.words);
        }
    }
    (out, count)
}

/// Le texte donné au modèle : les noms de l'utilisateur, ceux devinés par les sommaires, puis
/// chaque transcript.
pub fn prompt(
    names: &[String],
    guessed: &[String],
    transcripts: &[(String, &Transcript)],
) -> String {
    let mut out = String::new();
    if !names.is_empty() {
        out += &format!("Names as the user writes them: {}\n", names.join(", "));
    }
    if !guessed.is_empty() {
        out += &format!("Earlier guesses (may be wrong): {}\n", guessed.join("; "));
    }
    for (name, t) in transcripts {
        let words = t.words();
        // Avec des noms : seulement les phrases où un groupe de 1 à 3 mots sonne comme l'un
        // d'eux. Tout un rush (45 000 signes) noyait « oui sûr » : le modèle répondait « rien à
        // corriger » (essai 13 du 2026-12-03). La correction rendue s'applique ensuite partout.
        let focused = if names.is_empty() {
            None
        } else {
            let picked: Vec<String> = crate::transcript::sentences(&words)
                .into_iter()
                .filter(|s| names.iter().any(|n| sounds_in(s, n)))
                .map(|s| s.iter().map(|w| w.text.as_str()).collect::<String>())
                .collect();
            (!picked.is_empty()).then(|| picked.join("\n"))
        };
        let text = focused.unwrap_or_else(|| words.iter().map(|w| w.text.as_str()).collect());
        let text: String = text.chars().take(MAX_CHARS_PER_MEDIA).collect();
        out += &format!("\n[{name}]\n{}\n", text.trim());
    }
    out
}

/// Les consonnes d'un texte, sans accents ni lettres répétées (« oui sûr » → « sr »).
fn consonants(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().chars().filter(|c| c.is_alphabetic()) {
        let c = match c {
            'ç' => 'c',
            c if "aeiouyàâäéèêëîïôöùûüÿ".contains(c) => continue,
            c => c,
        };
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

/// Un groupe de 1 à 3 mots consécutifs de la phrase a les consonnes du nom, la première mise à
/// part (une voyelle entendue à sa place : « Wesur » → « oui sûr »).
fn sounds_in(sentence: &[Word], name: &str) -> bool {
    let target = consonants(name);
    let tail: String = target.chars().skip(1).collect();
    if tail.chars().count() < 2 {
        return false;
    }
    let alike = sentence.iter().any(|w| {
        let bare: String = w.text.chars().filter(|c| c.is_alphanumeric()).collect();
        bare.chars().count() >= 4 && crate::review::sounds_like(name, &bare)
    });
    alike
        || (0..sentence.len()).any(|i| {
            (1..=3).any(|n| {
                sentence.get(i..i + n).is_some_and(|group| {
                    let heard =
                        consonants(&group.iter().map(|w| w.text.as_str()).collect::<String>());
                    heard == target || heard == tail
                })
            })
        })
}

/// Demande les corrections au modèle (un appel, sans outil).
pub fn ask(
    config: &LlmConfig,
    transport: &dyn Transport,
    text: String,
) -> Result<(Vec<Fix>, Usage), String> {
    let config = LlmConfig {
        model: MODEL.to_string(),
        ..config.clone()
    };
    let request = llm::build_request(&config, INSTRUCTIONS, &[], &[Turn::User(text)])
        .map_err(|e| e.to_string())?;
    let body = transport.send(&request).map_err(|e| e.to_string())?;
    let reply = llm::parse_response(config.provider, &body).map_err(|e| e.to_string())?;
    Ok((parse_fixes(&reply.text), reply.usage))
}

/// Une ligne par correction appliquée, pour Bob (et la réponse à l'utilisateur).
pub fn describe(fixes: &[Fix]) -> String {
    fixes
        .iter()
        .map(|f| format!("«{}» → «{}»", f.heard.join(" "), f.fixed.join(" ")))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::Segment;

    fn transcript(text: &str) -> Transcript {
        let words: Vec<Word> = text
            .split(' ')
            .enumerate()
            .map(|(i, w)| Word {
                text: format!(" {w}"),
                start: i as f64,
                end: i as f64 + 0.8,
                probability: 0.9,
            })
            .collect();
        Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![Segment {
                text: text.into(),
                start: 0.0,
                end: words.len() as f64,
                words,
            }],
        }
    }

    fn said(t: &Transcript) -> String {
        t.words()
            .iter()
            .map(|w| w.text.trim())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn every_spelling_of_a_name_becomes_the_users_and_timings_stay() {
        let fixes = parse_fixes(
            r#"{"fixes": [{"heard": "Wissure", "fixed": "Wesur"}, {"heard": "oui, sûr", "fixed": "Wesur"},
            {"heard": "coup de pied augmenté", "fixed": "courtier augmenté"}]}"#,
        );
        let t =
            transcript("chez Wissure, on a créé oui, sûr. Un vrai coup de pied augmenté derrière.");
        let (fixed, count) = apply(&t, &fixes);
        assert_eq!(count, 3);
        assert_eq!(
            said(&fixed),
            "chez Wesur, on a créé Wesur. Un vrai courtier augmenté derrière."
        );
        let words = fixed.words();
        // « Wesur, » garde les temps de « Wissure, » ; « oui, sûr. » (5 à 6,8 s) devient un mot.
        assert_eq!((words[1].start, words[1].end), (1.0, 1.8));
        assert_eq!((words[5].start, words[5].end), (5.0, 6.8));
        assert_eq!(fixed.segments[0].text.trim(), said(&fixed));
    }

    #[test]
    fn a_rephrasing_or_an_unchanged_word_is_refused() {
        let fixes = parse_fixes(
            r#"{"fixes": [{"heard": "c'est pas", "fixed": "ce n'est vraiment pas du tout"},
            {"heard": "Wesur", "fixed": "wesur"}, {"heard": "un deux trois quatre cinq", "fixed": "x"}]}"#,
        );
        assert!(fixes.is_empty(), "{fixes:?}");
        assert!(parse_fixes("pas de JSON").is_empty());
    }

    #[test]
    fn the_prompt_carries_the_users_names_before_the_guesses() {
        let t = transcript("Alors Wichur c'est quoi ?");
        let text = prompt(
            &["Wesur".into()],
            &["Wichur → ?".into()],
            &[("C0007.MP4".into(), &t)],
        );
        assert!(
            text.starts_with("Names as the user writes them: Wesur\n"),
            "{text}"
        );
        assert!(
            text.contains("[C0007.MP4]\nAlors Wichur c'est quoi ?"),
            "{text}"
        );
    }

    #[test]
    fn with_names_only_the_sentences_that_sound_like_them_are_sent() {
        let t = transcript(
            "Bonjour à tous. Il fait beau aujourd'hui. Alors oui sûr, qu'est-ce que c'est ?",
        );
        let text = prompt(&["Wesur".into()], &[], &[("C0008.MP4".into(), &t)]);
        assert!(text.contains("oui sûr"), "{text}");
        assert!(!text.contains("Il fait beau"), "{text}");
    }
}
