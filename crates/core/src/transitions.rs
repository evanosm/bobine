//! Transitions (V4) : posées SUR une coupe entre deux clips voisins d'une même piste.
//!
//! La règle de knowledge/02 (pas de chevauchement sur une piste) reste vraie : une transition
//! ne déplace aucun clip au moment de la lecture. Elle est centrée sur la coupe et lit la
//! matière AU-DELÀ des points d'entrée et de sortie : le clip de gauche continue après sa fin
//! (`tail`), celui de droite commence avant son début (`lead`).
//!
//! Quand la matière manque (clips entiers), la pose (`AddTransition`, durée changée par
//! `SetTransitionParams`) la prend DANS les clips, comme CapCut ou iMovie : la fin de `from`
//! et le début de `to` sont rognés de la part manquante, puis `to` et ce qui suit reculent
//! (`clip_commands::make_room`). Un clip trop court réduit la durée ; `NotEnoughMaterial`
//! seulement sous une image.
//!
//! ```text
//!   avant :  from ═══════╪═══════ to          (aucune matière autour de la coupe)
//!   après :  from ══════╪═══ ─ ┐              from rogné de `tail`
//!                  └ ─ ═╪═══════ to           to rogné de `lead`, collé à from
//!                  |lead |tail|               matière rendue disponible
//! ```

use crate::ids::{ClipId, TransitionId};
use crate::model::{Clip, Easing, MediaKind, Project, Track, TrackKind, Vec2};
use crate::time::{Flicks, Rational};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::f32::consts::FRAC_PI_2;

/// A transition on the cut between two neighbor clips of a track (`from` ends exactly where
/// `to` starts). It is centered on the cut and uses media beyond their edges.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Transition {
    pub id: TransitionId,
    /// The clip on the left of the cut.
    pub from: ClipId,
    /// The clip on the right of the cut.
    pub to: ClipId,
    pub kind: TransitionKind,
    /// Total length, centered on the cut.
    pub duration: Flicks,
    /// Push, slide and wipe: where the motion goes.
    pub direction: TransitionDirection,
    pub easing: Easing,
}

/// Kind of transition. Audio tracks only take `crossfade` (constant power).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    /// Cross dissolve (video), constant-power crossfade (audio).
    Crossfade,
    /// Fade to black, then from black.
    DipToBlack,
    /// Fade to white, then from white.
    DipToWhite,
    /// The next clip pushes the previous one out of the frame.
    Push,
    /// The next clip slides over the previous one.
    Slide,
    /// Zoom through: the previous clip grows and the next one appears.
    Zoom,
    /// A straight edge reveals the next clip.
    Wipe,
    /// The previous clip blurs out while the next one blurs in (V6, Gaussian blur).
    Blur,
}

/// Direction of the motion: `left` = things move to the left (the next clip comes from the
/// right).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum TransitionDirection {
    #[default]
    Left,
    Right,
    Up,
    Down,
}

impl TransitionDirection {
    /// Vecteur unitaire du mouvement (y vers le bas).
    pub fn vector(self) -> Vec2 {
        match self {
            TransitionDirection::Left => Vec2 { x: -1.0, y: 0.0 },
            TransitionDirection::Right => Vec2 { x: 1.0, y: 0.0 },
            TransitionDirection::Up => Vec2 { x: 0.0, y: -1.0 },
            TransitionDirection::Down => Vec2 { x: 0.0, y: 1.0 },
        }
    }
}

impl Transition {
    /// Partie avant la coupe (lue dans la matière avant le début de `to`).
    pub fn lead(&self) -> Flicks {
        Flicks(self.duration.0 / 2)
    }

    /// Partie après la coupe (lue dans la matière après la fin de `from`).
    pub fn tail(&self) -> Flicks {
        self.duration - self.lead()
    }
}

/// Durée par défaut d'une transition : 0,5 s.
pub fn default_duration() -> Flicks {
    Flicks(crate::time::FLICKS_PER_SECOND / 2)
}

/// Matière disponible (temps de timeline) AVANT le début du clip. `None` = illimitée
/// (image fixe, texte).
pub fn material_before(project: &Project, clip: &Clip) -> Option<Flicks> {
    media_duration(project, clip)?;
    Some(timeline_time(clip, clip.source_in))
}

/// Matière disponible APRÈS la fin du clip. `None` = illimitée.
pub fn material_after(project: &Project, clip: &Clip) -> Option<Flicks> {
    let media = media_duration(project, clip)? - (clip.source_in + clip.source_span());
    Some(timeline_time(clip, media))
}

