//! EXÉCUTER : le plan éditorial devient une proposition par les MÊMES constructeurs que Bob
//! (`assemble` calé sur les mots et la voix, format court recadré sur les visages, micro-fondus
//! aux raccords, sous-titres, titre d'accroche). Aucune commande écrite par le modèle : Rust
//! traduit, puis `validate_proposal` vérifie comme pour Bob.

use crate::decide::{Brief, Plan};
use editor_ai::agent::{self, AgentHost, ValidProposal};
use editor_core::command::{AddClip, Command, CreateSequence, EditMode};
use editor_core::ids::{ClipId, MediaId, SequenceId, TrackId};
use editor_core::model::Project;
use editor_core::{Flicks, Rational, apply_transaction};
use serde_json::{Value, json};

/// Images de micro-fondu son à chaque raccord (comme les coupes de Bob).
const JOIN_FRAMES: i64 = 1;

fn frame(seconds: f64, fps: Rational) -> i64 {
    (seconds * fps.num as f64 / fps.den as f64).round() as i64
}

/// Taille de la séquence voulue par le brief, `None` : garder celle de la source.
fn target_size(aspect: &str, width: u32, height: u32) -> Option<(u32, u32)> {
    match aspect {
        "9:16" if width >= height => Some((1080, 1920)),
        "16:9" if height >= width => Some((1920, 1080)),
        "1:1" if width != height => Some((1080, 1080)),
        _ => None,
    }
}

/// Montage sans parole (gameplay, musique, sport) : les passages bout à bout dans une
/// nouvelle séquence, au format de la séquence active.
fn silent_cut(
    project: &Project,
    plan: &Plan,
    prefix: &str,
    extra: &[Value],
) -> Result<Value, String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let fps = sequence.fps;
    let id = SequenceId(format!("{prefix}-seq"));
    let mut commands = vec![Command::CreateSequence(CreateSequence {
        id: id.clone(),
        name: plan.label.clone(),
        width: Some(sequence.width),
        height: Some(sequence.height),
        fps: Some(fps),
    })];
    let mut at = 0i64;
    for (n, s) in plan.segments.iter().enumerate() {
        let frames = frame(s.to_s, fps) - frame(s.from_s, fps);
        if frames <= 0 {
            continue;
        }
        commands.push(Command::AddClip(AddClip {
            id: ClipId(format!("{prefix}-cut.{n}")),
            media: MediaId(s.media.clone()),
            track: TrackId(id.derive("v1").0),
            at: Flicks::from_frame(at, fps),
            source_in: Some(Flicks::from_frame(frame(s.from_s, fps), fps)),
            duration: Some(Flicks::from_frame(frames, fps)),
            mode: Some(EditMode::Insert),
        }));
        at += frames;
    }
    let mut values = commands
        .into_iter()
        .map(|c| serde_json::to_value(c).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    values.extend(extra.iter().cloned());
    Ok(json!({"label": plan.label, "commands": values}))
}

/// La proposition du plan, et le compte rendu des constructeurs.
pub fn build(
    host: &dyn AgentHost,
    brief: &Brief,
    plan: &Plan,
    prefix: &str,
) -> Result<(ValidProposal, String), String> {
    let project = host.project();
    let sequence = project.active().ok_or("no active sequence")?;
    let fps = sequence.fps;
    let mut extra: Vec<Value> = Vec::new();
    if let Some((w, h)) = target_size(&brief.aspect, sequence.width, sequence.height) {
        extra.push(
            json!({"type": "SetSequenceSettings", "width": w, "height": h, "conform": "fill"}),
        );
    }
    let speech = plan.segments.iter().any(|s| {
        host.transcript(&s.media)
            .is_some_and(|t| !t.words().is_empty())
    });
    let words = |m: &str| host.transcript(m).map(|t| t.words());
    let voice = |m: &str| host.loudness(m);
    let input = if speech {
        let passages: Vec<Value> = plan
            .segments
            .iter()
            .map(|s| json!({"media": s.media, "from": frame(s.from_s, fps), "to": frame(s.to_s, fps)}))
            .collect();
        let mut input = json!({
            "label": plan.label,
            "media": plan.segments[0].media,
            "passages": passages,
            "place": "new_sequence",
            "commands": extra,
        });
        if brief.captions {
            input["captions"] = json!(true);
        }
        // Une durée visée sans maximum tolère 10 % de plus (« environ 40 s »).
        if let Some(max) = brief
            .duration_max_s
            .or(brief.duration_target_s.map(|t| t * 1.1))
        {
            input["max_s"] = json!(max);
        }
        input
    } else {
        silent_cut(&project, plan, prefix, &extra)?
    };
    let builder = |i: &Value| {
        if speech {
            agent::propose_assembly_voiced(&project, i, prefix, &words, &voice)
        } else {
            agent::validate_proposal(&project, i).map(|v| (v, "Passages placed end to end.".into()))
        }
    };
    let (mut valid, mut text) = agent::with_soft_joins(
        &project,
        agent::propose_short(host, &input, None, false, &builder),
        JOIN_FRAMES,
    )?;
    // Titre d'accroche, posé sur le montage déjà construit ; un refus ne perd pas le montage.
    if let Some(hook) = plan.hook_text.as_ref().filter(|_| brief.hook_title) {
        let after = apply_transaction(&project, &valid.transaction)
            .map_err(|e| e.to_string())?
            .project;
        let ask = json!({"label": plan.label, "preset": "title.hook", "layout": {"text": hook}});
        match agent::propose_preset(&after, &ask, &format!("{prefix}-hook"), Flicks::ZERO) {
            Ok((title, _)) => {
                let mut commands = valid.transaction.commands.clone();
                commands.extend(title.transaction.commands);
                let all: Vec<Value> = commands
                    .iter()
                    .map(|c| serde_json::to_value(c).map_err(|e| e.to_string()))
                    .collect::<Result<_, _>>()?;
                valid = agent::validate_proposal(
                    &project,
                    &json!({"label": plan.label, "commands": all}),
                )?;
                text += " Hook title added.";
            }
            Err(e) => text += &format!(" Hook title refused: {e}."),
        }
    }
    Ok((valid, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vertical_brief_turns_a_horizontal_source_into_1080_by_1920_and_keeps_a_vertical_one() {
        assert_eq!(target_size("9:16", 1920, 1080), Some((1080, 1920)));
        assert_eq!(target_size("9:16", 1080, 1920), None);
        assert_eq!(target_size("keep", 1920, 1080), None);
    }

    #[test]
    fn seconds_become_the_nearest_frame_of_the_sequence() {
        let fps = Rational {
            num: 30000,
            den: 1001,
        };
        assert_eq!(frame(10.0, fps), 300);
        assert_eq!(frame(0.0, fps), 0);
    }
}
