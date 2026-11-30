//! `look_sequence` (perception PE-3, avancé en 0.5-C) : images COMPOSÉES de la séquence active
//! à quelques instants (titres, effets, keyframes, transitions compris), pour que Bob ou un
//! client MCP vérifie son montage à l'image près.
//!
//! Ici : la lecture de la demande (numéros d'image ou timecodes), ses bornes, et le texte qui
//! accompagne les images. Le rendu est fait par l'app (`AgentHost::render_sequence`, même
//! compositing que l'export) : ce crate ne produit aucun pixel.

use crate::llm::{ToolDef, ToolImage};
use editor_core::model::Sequence;
use editor_core::{Flicks, Rational};
use serde_json::{Value, json};

/// Nom de l'outil (perception-v1, §6.4).
pub const LOOK_SEQUENCE: &str = "look_sequence";
/// Instants par appel, au plus (une planche).
pub const MAX_IMAGES: usize = 6;
/// Plus grand côté d'une image seule, en pixels.
pub const DEFAULT_SIZE: u32 = 768;
/// Plus grand côté de chaque image d'une planche (plusieurs instants).
pub const DEFAULT_SHEET_SIZE: u32 = 512;
const MIN_SIZE: u32 = 64;
const MAX_SIZE: u32 = 1536;

/// Une demande validée : les images de la séquence à rendre et la taille.
#[derive(Debug, Clone, PartialEq)]
pub struct LookRequest {
    /// Numéros d'image à la cadence de la séquence, dans l'ordre demandé.
    pub frames: Vec<i64>,
    /// Début de chaque image, en flicks (ce que rend l'export pour cette image).
    pub times: Vec<Flicks>,
    /// Plus grand côté de chaque image, en pixels (jamais plus que la séquence).
    pub size: u32,
}

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: LOOK_SEQUENCE.into(),
        description: format!(
            "See the edit: images of the ACTIVE sequence as it renders (all tracks composited: \
            titles, effects, keyframes, transitions, crops), at up to {MAX_IMAGES} instants. Use \
            it to check your edits visually. Give `frames` (frame numbers at the sequence frame \
            rate, 0 = first image) or `timecodes` (`HH:MM:SS:FF`, as shown in Bobine). Each \
            image costs about 200 to 800 input tokens: ask only for the instants you need. \
            Default size: {DEFAULT_SIZE} px on the longest side for one image, \
            {DEFAULT_SHEET_SIZE} px each for several."
        ),
        input_schema: json!({
            "type": "object",
            "properties": {
                "frames": {"type": "array", "items": {"type": "integer", "minimum": 0},
                    "description": "Frame numbers at the sequence frame rate."},
                "timecodes": {"type": "array", "items": {"type": "string"},
                    "description": "Timecodes `HH:MM:SS:FF`."},
                "size": {"type": "integer", "minimum": MIN_SIZE, "maximum": MAX_SIZE,
                    "description": "Longest side of each image, in pixels."}
            },
            "required": []
        }),
    }
}

/// Images par seconde nominales du timecode (29,97 → 30).
fn frames_per_second(fps: Rational) -> i64 {
    let (num, den) = (i64::from(fps.num), i64::from(fps.den.max(1)));
    ((num + den / 2) / den).max(1)
}

/// Timecode `HH:MM:SS:FF` d'une image, comme l'affiche Bobine (`formatTimecode`, `ui/src/time.ts`) :
/// les secondes sont celles de l'horloge, `FF` l'image dans cette seconde.
pub fn timecode(frame: i64, fps: Rational) -> String {
    let (num, den) = (i128::from(fps.num.max(1)), i128::from(fps.den.max(1)));
    let frame = frame.max(0) as i128;
    let total_seconds = frame * den / num;
    let first_of_second = (2 * total_seconds * num + den) / (2 * den);
    let ff = (frame - first_of_second).min(i128::from(frames_per_second(fps) - 1));
    format!(
        "{:02}:{:02}:{:02}:{:02}",
        total_seconds / 3600,
        total_seconds / 60 % 60,
        total_seconds % 60,
        ff
    )
}