/// Temps de timeline qu'il faut pour lire `media` à la vitesse du clip, arrondi vers le bas.
fn timeline_time(clip: &Clip, media: Flicks) -> Flicks {
    Flicks((media.0.max(0) as f64 / clip.props.speed.rate()).floor() as i64)
}

/// Durée du média lu par le clip, `None` si elle ne limite rien (image, texte…).
fn media_duration(project: &Project, clip: &Clip) -> Option<Flicks> {
    let info = project.asset(clip.media()?)?.info.as_ref()?;
    (info.kind != MediaKind::Image).then_some(info.duration)
}

/// Plus longue durée possible pour une transition entre `from` et `to` sur `track`, sans
/// compter la transition `ignore` (celle qu'on modifie) : matière des deux clips, et chaque
/// clip doit pouvoir contenir la moitié de chacune de ses transitions.
pub fn max_duration(
    project: &Project,
    track: &Track,
    from: &Clip,
    to: &Clip,
    ignore: Option<&TransitionId>,
) -> Flicks {
    let others = || {
        track
            .transitions
            .iter()
            .filter(move |t| Some(&t.id) != ignore)
    };
    // Ce que les AUTRES transitions prennent déjà de chaque clip.
    let from_taken: Flicks = others()
        .filter(|t| t.to == from.id)
        .map(|t| t.tail())
        .fold(Flicks::ZERO, |a, b| a + b);
    let to_taken: Flicks = others()
        .filter(|t| t.from == to.id)
        .map(|t| t.lead())
        .fold(Flicks::ZERO, |a, b| a + b);
    let mut max = i64::MAX;
    // Une demi-transition par côté : la durée totale vaut au plus deux fois chaque limite.
    let mut limit = |half: Flicks| max = max.min(half.0.max(0).saturating_mul(2));
    if let Some(after) = material_after(project, from) {
        limit(after);
    }
    if let Some(before) = material_before(project, to) {
        limit(before);
    }
    limit(from.duration - from_taken);
    limit(to.duration - to_taken);
    Flicks(max)
}

/// Garde les transitions cohérentes après une transaction : celles dont la coupe a disparu
/// (clip supprimé, déplacé, coupé ailleurs) sont retirées, celles devenues trop longues
/// (clip rogné, matière perdue) sont raccourcies, et retirées sous une image.
pub(crate) fn normalize(project: &mut Project) {
    let snapshot = project.clone();
    for (s, seq) in snapshot.sequences.iter().enumerate() {
        let fps = seq.fps;
        for (t, track) in seq.tracks.iter().enumerate() {
            if track.transitions.is_empty() {
                continue;
            }
            let mut kept: Vec<Transition> = Vec::new();
            for transition in &track.transitions {
                let from = track.clips.iter().find(|c| c.id == transition.from);
                let to = track.clips.iter().find(|c| c.id == transition.to);
                let (Some(from), Some(to)) = (from, to) else {
                    continue;
                };
                if from.end() != to.timeline_start {
                    continue;
                }
                let mut fixed = transition.clone();
                // Calcul sur la piste avec les transitions déjà gardées (ordre stable).
                let mut partial = track.clone();
                partial.transitions = kept.clone();
                let max = floor_to_frame(max_duration(&snapshot, &partial, from, to, None), fps);
                if fixed.duration > max {
                    fixed.duration = max;
                }
                if fixed.duration >= Flicks::from_frame(1, fps) {
                    kept.push(fixed);
                }
            }
            if kept != track.transitions
                && let Some(target) = project
                    .sequences
                    .get_mut(s)
                    .and_then(|seq| seq.tracks.get_mut(t))
            {
                target.transitions = kept;
            }
        }
    }
}

pub(crate) fn floor_to_frame(t: Flicks, fps: Rational) -> Flicks {
    if t.0 == i64::MAX {
        return t;
    }
    Flicks::from_frame(t.to_frame_floor(fps), fps)
}

/// Vérifie les transitions d'une piste (invariant) : clips voisins sur la piste, une seule
/// transition par coupe, type permis sur la piste, durée possible.
pub(crate) fn check_track(project: &Project, track: &Track) -> Result<(), String> {
    let mut cuts: Vec<&ClipId> = Vec::new();
    for transition in &track.transitions {
        let from = track.clips.iter().find(|c| c.id == transition.from);
        let to = track.clips.iter().find(|c| c.id == transition.to);
        let (Some(from), Some(to)) = (from, to) else {
            return Err(format!(
                "transition {} refers to clips that are not on track {}",
                transition.id, track.id
            ));
        };
        if from.end() != to.timeline_start {
            return Err(format!(
                "transition {}: clips {} and {} are not next to each other",
                transition.id, from.id, to.id
            ));
        }
        if cuts.contains(&&transition.from) {
            return Err(format!("two transitions on the cut after clip {}", from.id));
        }
        cuts.push(&transition.from);
        allowed_on(track.kind, transition.kind)?;
        if transition.duration <= Flicks::ZERO {
            return Err(format!("transition {} has no duration", transition.id));
        }
        let max = max_duration(project, track, from, to, Some(&transition.id));
        if transition.duration > max {
            return Err(format!(
                "transition {} is longer than the media available around its cut",
                transition.id
            ));
        }
    }
    Ok(())
}

