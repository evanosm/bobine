//! `place_sound` (2026-11-30, manques TikTok P1-5) : Bob nomme un bruitage de la banque
//! embarquée (`editor-sounds`) et les images où le poser ; Rust importe le son, crée la piste
//! « Bruitages » au besoin et pose un clip par instant, décalé pour que le COUP du son tombe sur
//! l'image demandée. Bob n'écrit aucun chemin : `ImportMedia` reste interdit dans ses propres
//! commandes, seul ce module en émet un, pour un fichier que l'hôte a extrait de la banque.

use crate::llm::ToolDef;
use editor_core::command::{
    AddClip, AddTrack, Command, ImportMedia, ImportedAsset, SetClipProp, SetMediaInfo,
};
use editor_core::ids::{ClipId, MediaId, TrackId};
use editor_core::model::{MediaInfo, MediaKind, Project, PropPath, PropValue, Sequence, TrackKind};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Rational};
use serde_json::{Value, json};

/// Nom de l'outil.
pub const PLACE_SOUND: &str = "place_sound";
/// (chemin, empreinte) du fichier extrait de la banque.
pub type SoundFile = (String, String);
/// Nom de la piste où les bruitages sont posés.
const TRACK_NAME: &str = "Bruitages";
/// Bruitages posés au plus par appel.
const MAX_PLACED: usize = 60;

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: PLACE_SOUND.into(),
        description: format!(
            "Built-in sound effects ({}) placed on sequence frames, strike ON the frame \
            (align `start`: beginning). New audio track.",
            editor_sounds::ids()
        ),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string"},
                "sounds": {"type": "array", "items": {"type": "object", "properties": {
                    "sound": {"type": "string"},
                    "at_f": {"type": "array", "items": {"type": "integer"}},
                    "gain_db": {"type": "number"}
                }, "required": ["sound", "at_f"]}},
                "align": {"type": "string"}
            },
            "required": ["label", "sounds"]
        }),
    }
}

/// Un clip à poser : début sur la timeline, début dans le son, durée.
struct Placement {
    sound: &'static editor_sounds::Sound,
    start: Flicks,
    source_in: Flicks,
    duration: Flicks,
    gain_db: f64,
}

fn ms(value: u32) -> Flicks {
    Flicks(i64::from(value) * FLICKS_PER_SECOND / 1000)
}

