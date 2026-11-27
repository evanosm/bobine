//! `cut_list` (perception PE-1, §6.4) : Bob donne, par clip, les plages à garder ou à retirer en
//! images de la séquence (ou en timecodes) ; la transaction de coupes est construite ICI, en
//! Rust, de façon déterministe. Quelques dizaines de tokens en sortie au lieu de centaines de
//! commandes écrites à la main (la sortie coûte 5 fois l'entrée).
//!
//! Comme la suppression des silences : coupes en ripple, de la fin vers le début (une coupe ne
//! décale jamais celles qui restent à faire), clips liés (vidéo + son) coupés ensemble. Deux
//! clips non liés coupés aux mêmes images (gameplay et facecam) le sont par UNE commande.

use crate::llm::ToolDef;
use crate::look::{parse_timecode, timecode};
use crate::silences::linked_tracks;
use editor_core::command::{Command, RippleDeleteRange};
use editor_core::ids::TrackId;
use editor_core::model::{Clip, Sequence};
use editor_core::{Flicks, Rational};
use serde_json::{Value, json};

/// Nom de l'outil.
pub const CUT_LIST: &str = "cut_list";

pub fn tool_definition() -> ToolDef {
    let range = json!({
        "type": "array",
        "items": {"type": ["integer", "string"]},
        "minItems": 2,
        "maxItems": 2,
        "description": "[start, end): sequence frame numbers (0 = first frame), or timecodes `HH:MM:SS:FF`."
    });
    ToolDef {
        name: CUT_LIST.into(),
        description: "Propose an edit made of cuts, the cheap way: for each clip, the ranges to \
            `keep` OR to `remove`, in sequence frames. Bobine builds the exact transaction \
            (ripple cuts, linked clips cut together, end to start) and shows it to the user like \
            `propose_transaction`. List every clip that must be cut the same way (gameplay AND \
            facecam). `commands` (optional) are applied after the cuts, on the shortened \
            timeline."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string", "description": "Short, in the user's language."},
                "clips": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "clip": {"type": "string"},
                            "keep": {"type": "array", "items": range},
                            "remove": {"type": "array", "items": range}
                        },
                        "required": ["clip"]
                    }
                },
                "commands": {"type": "array", "items": {"type": "object"},
                    "description": "Extra commands, same format as in propose_transaction."}
            },
            "required": ["label", "clips"]
        }),
    }
}

/// Une borne : un numéro d'image (entier) ou un timecode.
fn frame(value: &Value, fps: Rational) -> Result<i64, String> {
    if let Some(n) = value.as_i64() {
        return Ok(n);
    }
    match value.as_str() {
        Some(text) => parse_timecode(text, fps),
        None => Err(format!(
            "invalid bound `{value}`: a frame number or `HH:MM:SS:FF`"
        )),
    }
}