/// Une piste audio ne prend que le fondu enchaîné.
pub fn allowed_on(track: TrackKind, kind: TransitionKind) -> Result<(), String> {
    match (track, kind) {
        (TrackKind::Video, _) | (TrackKind::Audio, TransitionKind::Crossfade) => Ok(()),
        (TrackKind::Audio, _) => Err("audio tracks only take a crossfade".into()),
    }
}

// ---------------------------------------------------------------------------------------
// Lecture : ce qui est actif à un instant
// ---------------------------------------------------------------------------------------

/// Ce qu'une piste joue à un instant : un clip seul, ou une transition entre deux clips.
#[derive(Debug, Clone, PartialEq)]
pub enum TrackMoment<'a> {
    Clip(&'a Clip),
    Transition {
        transition: &'a Transition,
        from: &'a Clip,
        to: &'a Clip,
        /// 0 au début de la transition, 1 à la fin (linéaire, sans easing).
        progress: f32,
    },
}

/// Ce que joue la piste à `time` (clips désactivés exclus).
pub fn moment_at(track: &Track, time: Flicks) -> Option<TrackMoment<'_>> {
    for transition in &track.transitions {
        let Some((from, to)) = transition_clips(track, transition) else {
            continue;
        };
        let cut = to.timeline_start;
        let start = cut - transition.lead();
        let end = cut + transition.tail();
        if time >= start && time < end {
            let progress = ((time - start).0 as f64 / transition.duration.0.max(1) as f64) as f32;
            return match (from.enabled, to.enabled) {
                (true, true) => Some(TrackMoment::Transition {
                    transition,
                    from,
                    to,
                    progress,
                }),
                // Un des deux clips est désactivé : l'autre est joué seul, sans transition.
                (true, false) if time < cut => Some(TrackMoment::Clip(from)),
                (false, true) if time >= cut => Some(TrackMoment::Clip(to)),
                _ => None,
            };
        }
    }
    track
        .clips
        .iter()
        .find(|c| c.enabled && c.timeline_start <= time && time < c.end())
        .map(TrackMoment::Clip)
}

fn transition_clips<'a>(track: &'a Track, t: &Transition) -> Option<(&'a Clip, &'a Clip)> {
    let from = track.clips.iter().find(|c| c.id == t.from)?;
    let to = track.clips.iter().find(|c| c.id == t.to)?;
    Some((from, to))
}

/// Plage de timeline où le clip est lu, poignées de ses transitions comprises.
pub fn play_span(track: &Track, clip: &Clip) -> (Flicks, Flicks) {
    let mut start = clip.timeline_start;
    let mut end = clip.end();
    for t in &track.transitions {
        if t.to == clip.id {
            start = start - t.lead();
        }
        if t.from == clip.id {
            end = end + t.tail();
        }
    }
    (start, end)
}

/// Gain d'un fondu enchaîné audio en puissance constante : (clip qui part, clip qui arrive).
pub fn crossfade_gains(progress: f32) -> (f32, f32) {
    let p = progress.clamp(0.0, 1.0) * FRAC_PI_2;
    (p.cos(), p.sin())
}

/// Gain audio de la transition pour `clip` à `time` (1 hors transition).
pub fn audio_transition_gain(track: &Track, clip: &Clip, time: Flicks) -> f32 {
    for t in &track.transitions {
        let is_from = t.from == clip.id;
        let is_to = t.to == clip.id;
        if !is_from && !is_to {
            continue;
        }
        let Some((_, to)) = transition_clips(track, t) else {
            continue;
        };
        let start = to.timeline_start - t.lead();
        let end = to.timeline_start + t.tail();
        if time < start || time >= end {
            continue;
        }
        let progress = ((time - start).0 as f64 / t.duration.0.max(1) as f64) as f32;
        let (out_gain, in_gain) = crossfade_gains(progress);
        return if is_from { out_gain } else { in_gain };
    }
    1.0
}
