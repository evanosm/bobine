//! Couche d'accents (Bob v2, 2026-12-01) : sur les moments forts de la séquence active (moments
//! du dossier du média vus par le modèle vidéo, pics sonores des signaux), un zoom d'impact
//! (`PunchIn`, 108 à 110 % comme mesuré dans l'étude des TikToks) et, sur les plus forts, un
//! bruitage calé (`sfx::build`). Rust choisit et espace les accents : jamais collés à une coupe,
//! jamais plus d'un toutes les quelques secondes. Bob dose (`density`, `sounds`).

use crate::llm::ToolDef;
use crate::sfx::SoundFile;
use editor_core::Flicks;
use editor_core::command::{Command, PunchIn};
use editor_core::model::{Project, TrackKind};
use editor_core::time::FLICKS_PER_SECOND;
use serde_json::{Value, json};

pub const ADD_ACCENTS: &str = "add_accents";
/// Pas d'accent à moins de ça d'une coupe (secondes) : le zoom se lirait comme un saut.
const CUT_MARGIN_S: f64 = 0.4;
/// Bruitages : seulement sur les moments les plus forts, au plus ce nombre.
const MAX_SOUNDS: usize = 2;
/// Jusqu'à cette durée (secondes), un format court : accents serrés quoi que demande Bob.
const SHORT_S: f64 = 90.0;

/// Un moment fort sur la timeline de la séquence active.
#[derive(Debug, Clone, PartialEq)]
pub struct Moment {
    /// Secondes de la timeline.
    pub at: f64,
    /// 1 à 5.
    pub strength: u8,
    /// laugh, reaction, strong_line, visual, action, emotion, loud.
    pub kind: String,
}

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: ADD_ACCENTS.into(),
        description: "Emphasis layer built by Bobine on the strong moments of the active sequence \
            (what the video model saw, laughs and loud peaks): a punch-in zoom (108 to 110 %) on \
            each, held until the next cut, never on a cut, and a matching sound on the strongest \
            when `sounds` is true. Up to 90 s: one every 6 to 8 s whatever `density`. Longer \
            videos: `density` low (about one every 20 s) or high (every 6 to 8 s)."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string"},
                "density": {"type": "string", "enum": ["low", "high"]},
                "sounds": {"type": "boolean"}
            },
            "required": ["label"]
        }),
    }
}

/// Le bruitage qui va avec un type de moment (banque CC0 de `editor-sounds`). `None` : pas de
/// son (un rire n'a pas besoin d'un rire enregistré par-dessus).
fn sound_for(kind: &str) -> Option<&'static str> {
    match kind {
        "strong_line" | "emotion" => Some("impact"),
        "reaction" | "loud" => Some("boom"),
        "visual" | "action" => Some("whoosh"),
        _ => None,
    }
}

/// Les moments retenus : les plus forts d'abord, espacés d'au moins `gap` secondes, loin des
/// coupes (`cuts`, secondes de la timeline), dans `[0, end)`. Rendus dans l'ordre du temps.
pub fn pick(moments: &[Moment], cuts: &[f64], gap: f64, end: f64) -> Vec<Moment> {
    let mut sorted: Vec<&Moment> = moments
        .iter()
        .filter(|m| m.at > 0.3 && m.at < end - 0.5)
        .filter(|m| cuts.iter().all(|c| (m.at - c).abs() >= CUT_MARGIN_S))
        .collect();
    sorted.sort_by(|a, b| b.strength.cmp(&a.strength).then(a.at.total_cmp(&b.at)));
    let mut kept: Vec<Moment> = Vec::new();
    for m in sorted {
        if kept.iter().all(|k| (k.at - m.at).abs() >= gap) {
            kept.push(m.clone());
        }
    }
    kept.sort_by(|a, b| a.at.total_cmp(&b.at));
    kept
}

/// Un moment d'un média (secondes du MÉDIA) : dossier ou pic sonore.
pub struct MediaMoment {
    pub media: String,
    pub at: f64,
    pub strength: u8,
    pub kind: String,
}

/// Les moments des médias reportés sur la timeline de la séquence active, par chaque clip vidéo
/// qui montre cet instant à vitesse constante et à l'endroit (un ralenti ou une courbe de vitesse
/// a déjà son effet : pas d'accent dessus).
pub fn on_timeline(project: &Project, moments: &[MediaMoment]) -> Vec<Moment> {
    let Some(sequence) = project.active() else {
        return Vec::new();
    };
    let seconds = |f: Flicks| f.0 as f64 / FLICKS_PER_SECOND as f64;
    let mut out = Vec::new();
    for clip in sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| t.clips.iter())
    {
        let Some(media) = clip.media() else { continue };
        let rate = match clip.props.speed {
            editor_core::speed::Speed::Constant { rate } if !clip.props.reversed => rate as f64,
            _ => continue,
        };
        let from = seconds(clip.source_in);
        let to = from + seconds(clip.duration) * rate;
        for m in moments.iter().filter(|m| m.media == media.0) {
            if (from..to).contains(&m.at) {
                out.push(Moment {
                    at: seconds(clip.timeline_start) + (m.at - from) / rate,
                    strength: m.strength,
                    kind: m.kind.clone(),
                });
            }
        }
    }
    out
}