/// Les commandes, et le texte rendu à Bob. `file` : (chemin, empreinte) du fichier extrait de
/// la banque pour un id (l'hôte l'écrit dans le dossier des données).
pub fn build(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    file: &dyn Fn(&editor_sounds::Sound) -> Result<SoundFile, String>,
) -> Result<(Vec<Command>, String), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let fps = sequence.fps;
    let on_hit = input.get("align").and_then(Value::as_str) != Some("start");
    let entries = input
        .get("sounds")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or("`sounds` must list at least one {sound, at_f}")?;

    let mut placements = Vec::new();
    for entry in entries {
        let name = entry.get("sound").and_then(Value::as_str).unwrap_or("");
        let sound = editor_sounds::find(name).ok_or_else(|| {
            format!(
                "unknown sound `{name}`: use one of {}",
                editor_sounds::ids()
            )
        })?;
        let frames = entry
            .get("at_f")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
            .ok_or("each sound needs `at_f` (frames)")?;
        let gain_db = entry
            .get("gain_db")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .clamp(-60.0, 12.0);
        for frame in frames {
            let frame = frame.as_i64().ok_or("`at_f` holds integers (frames)")?;
            let wanted = Flicks::from_frame(frame.max(0), fps);
            let lead = if on_hit {
                ms(sound.hit_ms)
            } else {
                Flicks::ZERO
            };
            // Un coup avant le début de la séquence : on rogne le début du son.
            let start = Flicks((wanted.0 - lead.0).max(0));
            let source_in = Flicks((lead.0 - wanted.0).max(0));
            placements.push(Placement {
                sound,
                start,
                source_in,
                duration: Flicks(ms(sound.duration_ms).0 - source_in.0),
                gain_db,
            });
        }
    }
    if placements.len() > MAX_PLACED {
        return Err(format!("at most {MAX_PLACED} sounds per call"));
    }
    // Sur une seule piste, un son qui en chevauche un autre est coupé là où le suivant commence.
    placements.sort_by_key(|p| p.start);
    for i in 1..placements.len() {
        let next = placements[i].start;
        let before = &mut placements[i - 1];
        if before.start.0 + before.duration.0 > next.0 {
            before.duration = Flicks(next.0 - before.start.0);
        }
    }
    let one_frame = Flicks::from_frame(1, fps);
    placements.retain(|p| p.duration.0 >= one_frame.0);

    let mut commands = Vec::new();
    let mut imported: Vec<&str> = Vec::new();
    for p in &placements {
        let media = media_id(p.sound);
        if !imported.contains(&p.sound.id) && !project.media.iter().any(|m| m.id == media) {
            let (path, fingerprint) = file(p.sound)?;
            commands.push(Command::ImportMedia(ImportMedia {
                assets: vec![ImportedAsset {
                    id: media.clone(),
                    path,
                    fingerprint,
                }],
            }));
            commands.push(Command::SetMediaInfo(SetMediaInfo {
                media,
                info: info_of(p.sound),
            }));
        }
        imported.push(p.sound.id);
    }

    let track = sfx_track(sequence).unwrap_or_else(|| {
        let id = TrackId::new(format!("{id_prefix}-sfx"));
        commands.push(Command::AddTrack(AddTrack {
            id: id.clone(),
            kind: TrackKind::Audio,
            index: None,
            name: Some(TRACK_NAME.into()),
        }));
        id
    });
    for (n, p) in placements.iter().enumerate() {
        let clip = ClipId::new(format!("{id_prefix}-sfx{n}"));
        commands.push(Command::AddClip(AddClip {
            id: clip.clone(),
            media: media_id(p.sound),
            track: track.clone(),
            at: p.start,
            source_in: (p.source_in.0 > 0).then_some(p.source_in),
            duration: Some(p.duration),
            mode: None,
        }));
        if p.gain_db != 0.0 {
            commands.push(Command::SetClipProp(SetClipProp {
                clip,
                prop: PropPath::VolumeDb,
                value: PropValue::Number(p.gain_db as f32),
            }));
        }
    }
    let text = format!(
        "Valid. Shown to the user as a preview: {} sound(s) on track {TRACK_NAME}.",
        placements.len()
    );
    Ok((commands, text))
}

/// Un id de média par son : le même son posé deux fois, ou dans deux demandes, partage son média.
fn media_id(sound: &editor_sounds::Sound) -> MediaId {
    MediaId::new(format!("sfx-{}", sound.id))
}

fn info_of(sound: &editor_sounds::Sound) -> MediaInfo {
    MediaInfo {
        kind: MediaKind::Audio,
        duration: ms(sound.duration_ms),
        width: 0,
        height: 0,
        fps: Rational::new_unchecked(25, 1),
        audio_streams: 1,
    }
}