/// Inverse de `timecode`.
pub(crate) fn parse_timecode(text: &str, fps: Rational) -> Result<i64, String> {
    let bad = || format!("invalid timecode `{text}`: expected HH:MM:SS:FF");
    let parts: Vec<i64> = text
        .trim()
        .split(':')
        .map(|p| p.parse::<i64>().map_err(|_| bad()))
        .collect::<Result<_, _>>()?;
    let [hh, mm, ss, ff] = parts[..] else {
        return Err(bad());
    };
    if hh < 0 || !(0..60).contains(&mm) || !(0..60).contains(&ss) {
        return Err(bad());
    }
    if !(0..frames_per_second(fps)).contains(&ff) {
        return Err(format!(
            "invalid timecode `{text}`: FF goes from 00 to {:02} at this frame rate",
            frames_per_second(fps) - 1
        ));
    }
    let (num, den) = (i128::from(fps.num.max(1)), i128::from(fps.den.max(1)));
    let seconds = i128::from((hh * 60 + mm) * 60 + ss);
    // Première image de cette seconde (arrondie au plus proche, comme l'affichage).
    let first = (2 * seconds * num + den) / (2 * den);
    Ok((first + i128::from(ff)) as i64)
}

/// Nombre d'images de la séquence (la dernière commence avant la fin).
fn frame_count(sequence: &Sequence) -> i64 {
    frames_in(sequence.duration(), sequence.fps)
}

/// Nombre d'images d'une durée à cette cadence (la dernière commence avant la fin).
pub(crate) fn frames_in(duration: Flicks, fps: Rational) -> i64 {
    if duration <= Flicks::ZERO {
        return 0;
    }
    (duration - Flicks(1)).to_frame_floor(fps) + 1
}

/// Les instants demandés (`frames` puis `timecodes`), dans l'ordre, sans les borner. Partagé avec
/// `look_media`.
pub(crate) fn requested_frames(input: &Value, fps: Rational) -> Result<Vec<i64>, String> {
    let mut frames = Vec::new();
    if let Some(list) = input.get("frames").and_then(Value::as_array) {
        for value in list {
            frames.push(
                value
                    .as_i64()
                    .ok_or("`frames` must contain integers (frame numbers)")?,
            );
        }
    }
    if let Some(list) = input.get("timecodes").and_then(Value::as_array) {
        for value in list {
            let text = value.as_str().ok_or("`timecodes` must contain strings")?;
            frames.push(parse_timecode(text, fps)?);
        }
    }
    if frames.len() > MAX_IMAGES {
        return Err(format!(
            "at most {MAX_IMAGES} instants per call, {} asked",
            frames.len()
        ));
    }
    Ok(frames)
}

/// Taille demandée (`size`), sinon celle par défaut pour `count` images, bornée et jamais plus
/// grande que `longest_side` (la séquence ou le média). Partagé avec `look_media`.
pub(crate) fn requested_size(input: &Value, count: usize, longest_side: u32) -> u32 {
    let default = if count == 1 {
        DEFAULT_SIZE
    } else {
        DEFAULT_SHEET_SIZE
    };
    let asked = input
        .get("size")
        .and_then(Value::as_u64)
        .map_or(default, |s| {
            s.clamp(u64::from(MIN_SIZE), u64::from(MAX_SIZE)) as u32
        });
    asked.min(longest_side).max(1)
}

/// Lit et borne la demande. `Err` : message pour le modèle (que corriger).
pub fn parse(sequence: &Sequence, input: &Value) -> Result<LookRequest, String> {
    let fps = sequence.fps;
    let frames = requested_frames(input, fps)?;
    if frames.is_empty() {
        return Err("give at least one instant in `frames` or `timecodes`".into());
    }
    let count = frame_count(sequence);
    if count == 0 {
        return Err("the active sequence is empty: there is nothing to see yet".into());
    }
    if let Some(outside) = frames.iter().find(|f| !(0..count).contains(*f)) {
        return Err(format!(
            "frame {outside} is outside the sequence: frames go from 0 to {} ({} to {})",
            count - 1,
            timecode(0, fps),
            timecode(count - 1, fps)
        ));
    }
    // Jamais agrandie au-delà de la taille de la séquence.
    let size = requested_size(input, frames.len(), sequence.width.max(sequence.height));
    let times = frames.iter().map(|f| Flicks::from_frame(*f, fps)).collect();
    Ok(LookRequest {
        frames,
        times,
        size,
    })
}

/// Taille d'une image dont le plus grand côté vaut `size`, au rapport de la séquence.
pub fn image_size(sequence_size: (u32, u32), size: u32) -> (u32, u32) {
    let (w, h) = (sequence_size.0.max(1), sequence_size.1.max(1));
    let scaled = |side: u32, long: u32| {
        ((u64::from(side) * u64::from(size) + u64::from(long) / 2) / u64::from(long)).max(1) as u32
    };
    if w >= h {
        (size, scaled(h, w))
    } else {
        (scaled(w, h), size)
    }
}

