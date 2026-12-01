//! `assemble` (perception, étape 1) : monter des passages d'un média bout à bout (teaser, best-of,
//! extrait) en PHRASES ENTIÈRES. Bob donne des plages approximatives (tirées du sommaire) ; Rust
//! recale chaque début sur le début de sa phrase et chaque fin sur la fin de la sienne, d'après
//! les mots du transcript, puis construit les commandes. Avant la vidéo (`start`, la vidéo reste
//! entière), dans une nouvelle séquence (`new_sequence`, l'original n'est pas touché) ou dans une
//! séquence PAR passage (`sequences`, 2026-12-01 : « 5 extraits TikTok » = 5 séquences).

use crate::llm::ToolDef;
use crate::look::parse_timecode;
use crate::transcript::Word;
use editor_core::command::{AddClip, Command, CreateSequence, EditMode};
use editor_core::ids::{ClipId, MediaId, SequenceId, TrackId};
use editor_core::model::{Sequence, TrackKind};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Rational};
use serde_json::{Value, json};

/// Nom de l'outil.
pub const ASSEMBLE: &str = "assemble";
/// Décalage le plus grand pour atteindre un bord de phrase (secondes) ; au-delà, bord de mot.
const MAX_SHIFT_S: f64 = 4.0;
/// Respiration gardée avant le premier mot et après le dernier (secondes), sans mordre sur le
/// mot voisin.
const LEAD_S: f64 = 0.1;
const TAIL_S: f64 = 0.15;

pub fn tool_definition() -> ToolDef {
    let range = json!({
        "type": "array",
        "items": {"type": ["integer", "string"]},
        "minItems": 2,
        "maxItems": 2,
        "description": "[start, end): MEDIA frames (`media_f`, as in the outline and transcript) or timecodes."
    });
    ToolDef {
        name: ASSEMBLE.into(),
        description: "Passages of ONE media end to end, snapped by Bobine to whole sentences \
            (approximate bounds are enough). `place`: `start` (before the video, kept whole), \
            `new_sequence`, or `sequences` (one new sequence per passage: separate clips). `commands` \
            are applied after (e.g. 9:16), in each new sequence."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string", "description": "Short, in the user's language."},
                "media": {"type": "string"},
                "passages": {"type": "array", "items": range},
                "place": {"type": "string", "enum": ["start", "new_sequence", "sequences"]},
                "captions": {"description": "true or {look, style} as in add_captions."},
                "commands": {"type": "array", "items": {"type": "object"},
                    "description": "Extra commands, same format as in propose_transaction."}
            },
            "required": ["label", "media", "passages", "place"]
        }),
    }
}

fn ends_sentence(word: &str) -> bool {
    word.trim_end().ends_with(['.', '!', '?', '…'])
}

/// `[start, end)` (secondes du média) recalé sur des phrases entières : le début remonte au
/// début de sa phrase (ou avance à la suivante), la fin va au bout de la sienne (ou recule à la
/// précédente), à `MAX_SHIFT_S` au plus ; sinon sur le bord du mot. Avec une respiration.
pub fn sentence_bounds(words: &[Word], start: f64, end: f64) -> (f64, f64) {
    if words.is_empty() {
        return (start, end);
    }
    let opens = |i: usize| i == 0 || ends_sentence(&words[i - 1].text);
    // Premier mot qui finit après `start`, dernier mot qui commence avant `end`.
    let first = words
        .partition_point(|w| w.end <= start)
        .min(words.len() - 1);
    let last = words
        .partition_point(|w| w.start < end)
        .saturating_sub(1)
        .max(first);
    let back = (0..=first).rev().find(|&i| opens(i));
    let ahead = (first..=last).find(|&i| opens(i));
    let from = match (back, ahead) {
        (Some(i), _) if words[first].start - words[i].start <= MAX_SHIFT_S => i,
        (_, Some(i)) if words[i].start - start <= MAX_SHIFT_S => i,
        _ => first,
    };
    let closes = |i: usize| ends_sentence(&words[i].text);
    let forth = (last..words.len()).find(|&i| closes(i));
    let before = (from..=last).rev().find(|&i| closes(i));
    let to = match (forth, before) {
        (Some(i), _) if words[i].end - words[last].end <= MAX_SHIFT_S => i,
        (_, Some(i)) if end - words[i].end <= MAX_SHIFT_S => i,
        _ => last,
    };
    let previous_end = from.checked_sub(1).map_or(0.0, |i| words[i].end);
    let next_start = words.get(to + 1).map_or(f64::MAX, |w| w.start);
    (
        (words[from].start - LEAD_S).max(previous_end).max(0.0),
        (words[to].end + TAIL_S).min(next_start),
    )
}