/// La piste « Bruitages » déjà là, la première si plusieurs.
fn sfx_track(sequence: &Sequence) -> Option<TrackId> {
    sequence
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Audio && t.name == TRACK_NAME)
        .map(|t| t.id.clone())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::{Origin, Transaction, apply_transaction};

    fn project() -> Project {
        Project::new(ProjectId::new("p"), SequenceId::new("s"))
    }

    fn file(sound: &editor_sounds::Sound) -> Result<SoundFile, String> {
        Ok((format!("/banque/{}.opus", sound.id), "1-abc".into()))
    }

    fn applied(project: &Project, commands: Vec<Command>) -> Project {
        let transaction = Transaction {
            label: "t".into(),
            origin: Origin::Ai,
            commands,
        };
        apply_transaction(project, &transaction).unwrap().project
    }

    fn clips(project: &Project) -> Vec<(i64, i64)> {
        let fps = project.active().unwrap().fps;
        let track = project
            .active()
            .unwrap()
            .tracks
            .iter()
            .find(|t| t.name == TRACK_NAME)
            .unwrap();
        track
            .clips
            .iter()
            .map(|c| (c.timeline_start.to_frame_floor(fps), c.duration.0))
            .collect()
    }

    #[test]
    fn the_strike_of_the_sound_lands_on_the_requested_frame() {
        let input = json!({"label": "x", "sounds": [{"sound": "whoosh", "at_f": [100]}]});
        let (commands, _) = build(&project(), &input, "t", &file).unwrap();
        let after = applied(&project(), commands);
        let fps = after.active().unwrap().fps;
        let clip = &clips(&after)[0];
        // whoosh : coup à 650 ms après le début du clip, à une image près de l'image 100.
        let frame = f64::from(fps.den) / f64::from(fps.num);
        let strike = clip.0 as f64 * frame + 0.65;
        assert!((strike - 100.0 * frame).abs() <= frame, "{strike}");
    }

    #[test]
    fn align_start_puts_the_beginning_of_the_sound_on_the_frame() {
        let input = json!({"label": "x", "sounds": [{"sound": "pop-1", "at_f": [50]}],
            "align": "start"});
        let (commands, _) = build(&project(), &input, "t", &file).unwrap();
        assert_eq!(clips(&applied(&project(), commands))[0].0, 50);
    }

    #[test]
    fn a_strike_before_the_start_trims_the_head_of_the_sound() {
        let input = json!({"label": "x", "sounds": [{"sound": "whoosh", "at_f": [0]}]});
        let (commands, _) = build(&project(), &input, "t", &file).unwrap();
        let after = applied(&project(), commands);
        let (start, duration) = clips(&after)[0];
        assert_eq!(start, 0);
        // Le reste du son (550 ms), à une image près (le clip se cale sur les images).
        let frame = Flicks::from_frame(1, after.active().unwrap().fps).0;
        assert!((duration - ms(1200 - 650).0).abs() <= frame, "{duration}");
    }

    #[test]
    fn two_sounds_on_the_same_instants_share_one_track_and_one_media_each() {
        let input = json!({"label": "x", "sounds": [
            {"sound": "pop-1", "at_f": [10, 100], "gain_db": -6},
            {"sound": "ding", "at_f": [100]}]});
        let (commands, _) = build(&project(), &input, "t", &file).unwrap();
        let imports = commands
            .iter()
            .filter(|c| matches!(c, Command::ImportMedia(_)))
            .count();
        assert_eq!(imports, 2);
        let after = applied(&project(), commands);
        assert_eq!(clips(&after).len(), 3);
    }

    #[test]
    fn a_second_call_reuses_the_track_and_the_media() {
        let input = json!({"label": "x", "sounds": [{"sound": "pop-1", "at_f": [10]}]});
        let (first, _) = build(&project(), &input, "a", &file).unwrap();
        let after = applied(&project(), first);
        let input = json!({"label": "x", "sounds": [{"sound": "pop-1", "at_f": [200]}]});
        let (second, _) = build(&after, &input, "b", &file).unwrap();
        assert!(second.iter().all(|c| matches!(c, Command::AddClip(_))));
    }

    #[test]
    fn the_proposal_is_valid_while_a_written_import_stays_forbidden() {
        let input = json!({"label": "Whoosh", "sounds": [{"sound": "whoosh", "at_f": [60]}]});
        let (valid, _) = crate::agent::propose_sound(&project(), &input, "t", &file).unwrap();
        assert!(
            valid
                .transaction
                .commands
                .iter()
                .any(|c| matches!(c, Command::ImportMedia(_)))
        );
        let written = json!({"label": "x", "commands": [{"type": "ImportMedia", "assets": [
            {"id": "m", "path": "/etc/passwd", "fingerprint": "1-a"}]}]});
        assert!(crate::agent::validate_proposal(&project(), &written).is_err());
    }

    #[test]
    fn an_unknown_sound_is_refused_with_the_list() {
        let input = json!({"label": "x", "sounds": [{"sound": "/etc/passwd", "at_f": [1]}]});
        let error = build(&project(), &input, "t", &file).err().unwrap();
        assert!(error.contains("whoosh"), "{error}");
    }
}
