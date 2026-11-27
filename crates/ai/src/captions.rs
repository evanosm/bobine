//! Sous-titres calés sur les mots (perception, étape 1) : Bob demande, Rust construit. Chaque
//! sous-titre reprend les mots du transcript TELS QU'ILS SONT DITS, apparaît au premier mot et
//! disparaît au dernier (à l'image près), coupé aux fins de phrase, aux pauses et à une longueur
//! lisible. Calculé sur la séquence telle qu'elle sera (après coupes et passage en 9:16) : une
//! coupe qui retire un mot le retire du sous-titre.

use crate::llm::ToolDef;
use crate::transcript::Word;
use editor_core::Flicks;
use editor_core::command::{AddTextClip, AddTrack, Command};
use editor_core::graphics::{BackgroundShape, BackgroundStyle, TextStylePatch};
use editor_core::ids::{ClipId, TrackId};
use editor_core::model::{Clip, Sequence, TrackKind, Vec2};
use editor_core::time::FLICKS_PER_SECOND;
use serde_json::{Value, json};

/// Nom de l'outil.
pub const ADD_CAPTIONS: &str = "add_captions";
/// Pause entre deux mots qui ouvre un nouveau sous-titre (secondes).
const PAUSE_S: f64 = 0.6;
/// Durée d'affichage la plus longue d'un sous-titre (secondes).
const MAX_SHOWN_S: f64 = 3.5;
/// Un trou plus court entre deux sous-titres est comblé (pas de clignotement).
const BRIDGE_S: f64 = 0.4;

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: ADD_CAPTIONS.into(),
        description: "Captions on the spoken words of the active sequence, timed on each word \
            by Bobine (new track, readable style)."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string", "description": "Short, in the user's language."},
                "start_f": {"type": "integer", "description": "Sequence frames; default: start."},
                "end_f": {"type": "integer", "description": "Default: end of the sequence."},
                "uppercase": {"type": "boolean", "description": "Default false."}
            },
            "required": ["label"]
        }),
    }
}

/// Un mot placé sur la timeline (flicks de la séquence).
#[derive(Debug, Clone, PartialEq)]
struct Placed {
    text: String,
    start: Flicks,
    end: Flicks,
}

fn seconds(t: Flicks) -> f64 {
    t.0 as f64 / FLICKS_PER_SECOND as f64
}

fn flicks(s: f64) -> Flicks {
    Flicks((s * FLICKS_PER_SECOND as f64).round() as i64)
}

fn ends_sentence(word: &str) -> bool {
    word.trim_end().ends_with(['.', '!', '?', '…'])
}

/// Clips média visibles de la séquence, un par groupe lié (la vidéo et son son ne donnent
/// qu'une fois leurs mots).
fn media_clips(sequence: &Sequence) -> Vec<&Clip> {
    let mut clips: Vec<&Clip> = Vec::new();
    for clip in sequence.tracks.iter().flat_map(|t| t.clips.iter()) {
        let linked_known = clip.link.is_some() && clips.iter().any(|c| c.link == clip.link);
        if clip.media().is_some() && clip.enabled && !linked_known {
            clips.push(clip);
        }
    }
    clips.sort_by_key(|c| c.timeline_start);
    clips
}

/// Les mots entendus sur la timeline dans `[from, to)`, dans l'ordre. Un mot n'est gardé que
/// s'il est entièrement dans la matière d'un clip (un mot coupé n'est pas sous-titré).
fn placed_words(
    sequence: &Sequence,
    from: Flicks,
    to: Flicks,
    words: &dyn Fn(&str) -> Option<Vec<Word>>,
) -> Vec<Placed> {
    let mut out = Vec::new();
    for clip in media_clips(sequence) {
        if clip.props.reversed {
            continue;
        }
        let Some(list) = clip.media().and_then(|m| words(&m.0)) else {
            continue;
        };
        let (material_from, material_to) = clip.material_range();
        for w in list {
            let (start, end) = (flicks(w.start), flicks(w.end));
            if start < material_from || end > material_to {
                continue;
            }
            let at = clip.timeline_start + clip.local_at_source(start);
            let until = clip.timeline_start + clip.local_at_source(end);
            if at >= from && until <= to && !w.text.trim().is_empty() {
                out.push(Placed {
                    text: w.text.trim().to_string(),
                    start: at,
                    end: until,
                });
            }
        }
    }
    out.sort_by_key(|w| w.start);
    out
}

