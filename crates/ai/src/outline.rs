//! Sommaire d'un média (plan sobriété, perception-v1 §8.1) : parties avec leurs bornes, moments
//! forts, noms propres corrigés, répliques drôles candidates. Fait UNE fois par média par le
//! modèle de Bob (Sonnet : ses bornes guident toutes les réponses) sur le TEXTE du transcript et
//! les moments forts du son, gardé sur la machine par l'hôte. Bob le lit
//! (≈ 1 500 tokens) au lieu du transcript entier (≈ 51 000 pour 45 min), puis ne lit que les
//! plages utiles.

use crate::llm::{self, LlmConfig, Transport, Turn, Usage};
use crate::signals::{self, Signals};
use crate::transcript::Transcript;
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Rational};
use serde::{Deserialize, Serialize};

/// Version du format : un sommaire d'une autre version est refait (2 : bornes des parties
/// et de la pub précisées, moments forts du son en indice).
pub const VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outline {
    #[serde(default)]
    pub version: u32,
    /// Sujet et intention en deux phrases.
    pub summary: String,
    pub parts: Vec<Span>,
    /// Moments forts, drôles, citations, textes à l'écran annoncés.
    pub moments: Vec<Moment>,
    /// « entendu → correct » : noms propres mal transcrits (pour chercher et répondre juste).
    #[serde(default)]
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Span {
    /// Secondes depuis le début du média.
    pub start: f64,
    /// Calculée au recalage (début de la partie suivante) : le modèle ne la donne plus.
    #[serde(default)]
    pub end: f64,
    pub title: String,
    /// Premiers mots de la phrase qui ouvre la partie, recopiés du transcript (recalage).
    #[serde(default)]
    pub first: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Moment {
    pub start: f64,
    pub end: f64,
    /// `funny`, `strong`, `quote`, `ad`, `hesitation`…
    pub kind: String,
    pub text: String,
}

fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as i64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Transcript en lignes `m:ss texte` : la forme la plus courte pour le modèle qui résume.
fn lines(transcript: &Transcript) -> String {
    transcript
        .segments
        .iter()
        .map(|s| format!("{} {}", clock(s.start), s.text.trim()))
        .collect::<Vec<_>>()
        .join("\n")
}

const INSTRUCTIONS: &str = "You prepare a compact outline of a media transcript for a video \
editing assistant, who will read it INSTEAD of the transcript. Each line is `m:ss text` (start \
time). Reply with ONE JSON object, no prose, in the transcript language:
{\"summary\": \"2 sentences: topic, people (name and role of each), intent\",
 \"parts\": [{\"start\": seconds, \"first\": \"first 6 to 10 words of its opening sentence, copied exactly\", \"title\": \"…\"}],
 \"moments\": [{\"start\": seconds, \"end\": seconds, \"kind\": \"funny|strong|quote|ad|hesitation|onscreen\", \"text\": \"short quote or description\"}],
 \"names\": [\"heard → correct\"]}
Rules: parts cover the whole media in order, 6 to 15 of them. A part starts at the FIRST sentence \
of its idea, usually the question or remark that opens it, not where its keyword first appears. \
A sponsor or ad read is its own part and starts at the sentence that LEADS to it (the \
transition about the product's use, before the sponsor is named), and ends on the sentence that \
hands back (\"…on reprend\"). The opening teaser and the closing (thanks, recommendation of another \
video) are parts too. Moments: 10 to 25, the ones an editor would use (jokes and banter, strong \
statements, key figures, ad, notable hesitations); bounds on whole sentences; quote the words \
exactly as written in the transcript, with « » or ' inside strings, NEVER a double quote. If loud moments are given, they are measured on the sound \
(laughter, exclamations): look there first for funny moments. Names: proper nouns or product \
names the speech-to-text got wrong, with your best correction. Times in seconds from the \
transcript.";

/// Demande le sommaire au modèle (un seul appel, sans outil). `signals` : moments forts mesurés
/// sur le son, donnés comme indices (rires, exclamations).
pub fn generate(
    config: &LlmConfig,
    transport: &dyn Transport,
    transcript: &Transcript,
    signals: Option<&Signals>,
) -> Result<(Outline, Usage), String> {
    let mut text = lines(transcript);
    if let Some(s) = signals {
        let loud: Vec<String> = signals::loud_moments(&s.loudness, 12)
            .iter()
            .map(|(second, _)| clock(*second as f64))
            .collect();
        if !loud.is_empty() {
            text += &format!(
                "\n\nLoud moments measured on the sound: {}",
                loud.join(", ")
            );
        }
    }
    let turns = vec![Turn::User(text)];
    let request =
        llm::build_request(config, INSTRUCTIONS, &[], &turns).map_err(|e| e.to_string())?;
    let body = transport.send(&request).map_err(|e| e.to_string())?;
    let reply = llm::parse_response(config.provider, &body).map_err(|e| e.to_string())?;
    let mut outline = parse(&reply.text)?;
    outline.version = VERSION;
    anchor(&mut outline, transcript);
    Ok((outline, reply.usage))
}

/// Mots d'hésitation ignorés au recalage : un transcript mot pour mot en glisse partout
/// (« euh » au milieu d'une citation la faisait retrouver ailleurs, 2026-11-27).
const FILLERS: [&str; 9] = ["euh", "heu", "hum", "hmm", "bah", "ben", "uh", "um", "erm"];

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 2 && !FILLERS.contains(w))
        .map(str::to_string)
        .collect()
}

/// Recale le sommaire sur le transcript : le modèle recopie bien le texte mais se trompe souvent
/// de temps (jusqu'à 5 min mesurés sur `podcast-1`, Haiku comme Sonnet ; des parties au-delà de
/// la fin du média). Chaque partie commence au premier mot de sa phrase d'ouverture (`first`),
/// retrouvée mot à mot ; elle finit où commence la suivante. Chaque moment est recalé sur les
/// phrases qui contiennent sa citation (fenêtres d'une à trois phrases). Recalé si au moins 60 %
/// des mots sont retrouvés, sinon le temps du modèle est gardé.
pub fn anchor(outline: &mut Outline, transcript: &Transcript) {
    anchor_parts(outline, transcript);
    let segments: Vec<(f64, f64, Vec<String>)> = transcript
        .segments
        .iter()
        .map(|s| (s.start, s.end, words_of(&s.text)))
        .collect();
    for moment in &mut outline.moments {
        let wanted = words_of(&moment.text);
        if wanted.is_empty() {
            continue;
        }
        let mut best: Option<(f64, f64, f64)> = None;
        for size in 1..=3 {
            for window in segments.windows(size) {
                let found = wanted
                    .iter()
                    .filter(|w| window.iter().any(|(_, _, ws)| ws.contains(w)))
                    .count();
                let score = found as f64 / wanted.len() as f64;
                // À score égal, la fenêtre la plus courte (comparée en premier) gagne.
                if best.is_none_or(|(s, _, _)| score > s + 1e-9) {
                    best = Some((score, window[0].0, window[size - 1].1));
                }
            }
        }
        if let Some((score, start, end)) = best
            && score >= 0.6
        {
            moment.start = start;
            moment.end = end;
        }
    }
}

/// Début de chaque partie = premier mot de sa phrase d'ouverture (`first`) dans le transcript ;
/// à score égal, l'occurrence la plus proche du temps donné par le modèle. Puis les parties sont
/// remises dans l'ordre et bout à bout, la dernière jusqu'à la fin du transcript.
fn anchor_parts(outline: &mut Outline, transcript: &Transcript) {
    let tokens: Vec<(f64, String)> = transcript
        .words()
        .iter()
        .flat_map(|w| words_of(&w.text).into_iter().map(move |t| (w.start, t)))
        .collect();
    for part in &mut outline.parts {
        let wanted = words_of(&part.first);
        if wanted.len() < 3 || tokens.len() < wanted.len() {
            continue;
        }
        let span = wanted.len() + 2;
        let mut best: Option<(f64, f64)> = None; // (score, début)
        for i in 0..=tokens.len().saturating_sub(span.min(tokens.len())) {
            let window = &tokens[i..(i + span).min(tokens.len())];
            let found = wanted
                .iter()
                .filter(|w| window.iter().any(|(_, t)| t == *w))
                .count();
            let score = found as f64 / wanted.len() as f64;
            // La fenêtre s'ouvre sur un des mots cherchés (pas forcément le premier : whisper peut
            // l'avoir mal entendu, « Elvidia » pour « Nvidia ») : la partie commence là.
            if !wanted.contains(&window[0].1) {
                continue;
            }
            let closer = |at: f64| (at - part.start).abs();
            let better = best.is_none_or(|(s, at)| {
                score > s + 1e-9 || ((score - s).abs() <= 1e-9 && closer(window[0].0) < closer(at))
            });
            if better {
                best = Some((score, window[0].0));
            }
        }
        if let Some((score, start)) = best
            && score >= 0.6
        {
            part.start = start;
        }
    }
    let end = transcript.segments.last().map_or(0.0, |s| s.end);
    outline.parts.retain(|p| p.start < end);
    outline.parts.sort_by(|a, b| a.start.total_cmp(&b.start));
    let starts: Vec<f64> = outline.parts.iter().skip(1).map(|p| p.start).collect();
    for (part, next) in outline
        .parts
        .iter_mut()
        .zip(starts.into_iter().chain([end]))
    {
        part.end = next;
    }
}

/// Lit le JSON du modèle (tolère un texte autour de l'objet).
pub fn parse(text: &str) -> Result<Outline, String> {
    let (start, end) = (text.find('{'), text.rfind('}'));
    let (Some(start), Some(end)) = (start, end) else {
        return Err("the outline is not JSON".into());
    };
    let json = &text[start..=end];
    serde_json::from_str(json).map_err(|e| {
        // Quelques caractères autour de l'erreur, pour voir ce que le modèle a écrit.
        let at = json
            .char_indices()
            .nth(e.column().saturating_sub(40))
            .map_or(0, |(i, _)| i);
        let around: String = json[at..].chars().take(80).collect();
        format!("invalid outline: {e} near «{around}»")
    })
}

/// Ce que Bob lit : une ligne par partie et par moment, en temps du MÉDIA, en `m:ss` et en
/// images (`media_f`, comme `search_transcripts`), pour lire ensuite une plage précise.
pub fn render(media: &str, outline: &Outline, fps: Rational) -> String {
    let f = |s: f64| Flicks((s * FLICKS_PER_SECOND as f64).round() as i64).to_frame_floor(fps);
    let span = |a: f64, b: f64| format!("{}-{} [{}-{}f]", clock(a), clock(b), f(a), f(b));
    let mut out = format!(
        "Outline of media `{media}` (media time; made from the transcript text, approximate to \
        a few seconds: read the range with `get_transcript` before cutting).\n{}\nParts:\n",
        outline.summary.trim()
    );
    for p in &outline.parts {
        out += &format!("- {} {}\n", span(p.start, p.end), p.title.trim());
    }
    if !outline.moments.is_empty() {
        out += "Moments:\n";
        for m in &outline.moments {
            out += &format!("- {} {}: {}\n", span(m.start, m.end), m.kind, m.text.trim());
        }
    }
    if !outline.names.is_empty() {
        out += &format!(
            "Names (as heard → correct; search the heard spelling): {}\n",
            outline.names.join("; ")
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::Segment;

    fn sample() -> Outline {
        parse(
            "Voici : {\"summary\": \"Interview sur Nvidia.\", \
            \"parts\": [{\"start\": 0, \"end\": 52, \"title\": \"Accroche\"}], \
            \"moments\": [{\"start\": 654, \"end\": 664, \"kind\": \"funny\", \"text\": \"token bio\"}], \
            \"names\": [\"Vissora → VSORA\"]} merci",
        )
        .unwrap()
    }

    #[test]
    fn the_model_json_is_read_even_with_text_around_it() {
        let o = sample();
        assert_eq!(o.parts[0].title, "Accroche");
        assert_eq!(o.moments[0].kind, "funny");
        assert!(parse("pas de JSON").is_err());
    }

    #[test]
    fn bob_reads_media_times_in_clock_and_frames() {
        let text = render("pod", &sample(), Rational::new_unchecked(30, 1));
        assert!(text.contains("- 0:00-0:52 [0-1560f] Accroche"), "{text}");
        assert!(
            text.contains("10:54-11:04 [19620-19920f] funny: token bio"),
            "{text}"
        );
        assert!(text.contains("Vissora → VSORA"));
    }

    #[test]
    fn a_moment_is_moved_to_the_sentence_that_contains_its_quote() {
        let segment = |text: &str, start: f64| Segment {
            text: text.into(),
            start,
            end: start + 5.0,
            words: vec![],
        };
        let t = Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![
                segment("On parle du prix des puces.", 600.0),
                segment("Est-ce que c'est un token bio ou pas bio ?", 654.0),
                segment("Il va me coûter combien à l'hectolitre ?", 659.0),
            ],
        };
        let mut o = sample();
        o.moments[0].start = 634.0;
        o.moments[0].text = "c'est un token bio ? Il va me coûter combien".into();
        anchor(&mut o, &t);
        assert_eq!((o.moments[0].start, o.moments[0].end), (654.0, 664.0));
        // Une citation absente du transcript garde ses temps.
        o.moments[0].text = "rien de tout ça".into();
        o.moments[0].start = 1.0;
        anchor(&mut o, &t);
        assert_eq!(o.moments[0].start, 1.0);
    }

    #[test]
    fn a_part_starts_at_the_first_words_of_its_opening_sentence_and_ends_at_the_next() {
        let word = |text: &str, start: f64| crate::transcript::Word {
            text: text.into(),
            start,
            end: start + 0.3,
            probability: 1.0,
        };
        let segment = |words: Vec<crate::transcript::Word>| Segment {
            text: words
                .iter()
                .map(|w| w.text.clone())
                .collect::<Vec<_>>()
                .join(" "),
            start: words[0].start,
            end: words.last().unwrap().end,
            words,
        };
        let t = Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![
                segment(vec![
                    word("Bonjour", 0.0),
                    word("tout", 0.4),
                    word("monde", 0.8),
                ]),
                segment(vec![
                    word("Quand", 50.0),
                    word("on", 50.3),
                    word("pense", 50.6),
                    word("aux", 51.0),
                    word("agents", 51.4),
                ]),
                segment(vec![word("Merci", 100.0), word("beaucoup", 100.5)]),
            ],
        };
        let mut o = sample();
        o.parts = vec![
            Span {
                start: 0.0,
                end: 0.0,
                title: "Accroche".into(),
                first: String::new(),
            },
            // Le modèle se trompe de 38 s et déborde la fin du média.
            Span {
                start: 88.0,
                end: 300.0,
                title: "Pub".into(),
                first: "Quand on pense aux agents".into(),
            },
            Span {
                start: 400.0,
                end: 420.0,
                title: "Hors média".into(),
                first: String::new(),
            },
        ];
        anchor(&mut o, &t);
        let bounds: Vec<(f64, f64)> = o.parts.iter().map(|p| (p.start, p.end)).collect();
        assert_eq!(bounds, vec![(0.0, 50.0), (50.0, 100.8)]);
    }

    #[test]
    fn the_transcript_is_sent_as_short_lines() {
        let t = Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![Segment {
                text: " Bonjour à tous.".into(),
                start: 65.2,
                end: 67.0,
                words: vec![],
            }],
        };
        assert_eq!(lines(&t), "1:05 Bonjour à tous.");
    }
}