/// Le texte qui accompagne les images : de quoi relier chaque image à son instant.
pub fn describe(sequence: &Sequence, request: &LookRequest, images: &[ToolImage]) -> Value {
    let fps = sequence.fps;
    let described: Vec<Value> = request
        .frames
        .iter()
        .zip(&request.times)
        .zip(images)
        .map(|((frame, time), image)| {
            json!({
                "frame": frame,
                "timecode": timecode(*frame, fps),
                "time_s": (time.as_seconds_f64() * 1000.0).round() / 1000.0,
                "width": image.width,
                "height": image.height,
            })
        })
        .collect();
    json!({
        "sequence": sequence.name,
        "fps": {"num": fps.num, "den": fps.den},
        "frame_count": frame_count(sequence),
        "images": described,
        "note": "The images follow, in this order.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::command::{AddTextClip, SetSequenceSettings};
    use editor_core::ids::{ClipId, ProjectId, SequenceId, TrackId};
    use editor_core::model::Project;
    use editor_core::{Command, Editor, Origin, Transaction};

    /// Séquence à `fps` dont un titre dure `duration_frames` images.
    fn sequence(fps: Rational, duration_frames: i64) -> Sequence {
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let commands = vec![
            Command::SetSequenceSettings(SetSequenceSettings {
                width: None,
                height: None,
                fps: Some(fps),
                auto_settings: Some(false),
                conform: None,
                micro_fades: None,
            }),
            Command::AddTextClip(AddTextClip {
                id: ClipId::new("t"),
                track: TrackId::new("s.v1"),
                at: Flicks::ZERO,
                duration: Some(Flicks::from_frame(duration_frames, fps)),
                text: "Titre".into(),
                style: None,
                position: None,
                mode: None,
            }),
        ];
        editor
            .dispatch(&Transaction {
                label: "test".into(),
                origin: Origin::User,
                commands,
            })
            .unwrap();
        editor.project().active().unwrap().clone()
    }

    fn fps(num: u32, den: u32) -> Rational {
        Rational::new_unchecked(num, den)
    }

    #[test]
    fn timecodes_match_the_ones_shown_in_bobine_and_read_back() {
        assert_eq!(timecode(0, fps(25, 1)), "00:00:00:00");
        assert_eq!(timecode(1651, fps(25, 1)), "00:01:06:01");
        // 29,97 : les secondes sont celles de l'horloge (comme `formatTimecode`).
        assert_eq!(timecode(30, fps(30_000, 1001)), "00:00:01:00");
        for rate in [fps(24, 1), fps(30_000, 1001), fps(24_000, 1001), fps(60, 1)] {
            for frame in [0, 1, 29, 30, 1799, 107_891] {
                let text = timecode(frame, rate);
                assert_eq!(parse_timecode(&text, rate), Ok(frame), "{text}");
            }
        }
    }

    #[test]
    fn frames_and_timecodes_give_the_start_of_each_image() {
        let seq = sequence(fps(25, 1), 250);
        let request = parse(
            &seq,
            &json!({"frames": [0, 100], "timecodes": ["00:00:09:24"]}),
        )
        .unwrap();
        assert_eq!(request.frames, [0, 100, 249]);
        assert_eq!(request.times[1], Flicks::from_seconds(4));
        assert_eq!(request.size, DEFAULT_SHEET_SIZE);
    }

    #[test]
    fn instants_outside_the_sequence_are_refused_with_the_valid_range() {
        let seq = sequence(fps(25, 1), 250);
        let error = parse(&seq, &json!({"frames": [250]})).unwrap_err();
        assert!(error.contains("from 0 to 249"), "{error}");
        assert!(parse(&seq, &json!({"timecodes": ["00:00:01:25"]})).is_err());
        assert!(parse(&seq, &json!({"timecodes": ["1:2"]})).is_err());
        assert!(parse(&seq, &json!({})).is_err());
        let too_many = json!({"frames": [0, 1, 2, 3, 4, 5, 6]});
        assert!(parse(&seq, &too_many).is_err());
    }

    #[test]
    fn an_empty_sequence_has_nothing_to_see() {
        let project = Project::new(ProjectId::new("p"), SequenceId::new("s"));
        let error = parse(project.active().unwrap(), &json!({"frames": [0]})).unwrap_err();
        assert!(error.contains("empty"));
    }

    #[test]
    fn one_image_is_768_px_wide_and_never_larger_than_the_sequence() {
        let mut seq = sequence(fps(30, 1), 30);
        assert_eq!(
            parse(&seq, &json!({"frames": [0]})).unwrap().size,
            DEFAULT_SIZE
        );
        assert_eq!(image_size((1920, 1080), 768), (768, 432));
        assert_eq!(image_size((1080, 1920), 768), (432, 768));
        seq.width = 640;
        seq.height = 360;
        let small = parse(&seq, &json!({"frames": [0], "size": 1536})).unwrap();
        assert_eq!(small.size, 640);
    }
}