/// Les plages `[start, end)` d'une liste, en images, triées et fusionnées.
fn ranges(list: &Value, fps: Rational) -> Result<Vec<(i64, i64)>, String> {
    let mut out = Vec::new();
    for item in list.as_array().into_iter().flatten() {
        let pair = item
            .as_array()
            .filter(|p| p.len() == 2)
            .ok_or_else(|| format!("invalid range `{item}`: expected [start, end]"))?;
        let (start, end) = (frame(&pair[0], fps)?, frame(&pair[1], fps)?);
        if end <= start {
            return Err(format!(
                "empty range [{start}, {end}): end must be after start"
            ));
        }
        out.push((start, end));
    }
    out.sort();
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for (start, end) in out {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    Ok(merged)
}

/// Les images couvertes par un clip : `[premier, dernier + 1)`.
fn clip_frames(clip: &Clip, fps: Rational) -> (i64, i64) {
    (
        clip.timeline_start.to_frame_nearest(fps),
        clip.end().to_frame_nearest(fps),
    )
}

/// Les plages à retirer d'un clip, bornées au clip.
fn removed_ranges(clip: &Clip, entry: &Value, fps: Rational) -> Result<Vec<(i64, i64)>, String> {
    let (first, last) = clip_frames(clip, fps);
    let outside = |(start, end): (i64, i64)| {
        format!(
            "range [{start}, {end}) is outside clip `{}`, which covers frames [{first}, {last}) \
            ({} to {})",
            clip.id,
            timecode(first, fps),
            timecode(last, fps)
        )
    };
    let keep = entry.get("keep");
    let remove = entry.get("remove");
    let mut cuts = Vec::new();
    match (keep, remove) {
        (Some(keep), None) => {
            let mut at = first;
            for range in ranges(keep, fps)? {
                if range.1 <= first || range.0 >= last {
                    return Err(outside(range));
                }
                if range.0 > at {
                    cuts.push((at, range.0));
                }
                at = at.max(range.1);
            }
            if at < last {
                cuts.push((at, last));
            }
        }
        (None, Some(remove)) => {
            for range in ranges(remove, fps)? {
                let (start, end) = (range.0.max(first), range.1.min(last));
                if end <= start {
                    return Err(outside(range));
                }
                cuts.push((start, end));
            }
        }
        _ => {
            return Err(format!(
                "clip `{}`: give either `keep` or `remove`, not both nor none",
                clip.id
            ));
        }
    }
    Ok(cuts)
}

/// Le libellé et les commandes de la transaction (coupes, puis `commands` tels quels, encore
/// à décoder). `Err` : message pour le modèle.
pub fn build(
    sequence: &Sequence,
    input: &Value,
    id_prefix: &str,
) -> Result<(String, Vec<Value>), String> {
    let fps = sequence.fps;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .ok_or("missing string `label`")?
        .to_string();
    let entries = input
        .get("clips")
        .and_then(Value::as_array)
        .filter(|e| !e.is_empty())
        .ok_or("missing non-empty array `clips`")?;
    // Une coupe = une plage d'images et les pistes qu'elle touche.
    let mut cuts: Vec<((i64, i64), Vec<TrackId>)> = Vec::new();
    for entry in entries {
        let id = entry
            .get("clip")
            .and_then(Value::as_str)
            .ok_or("each item of `clips` needs a `clip` id")?;
        let clip = sequence
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .find(|c| c.id.0 == id)
            .ok_or_else(|| format!("unknown clip `{id}` in the active sequence"))?;
        let tracks = linked_tracks(sequence, clip);
        for range in removed_ranges(clip, entry, fps)? {
            // Même plage déjà coupée ailleurs (clip lié, ou autre clip aux mêmes images) : une
            // seule commande sur toutes les pistes.
            match cuts.iter_mut().find(|(r, _)| *r == range) {
                Some((_, known)) => {
                    for track in &tracks {
                        if !known.contains(track) {
                            known.push(track.clone());
                        }
                    }
                }
                None => cuts.push((range, tracks.clone())),
            }
        }
    }
    if cuts.is_empty() {
        return Err("nothing to cut: the ranges keep every frame of these clips".into());
    }
    // De la fin vers le début.
    cuts.sort_by_key(|(range, _)| std::cmp::Reverse(*range));
    let mut commands: Vec<Value> = Vec::new();
    for (n, ((start, end), tracks)) in cuts.iter().enumerate() {
        let command = Command::RippleDeleteRange(RippleDeleteRange {
            tracks: tracks.clone(),
            start: Flicks::from_frame(*start, fps),
            end: Flicks::from_frame(*end, fps),
            id_prefix: format!("{id_prefix}-cut.{n}"),
        });
        commands.push(serde_json::to_value(command).map_err(|e| e.to_string())?);
    }
    if let Some(extra) = input.get("commands").and_then(Value::as_array) {
        commands.extend(extra.iter().cloned());
    }
    Ok((label, commands))
}

/// Ce que Bob lit après une `cut_list` valide : combien d'images sont retirées.
pub fn summary(sequence: &Sequence, commands: &[Value]) -> String {
    let fps = sequence.fps;
    let removed: i64 = commands
        .iter()
        .filter(|c| c["type"] == "RippleDeleteRange")
        .map(|c| {
            let at = |key: &str| Flicks(c[key].as_i64().unwrap_or_default()).to_frame_nearest(fps);
            at("end") - at("start")
        })
        .sum();
    format!(
        "Valid. Shown to the user as a preview: {} cut(s), {removed} frames removed.",
        commands
            .iter()
            .filter(|c| c["type"] == "RippleDeleteRange")
            .count()
    )
}