/// Regroupe les mots en sous-titres : `(texte, début, fin)` sur la timeline.
fn group(words: &[Placed], max_chars: usize) -> Vec<(String, Flicks, Flicks)> {
    let mut out: Vec<(String, Flicks, Flicks)> = Vec::new();
    let mut current: Vec<&Placed> = Vec::new();
    let flush = |current: &mut Vec<&Placed>, out: &mut Vec<(String, Flicks, Flicks)>| {
        if let (Some(first), Some(last)) = (current.first(), current.last()) {
            let text = current
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            out.push((text, first.start, last.end));
        }
        current.clear();
    };
    for w in words {
        if let (Some(first), Some(last)) = (current.first(), current.last()) {
            let length: usize = current.iter().map(|p| p.text.chars().count() + 1).sum();
            let too_long = length + w.text.chars().count() > max_chars;
            let pause = seconds(w.start - last.end) > PAUSE_S;
            let shown = seconds(w.end - first.start) > MAX_SHOWN_S;
            if ends_sentence(&last.text) || too_long || pause || shown {
                flush(&mut current, &mut out);
            }
        }
        current.push(w);
    }
    flush(&mut current, &mut out);
    out
}

/// Les commandes : une piste vidéo neuve et un texte par sous-titre, aux images exactes. `Err` :
/// message pour le modèle.
pub fn build(
    sequence: &Sequence,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<Word>>,
) -> Result<Vec<Value>, String> {
    let fps = sequence.fps;
    let frame = |key: &str| input.get(key).and_then(Value::as_i64);
    let from = frame("start_f").map_or(Flicks::ZERO, |f| Flicks::from_frame(f, fps));
    let to = frame("end_f").map_or(sequence.duration(), |f| Flicks::from_frame(f, fps));
    let vertical = sequence.height > sequence.width;
    let max_chars = if vertical { 24 } else { 42 };
    let placed = placed_words(sequence, from, to, words);
    if placed.is_empty() {
        return Err(
            "no transcribed words in this range: transcribe the media first, or check \
            the range"
                .into(),
        );
    }
    let captions = group(&placed, max_chars);
    let (w, h) = (sequence.width as f32, sequence.height as f32);
    let style = TextStylePatch {
        font_family: Some("Inter".into()),
        font_weight: Some(700),
        font_size: Some((h * if vertical { 0.035 } else { 0.045 }).round()),
        max_width: Some((w * 0.85).round()),
        uppercase: input.get("uppercase").and_then(Value::as_bool),
        background: Some(BackgroundStyle {
            enabled: true,
            color: "#000000B3".into(),
            shape: BackgroundShape::Pill,
            padding: (h * 0.01).round(),
            corner_radius: 0.0,
        }),
        ..TextStylePatch::default()
    };
    // Formats verticaux : au-dessus des boutons des réseaux (zone sûre) ; sinon en bas.
    let position = Vec2 {
        x: 0.0,
        y: (h * if vertical { 0.15 } else { 0.38 }).round(),
    };
    let track = TrackId(format!("{id_prefix}-captions"));
    let mut commands = vec![Command::AddTrack(AddTrack {
        id: track.clone(),
        kind: TrackKind::Video,
        index: None,
        name: Some("Sous-titres".into()),
    })];
    let frames: Vec<(String, i64, i64)> = captions
        .iter()
        .map(|(text, start, end)| {
            (
                text.clone(),
                start.to_frame_nearest(fps),
                end.to_frame_nearest(fps),
            )
        })
        .collect();
    for (n, (text, start, end)) in frames.iter().enumerate() {
        // Jusqu'au sous-titre suivant s'il arrive vite, jamais par-dessus.
        let next = frames.get(n + 1).map(|(_, s, _)| *s);
        let bridge = (BRIDGE_S * fps.num as f64 / fps.den as f64).round() as i64;
        let mut end = match next {
            Some(next) if next - end <= bridge => next,
            _ => *end,
        };
        if let Some(next) = next {
            end = end.min(next);
        }
        let end = end.max(start + 1);
        commands.push(Command::AddTextClip(AddTextClip {
            id: ClipId(format!("{id_prefix}-cap.{n}")),
            track: track.clone(),
            at: Flicks::from_frame(*start, fps),
            duration: Some(Flicks::from_frame(end, fps) - Flicks::from_frame(*start, fps)),
            text: text.clone(),
            style: Some(style.clone()),
            position: Some(position),
            mode: None,
        }));
    }
    commands
        .into_iter()
        .map(|c| serde_json::to_value(c).map_err(|e| e.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(text: &str, start: f64, end: f64) -> Placed {
        Placed {
            text: text.into(),
            start: flicks(start),
            end: flicks(end),
        }
    }

    #[test]
    fn captions_split_on_sentences_pauses_and_length() {
        let words = vec![
            placed("Bonjour", 0.0, 0.4),
            placed("à", 0.45, 0.5),
            placed("tous.", 0.55, 0.9),
            placed("On", 1.0, 1.1),
            placed("commence", 1.15, 1.6),
            // Pause de 1 s : nouveau sous-titre.
            placed("maintenant", 2.6, 3.1),
        ];
        let groups: Vec<String> = group(&words, 42).into_iter().map(|g| g.0).collect();
        assert_eq!(groups, vec!["Bonjour à tous.", "On commence", "maintenant"]);
        // Lignes courtes (format vertical) : coupé avant de dépasser.
        let short: Vec<String> = group(&words[3..5], 8).into_iter().map(|g| g.0).collect();
        assert_eq!(short, vec!["On", "commence"]);
    }
}