/// Une borne : images du média (entier) ou timecode.
fn media_seconds(value: &Value, fps: Rational) -> Result<f64, String> {
    let frame = match (value.as_i64(), value.as_str()) {
        (Some(n), _) => n,
        (None, Some(text)) => parse_timecode(text, fps)?,
        _ => {
            return Err(format!(
                "invalid bound `{value}`: a frame number or a timecode"
            ));
        }
    };
    Ok(Flicks::from_frame(frame, fps).0 as f64 / FLICKS_PER_SECOND as f64)
}

/// Le libellé, les commandes et le résumé pour le modèle. `Err` : message pour le modèle.
pub fn build(
    sequence: &Sequence,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<Word>>,
) -> Result<(String, Vec<Value>, String), String> {
    let fps = sequence.fps;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .ok_or("missing string `label`")?
        .to_string();
    let media = input
        .get("media")
        .and_then(Value::as_str)
        .ok_or("missing string `media`")?;
    let place = input
        .get("place")
        .and_then(Value::as_str)
        .unwrap_or("start");
    let list = input
        .get("passages")
        .and_then(Value::as_array)
        .filter(|p| !p.is_empty())
        .ok_or("missing non-empty array `passages`")?;
    let spoken = words(media).unwrap_or_default();
    let mut passages = Vec::new();
    let mut lines = Vec::new();
    for item in list {
        let pair = item
            .as_array()
            .filter(|p| p.len() == 2)
            .ok_or_else(|| format!("invalid passage `{item}`: expected [start, end]"))?;
        let (start, end) = (media_seconds(&pair[0], fps)?, media_seconds(&pair[1], fps)?);
        if end <= start {
            return Err(format!("empty passage `{item}`: end must be after start"));
        }
        let (from, to) = sentence_bounds(&spoken, start, end);
        let first = Flicks((from * FLICKS_PER_SECOND as f64).round() as i64);
        let frames = ((to - from) * fps.num as f64 / fps.den as f64)
            .round()
            .max(1.0) as i64;
        let quote = |a: f64, b: f64| {
            spoken
                .iter()
                .filter(|w| w.start >= a - 1e-6 && w.end <= b + 1e-6)
                .map(|w| w.text.trim())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let text = quote(from, to);
        let shown: String = if text.chars().count() > 90 {
            let words: Vec<&str> = text.split_whitespace().collect();
            format!(
                "{} … {}",
                words.iter().take(6).copied().collect::<Vec<_>>().join(" "),
                words[words.len().saturating_sub(6)..].join(" ")
            )
        } else {
            text
        };
        lines.push(format!(
            "- {:.1}-{:.1} s ({frames} frames): «{shown}»",
            from, to
        ));
        passages.push((first, frames));
    }
    let extra: Vec<Value> = input
        .get("commands")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let total: i64 = passages.iter().map(|(_, frames)| frames).sum();
    let summary = format!(
        "Passages snapped to whole sentences ({} frames in all, {:.1} s):\n{}",
        total,
        total as f64 * fps.den as f64 / fps.num as f64,
        lines.join("\n")
    );
    if place == "sequences" {
        // Une séquence par passage (chacune devient active à sa création : ses commandes et
        // celles de Bob la visent), au format de la séquence active.
        let mut values = Vec::new();
        for (n, (source_in, frames)) in passages.iter().enumerate() {
            let id = SequenceId(format!("{id_prefix}-seq{n}"));
            let group = [
                Command::CreateSequence(CreateSequence {
                    id: id.clone(),
                    name: format!("{label} {}", n + 1),
                    width: Some(sequence.width),
                    height: Some(sequence.height),
                    fps: Some(fps),
                }),
                Command::AddClip(AddClip {
                    id: ClipId(format!("{id_prefix}-as.{n}")),
                    media: MediaId(media.to_string()),
                    track: TrackId(id.derive("v1").0),
                    at: Flicks::ZERO,
                    source_in: Some(*source_in),
                    duration: Some(Flicks::from_frame(*frames, fps)),
                    mode: Some(EditMode::Insert),
                }),
            ];
            for command in group {
                values.push(serde_json::to_value(command).map_err(|e| e.to_string())?);
            }
            values.extend(extra.iter().cloned());
        }
        let summary = format!(
            "{} new sequence(s), one per passage. {summary}",
            passages.len()
        );
        return Ok((label, values, summary));
    }
    let mut commands: Vec<Command> = Vec::new();
    let track = match place {
        "start" => sequence
            .tracks
            .iter()
            .find(|t| {
                t.kind == TrackKind::Video
                    && t.clips
                        .iter()
                        .any(|c| c.media().is_some_and(|m| m.0 == media))
            })
            .or_else(|| sequence.tracks.iter().find(|t| t.kind == TrackKind::Video))
            .map(|t| t.id.clone())
            .ok_or("no video track in the active sequence")?,
        "new_sequence" => {
            let id = SequenceId(format!("{id_prefix}-seq"));
            commands.push(Command::CreateSequence(CreateSequence {
                id: id.clone(),
                name: label.clone(),
                width: Some(sequence.width),
                height: Some(sequence.height),
                fps: Some(fps),
            }));
            TrackId(id.derive("v1").0)
        }
        other => {
            return Err(format!(
                "unknown place `{other}`: `start`, `new_sequence` or `sequences`"
            ));
        }
    };
    let mut at = 0i64;
    for (n, (source_in, frames)) in passages.iter().enumerate() {
        commands.push(Command::AddClip(AddClip {
            id: ClipId(format!("{id_prefix}-as.{n}")),
            media: MediaId(media.to_string()),
            track: track.clone(),
            at: Flicks::from_frame(at, fps),
            source_in: Some(*source_in),
            duration: Some(Flicks::from_frame(*frames, fps)),
            mode: Some(EditMode::Insert),
        }));
        at += frames;
    }
    let mut values = commands
        .into_iter()
        .map(|c| serde_json::to_value(c).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    values.extend(extra);
    Ok((label, values, summary))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, start: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end: start + 0.4,
            probability: 1.0,
        }
    }

    fn sample() -> Vec<Word> {
        vec![
            w("Bonjour.", 0.0),
            w("Les", 1.0),
            w("puces", 1.5),
            w("coûtent", 2.0),
            w("cher.", 2.5),
            w("Et", 4.0),
            w("ensuite", 4.5),
            w("on", 5.0),
            w("parle.", 5.5),
        ]
    }

    #[test]
    fn a_passage_grows_to_the_whole_sentences_it_touches() {
        // Bob vise « puces coûtent » : on garde « Les puces coûtent cher. ».
        let (from, to) = sentence_bounds(&sample(), 1.6, 2.2);
        assert!((from - 0.9).abs() < 1e-9, "{from}");
        assert!((to - 3.05).abs() < 1e-9, "{to}");
    }

    #[test]
    fn a_passage_ends_at_its_last_sentence_when_the_next_one_is_far() {
        let mut words = sample();
        // Une phrase sans fin avant 10 s : la fin recule à « cher. ».
        words.truncate(8);
        for (i, word) in words.iter_mut().enumerate().skip(5) {
            word.start = 4.0 + 3.0 * (i - 5) as f64;
            word.end = word.start + 0.4;
        }
        let (_, to) = sentence_bounds(&words, 1.0, 4.5);
        assert!((to - 3.05).abs() < 1e-9, "{to}");
    }
}