/// Les commandes de la couche d'accents, et le texte rendu à Bob.
pub fn build(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    moments: &[Moment],
    file: &dyn Fn(&editor_sounds::Sound) -> Result<SoundFile, String>,
) -> Result<(Vec<Command>, String), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let fps = sequence.fps;
    let seconds = |f: Flicks| f.0 as f64 / FLICKS_PER_SECOND as f64;
    let end = seconds(sequence.duration());
    // Un format court a toujours le rythme serré (essai 15 : Bob avait choisi `low` sur 50 s,
    // deux zooms à peine vus) ; `density` ne règle que les vidéos longues.
    let high = end <= SHORT_S || input.get("density").and_then(Value::as_str) == Some("high");
    let gap = if high { 7.0 } else { 20.0 };
    // Clips vidéo de média de la séquence, du plus haut au plus bas : celui qui est vu.
    let clips: Vec<&editor_core::model::Clip> = sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.enabled && c.media().is_some())
        .collect();
    let cuts: Vec<f64> = clips
        .iter()
        .flat_map(|c| [seconds(c.timeline_start), seconds(c.end())])
        .collect();
    let chosen = pick(moments, &cuts, gap, end);
    if chosen.is_empty() {
        return Err(
            "no strong moment found away from the cuts: no accent to add (or watch the media \
            with `get_dossier` first)"
                .into(),
        );
    }
    let mut commands = Vec::new();
    let mut sounds = Vec::new();
    let mut by_strength: Vec<&Moment> = chosen.iter().collect();
    by_strength.sort_by_key(|m| std::cmp::Reverse(m.strength));
    let loudest: Vec<f64> = by_strength.iter().take(MAX_SOUNDS).map(|m| m.at).collect();
    for (n, m) in chosen.iter().enumerate() {
        let at = Flicks((m.at * FLICKS_PER_SECOND as f64).round() as i64);
        let Some(clip) = clips
            .iter()
            .find(|c| c.timeline_start <= at && at < c.end())
        else {
            continue;
        };
        commands.push(Command::PunchIn(PunchIn {
            clip: clip.id.clone(),
            at: at - clip.timeline_start,
            // 108 à 110 % (étude des TikToks) : plus fort sur les moments les plus forts.
            amount: Some(if m.strength >= 4 { 10.0 } else { 8.0 }),
            frames: Some(4),
            // Tenu jusqu'à la coupe suivante (le punch-in des TikToks) : un zoom qui retombe
            // en 12 images ne se voyait pas.
            release: Some(0),
            effect: Some(editor_core::ids::EffectId(format!("{id_prefix}-punch{n}"))),
        }));
        let wants_sound = input
            .get("sounds")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if wants_sound
            && loudest.contains(&m.at)
            && let Some(sound) = sound_for(&m.kind)
        {
            sounds.push(json!({"sound": sound, "at_f": at.to_frame_nearest(fps)}));
        }
    }
    let mut text = format!(
        "{} punch-in(s) on the strongest moments ({}).",
        commands.len(),
        chosen
            .iter()
            .map(|m| format!("{} at {:.1} s", m.kind, m.at))
            .collect::<Vec<_>>()
            .join(", ")
    );
    if !sounds.is_empty() {
        let (sfx, said) = crate::sfx::build(
            project,
            &json!({"sounds": sounds}),
            &format!("{id_prefix}-acc"),
            file,
        )?;
        commands.extend(sfx);
        text += &format!(" {said}");
    }
    Ok((commands, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(at: f64, strength: u8) -> Moment {
        Moment {
            at,
            strength,
            kind: "strong_line".into(),
        }
    }

    #[test]
    fn the_strongest_moments_are_kept_spaced_and_away_from_cuts() {
        let moments = vec![m(5.0, 3), m(6.0, 5), m(14.0, 4), m(20.1, 5), m(29.0, 2)];
        // Une coupe à 20 s : le moment de 20,1 s est trop près.
        let kept = pick(&moments, &[20.0], 7.0, 40.0);
        let at: Vec<f64> = kept.iter().map(|k| k.at).collect();
        assert_eq!(at, vec![6.0, 14.0, 29.0]);
    }

    #[test]
    fn a_long_video_gets_few_accents() {
        let moments: Vec<Moment> = (1..30).map(|i| m(i as f64 * 4.0, 3)).collect();
        assert!(pick(&moments, &[], 20.0, 120.0).len() <= 6);
    }
}
