//! Objets nuls et parenté (0.5, docs/milestones/0.5.md section 0.5-H).
//!
//! Un clip peut avoir un parent (`ClipProps.parent`), le plus souvent un objet nul
//! (`ClipSource::Null`, jamais rendu). Le parent donne à ses enfants un repère : sa position,
//! son échelle uniforme et sa rotation. Ce repère s'applique APRÈS le placement propre de
//! l'enfant (compositing : `Placement.parent` ; viewer : `parentFrameAt` en TS, même formule).
//!
//! Repère commun : pixels de séquence, origine au CENTRE du cadre, x vers la droite, y vers le
//! bas (celui de `Transform.position`). Le temps reste en `Flicks` ; seules les valeurs de
//! transformation sont des flottants, comme partout ailleurs.

use crate::apply::{GraphicPlacement, active_mut, add_graphic_clip, locate};
use crate::command::{AddNull, ClearParent, SetParent};
use crate::error::CommandError;
use crate::ids::ClipId;
use crate::model::{
    Animatable, Clip, ClipSource, Easing, Keyframe, Project, Sequence, TrackKind, Vec2,
};
use crate::time::{Flicks, Rational};

/// Profondeur maximale d'une chaîne de parents. Un projet reçu avec une chaîne plus longue est
/// refusé (chaque image évalue toute la chaîne de chaque calque).
pub const MAX_DEPTH: usize = 16;

/// Au-delà de ce nombre d'images, la conversion d'un enfant d'un parent animé (`ClearParent`,
/// parent supprimé) pose une keyframe toutes les quelques images au lieu de chaque image.
const MAX_BAKED_KEYS: i64 = 10_000;

// ---------------------------------------------------------------------------------------
// Repère d'un parent : une similitude (déplacement, échelle uniforme, rotation)
// ---------------------------------------------------------------------------------------

/// `p ↦ scale · R(rotation) · p + offset`. Sans cisaillement : un rectangle reste un rectangle
/// orienté, c'est ce qui garde les poignées du viewer exactes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParentFrame {
    pub offset: Vec2,
    pub scale: f32,
    /// Degrés, sens horaire à l'écran (y vers le bas).
    pub rotation: f32,
}

impl ParentFrame {
    pub const IDENTITY: ParentFrame = ParentFrame {
        offset: Vec2::ZERO,
        scale: 1.0,
        rotation: 0.0,
    };

    /// Le repère qu'un clip donne à ses enfants à `local` (temps relatif à son début) : origine
    /// à sa position, tourné et mis à l'échelle comme lui, comportements compris (0.6-B : un nul
    /// qui tourne fait tourner ses enfants). Un nul au repos ne change rien.
    pub fn of_clip(clip: &Clip, local: Flicks) -> ParentFrame {
        let t = &clip.props.transform;
        let m = crate::behaviors::motion_at(clip, local);
        let position = t.position.value_at(local);
        ParentFrame {
            offset: Vec2 {
                x: position.x + m.dx,
                y: position.y + m.dy,
            },
            scale: t.scale.value_at(local) * m.scale,
            rotation: t.rotation.value_at(local) + m.rotation,
        }
    }

    /// `self` puis `next` : le point passe d'abord par `self`.
    pub fn then(self, next: ParentFrame) -> ParentFrame {
        ParentFrame {
            offset: next.apply(self.offset),
            scale: self.scale * next.scale,
            rotation: self.rotation + next.rotation,
        }
    }

    pub fn apply(self, p: Vec2) -> Vec2 {
        let v = self.turn(p);
        Vec2 {
            x: v.x + self.offset.x,
            y: v.y + self.offset.y,
        }
    }

    /// Partie linéaire seulement (échelle et rotation) : pour un déplacement, pas un point.
    pub fn turn(self, v: Vec2) -> Vec2 {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        Vec2 {
            x: self.scale * (cos * v.x - sin * v.y),
            y: self.scale * (sin * v.x + cos * v.y),
        }
    }

    /// L'inverse, `None` si le repère écrase tout (échelle 0) ou n'est pas fini.
    pub fn inverse(self) -> Option<ParentFrame> {
        if !self.scale.is_finite() || self.scale.abs() < 1e-6 {
            return None;
        }
        let back = ParentFrame {
            offset: Vec2::ZERO,
            scale: 1.0 / self.scale,
            rotation: -self.rotation,
        };
        let o = back.turn(self.offset);
        Some(ParentFrame {
            offset: Vec2 { x: -o.x, y: -o.y },
            ..back
        })
    }

    pub fn is_identity(self) -> bool {
        self == ParentFrame::IDENTITY
    }
}

// ---------------------------------------------------------------------------------------
// Chaîne des parents
// ---------------------------------------------------------------------------------------

pub fn find_clip<'a>(sequence: &'a Sequence, id: &ClipId) -> Option<&'a Clip> {
    sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| &c.id == id)
}

/// Temps local d'un parent à l'instant `time` de la séquence, borné à sa plage : avant son
/// début il garde sa première valeur, après sa fin sa dernière.
fn clamped_local(clip: &Clip, time: Flicks) -> Flicks {
    (time - clip.timeline_start).clamp(Flicks::ZERO, clip.duration)
}

/// Repère donné à `clip` par la chaîne de ses parents à l'instant `time` de la séquence
/// (identité sans parent). Un parent introuvable arrête la chaîne ; `MAX_DEPTH` la borne.
pub fn chain_at(sequence: &Sequence, clip: &Clip, time: Flicks) -> ParentFrame {
    chain_with_layouts(sequence, clip, time, &crate::autolayout::Layouts::default())
}

/// `chain_at` avec les places de l'autolayout (0.6-G) : un parent rangé dans un groupe a son
/// origine décalée de sa place, comme son calque.
pub fn chain_with_layouts(
    sequence: &Sequence,
    clip: &Clip,
    time: Flicks,
    layouts: &crate::autolayout::Layouts,
) -> ParentFrame {
    let mut frame = ParentFrame::IDENTITY;
    let mut next = clip.props.parent.clone();
    for _ in 0..MAX_DEPTH {
        let Some(id) = next else { break };
        let Some(parent) = find_clip(sequence, &id) else {
            break;
        };
        let mut own = ParentFrame::of_clip(parent, clamped_local(parent, time));
        let slot = layouts.offset(&parent.id);
        own.offset.x += slot.x;
        own.offset.y += slot.y;
        frame = frame.then(own);
        next = parent.props.parent.clone();
    }
    frame
}

/// Vrai si aucun parent de la chaîne n'est animé : le repère est le même à tout instant.
fn chain_is_static(sequence: &Sequence, clip: &Clip) -> bool {
    let mut next = clip.props.parent.clone();
    for _ in 0..MAX_DEPTH {
        let Some(id) = next else { break };
        let Some(parent) = find_clip(sequence, &id) else {
            break;
        };
        let t = &parent.props.transform;
        let fixed = matches!(t.position, Animatable::Static(_))
            && matches!(t.scale, Animatable::Static(_))
            && matches!(t.rotation, Animatable::Static(_))
            && !parent.props.behaviors.iter().any(|b| b.enabled);
        if !fixed {
            return false;
        }
        next = parent.props.parent.clone();
    }
    true
}

/// Problème de la chaîne d'un clip (invariants, projet reçu compris), `None` si elle est saine.
pub(crate) fn chain_problem(sequence: &Sequence, clip: &Clip) -> Option<String> {
    let first = clip.props.parent.as_ref()?;
    if !on_video_track(sequence, &clip.id) {
        return Some(format!(
            "clip {} has a parent but is not on a video track",
            clip.id
        ));
    }
    let mut next = Some(first.clone());
    let mut depth = 0;
    while let Some(id) = next {
        if id == clip.id {
            return Some(format!(
                "clip {} is its own parent, through its parents",
                clip.id
            ));
        }
        depth += 1;
        if depth > MAX_DEPTH {
            return Some(format!(
                "clip {} has more than {MAX_DEPTH} levels of parents",
                clip.id
            ));
        }
        let Some(parent) = find_clip(sequence, &id) else {
            return Some(format!(
                "clip {}: parent {id} is not in its sequence",
                clip.id
            ));
        };
        if !on_video_track(sequence, &id) {
            return Some(format!(
                "clip {}: parent {id} is not on a video track",
                clip.id
            ));
        }
        next = parent.props.parent.clone();
    }
    None
}

fn on_video_track(sequence: &Sequence, id: &ClipId) -> bool {
    sequence
        .tracks
        .iter()
        .any(|t| t.kind == TrackKind::Video && t.clips.iter().any(|c| &c.id == id))
}

// ---------------------------------------------------------------------------------------
// Conversion des keyframes d'un enfant
// ---------------------------------------------------------------------------------------

/// Ajustement d'un clip au cadre (`fit` de `render/layout.rs`) : le point d'ancrage est en
/// pixels de la source, il pèse `fit` pixels de séquence. 1 pour un texte ou un nul.
pub(crate) fn layer_fit(project: &Project, sequence: &Sequence, clip: &Clip) -> f32 {
    let Some(info) = clip.media().and_then(|m| project.asset(m)?.info.as_ref()) else {
        return 1.0;
    };
    if info.width == 0 || info.height == 0 {
        return 1.0;
    }
    (sequence.width as f32 / info.width as f32).min(sequence.height as f32 / info.height as f32)
}

/// Valeurs propres d'un enfant passées par le repère `m` (image inchangée à l'écran) : le
/// calque est dessiné en `position + fit·ancre + R·K·(l − ancre)`, c'est donc son point
/// d'ancrage `position + fit·ancre` qui passe par `m`.
fn moved_position(m: ParentFrame, position: Vec2, anchor: Vec2, fit: f32) -> Vec2 {
    let pivot = m.apply(Vec2 {
        x: position.x + fit * anchor.x,
        y: position.y + fit * anchor.y,
    });
    Vec2 {
        x: pivot.x - fit * anchor.x,
        y: pivot.y - fit * anchor.y,
    }
}

/// Passe toutes les valeurs (keyframes comprises) de position, d'échelle et de rotation d'un
/// clip par le repère FIXE `m`.
fn retarget(clip: &mut Clip, fit: f32, m: ParentFrame) {
    let t = &mut clip.props.transform;
    let anchor = t.anchor;
    t.position = t.position.mapped(|p| moved_position(m, p, anchor, fit));
    t.scale = t.scale.mapped(|s| s * m.scale);
    t.rotation = t.rotation.mapped(|r| r + m.rotation);
}

/// Écrit l'image vue à chaque image (`chain` donne le repère à un instant de la séquence) dans
/// les valeurs propres du clip : une keyframe linéaire par image (ou toutes les quelques
/// images au-delà de `MAX_BAKED_KEYS`), sur toute sa durée.
fn bake(clip: &mut Clip, fit: f32, fps: Rational, chain: impl Fn(Flicks) -> ParentFrame) {
    let frames = clip.duration.to_frame_floor(fps).max(1);
    let step = (frames + MAX_BAKED_KEYS - 1) / MAX_BAKED_KEYS;
    let mut times: Vec<Flicks> = (0..=frames / step)
        .map(|k| Flicks::from_frame(k * step, fps).min(clip.duration))
        .collect();
    if times.last() != Some(&clip.duration) {
        times.push(clip.duration);
    }
    times.dedup();
    let t = &clip.props.transform;
    let anchor = t.anchor;
    let mut position = Vec::with_capacity(times.len());
    let mut scale = Vec::with_capacity(times.len());
    let mut rotation = Vec::with_capacity(times.len());
    for &local in &times {
        let m = chain(clip.timeline_start + local);
        position.push(Keyframe {
            tangents: None,
            time: local,
            value: moved_position(m, t.position.value_at(local), anchor, fit),
            easing: Easing::Linear,
        });
        scale.push(t.scale.value_at(local) * m.scale);
        rotation.push(t.rotation.value_at(local) + m.rotation);
    }
    let numbers = |values: Vec<f32>| -> Animatable<f32> {
        if values.iter().all(|v| *v == values[0]) {
            return Animatable::Static(values[0]);
        }
        Animatable::Keyframed(
            times
                .iter()
                .zip(values)
                .map(|(&time, value)| Keyframe {
                    tangents: None,
                    time,
                    value,
                    easing: Easing::Linear,
                })
                .collect(),
        )
    };
    let t = &mut clip.props.transform;
    t.scale = numbers(scale);
    t.rotation = numbers(rotation);
    t.position = if position.iter().all(|k| k.value == position[0].value) {
        Animatable::Static(position[0].value)
    } else {
        Animatable::Keyframed(position)
    };
}

/// Détache `clip` de sa chaîne de parents telle qu'elle est dans `sequence`, en gardant son
/// image à chaque instant.
fn detach(project: &Project, sequence: &Sequence, clip: &mut Clip) {
    let fit = layer_fit(project, sequence, clip);
    if chain_is_static(sequence, clip) {
        let m = chain_at(sequence, clip, clip.timeline_start);
        retarget(clip, fit, m);
    } else {
        let probe = clip.clone();
        bake(clip, fit, sequence.fps, |time| {
            chain_at(sequence, &probe, time)
        });
    }
    clip.props.parent = None;
}

/// Détache `clip` d'UN parent (`parent`, un groupe qu'on dissout, 0.6-G) en gardant son image :
/// ses valeurs passent par le repère de ce parent seul. Le reste de la chaîne ne change pas.
pub(crate) fn detach_one(project: &Project, sequence: &Sequence, clip: &mut Clip, parent: &Clip) {
    let fit = layer_fit(project, sequence, clip);
    let t = &parent.props.transform;
    let fixed = matches!(t.position, Animatable::Static(_))
        && matches!(t.scale, Animatable::Static(_))
        && matches!(t.rotation, Animatable::Static(_))
        && !parent.props.behaviors.iter().any(|b| b.enabled);
    if fixed {
        retarget(clip, fit, ParentFrame::of_clip(parent, Flicks::ZERO));
    } else {
        bake(clip, fit, sequence.fps, |time| {
            ParentFrame::of_clip(parent, clamped_local(parent, time))
        });
    }
}

// ---------------------------------------------------------------------------------------
// Commandes
// ---------------------------------------------------------------------------------------

pub(crate) fn add_null(project: &mut Project, c: &AddNull) -> Result<(), CommandError> {
    let place = GraphicPlacement {
        id: &c.id,
        track: &c.track,
        at: c.at,
        duration: c.duration,
        position: None,
        mode: crate::command::EditMode::Free,
    };
    add_graphic_clip(project, place, ClipSource::Null)
}

/// Le clip `id` de la séquence active, sur une piste vidéo.
fn visual_clip(sequence: &Sequence, id: &ClipId) -> Result<Clip, CommandError> {
    let (track, index) = locate(sequence, id)?;
    if sequence.tracks[track].kind != TrackKind::Video {
        return Err(CommandError::WrongClipKind {
            clip: id.clone(),
            expected: "a clip on a video track".into(),
        });
    }
    Ok(sequence.tracks[track].clips[index].clone())
}

/// Remplace le clip `id` (même place, même piste) : `update_clip` sans fermeture.
fn put_clip(sequence: &mut Sequence, clip: Clip) -> Result<(), CommandError> {
    let (track, index) = locate(sequence, &clip.id)?;
    sequence.tracks[track].clips.set(index, clip);
    Ok(())
}

pub(crate) fn set_parent(project: &mut Project, c: &SetParent) -> Result<(), CommandError> {
    let snapshot = project.clone();
    let seq = active_mut(project)?;
    visual_clip(seq, &c.parent)?;
    for id in &c.clips {
        let mut clip = visual_clip(seq, id)?;
        // Boucle : remonter la chaîne du futur parent ne doit jamais retomber sur ce clip.
        let mut cursor = Some(c.parent.clone());
        for _ in 0..=MAX_DEPTH {
            let Some(current) = cursor else { break };
            if &current == id {
                return Err(CommandError::out_of_range(
                    "parent",
                    "a clip cannot be its own parent, even through other clips",
                ));
            }
            cursor = find_clip(seq, &current).and_then(|p| p.props.parent.clone());
        }
        let at = c.at.unwrap_or(clip.timeline_start);
        let old = chain_at(seq, &clip, at);
        let mut probe = clip.clone();
        probe.props.parent = Some(c.parent.clone());
        let new = chain_at(seq, &probe, at);
        let Some(back) = new.inverse() else {
            return Err(CommandError::out_of_range(
                "parent",
                "the parent has a scale of 0 at this instant",
            ));
        };
        let fit = layer_fit(&snapshot, seq, &clip);
        // Image inchangée à `at` : ancien repère, puis l'inverse du nouveau.
        retarget(&mut clip, fit, old.then(back));
        clip.props.parent = Some(c.parent.clone());
        put_clip(seq, clip)?;
    }
    Ok(())
}

pub(crate) fn clear_parent(project: &mut Project, c: &ClearParent) -> Result<(), CommandError> {
    let snapshot = project.clone();
    let seq = active_mut(project)?;
    let before = seq.clone();
    for id in &c.clips {
        let mut clip = visual_clip(seq, id)?;
        if clip.props.parent.is_none() {
            continue;
        }
        detach(&snapshot, &before, &mut clip);
        put_clip(seq, clip)?;
    }
    Ok(())
}

/// Fin de transaction : un clip dont le parent a disparu de sa séquence garde son image (il
/// est converti avec la chaîne telle qu'elle était AVANT la transaction), puis perd son parent.
/// Sans trace de ce parent avant (collé depuis une autre séquence), le lien est seulement retiré.
pub(crate) fn normalize(before: &Project, after: &mut Project) {
    // Lecture seule d'abord : `iter_mut` sur un `imbl::Vector` copierait toute la séquence
    // (plus de partage avec l'état précédent), même sans rien changer.
    let mut orphans: Vec<(usize, Clip)> = Vec::new();
    for (index, seq) in after.sequences.iter().enumerate() {
        for clip in seq.tracks.iter().flat_map(|t| t.clips.iter()) {
            if let Some(parent) = &clip.props.parent
                && find_clip(seq, parent).is_none()
            {
                orphans.push((index, clip.clone()));
            }
        }
    }
    if orphans.is_empty() {
        return;
    }
    let snapshot = after.clone();
    for (index, mut clip) in orphans {
        let seq_id = snapshot.sequences[index].id.clone();
        let parent = clip.props.parent.clone();
        let old_seq = before.sequences.iter().find(|s| s.id == seq_id);
        match old_seq.filter(|old| parent.as_ref().is_some_and(|p| find_clip(old, p).is_some())) {
            Some(old) => detach(&snapshot, old, &mut clip),
            None => clip.props.parent = None,
        }
        // `put_clip` ne peut pas échouer : le clip vient de cette séquence.
        let _ = put_clip(&mut after.sequences[index], clip);
    }
}

/// Ids des parents remplacés par ceux des copies : un clip copié avec son parent suit la copie.
pub(crate) fn remap_parent(clip: &mut Clip, renamed: &[(ClipId, ClipId)]) {
    if let Some(parent) = &clip.props.parent
        && let Some((_, new)) = renamed.iter().find(|(old, _)| old == parent)
    {
        clip.props.parent = Some(new.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec2, b: Vec2) -> bool {
        (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3
    }

    #[test]
    fn a_frame_then_its_inverse_gives_back_the_point() {
        let f = ParentFrame {
            offset: Vec2 { x: 120.0, y: -40.0 },
            scale: 2.0,
            rotation: 30.0,
        };
        let p = Vec2 { x: 7.0, y: 11.0 };
        let back = f.inverse().unwrap();
        assert!(close(back.apply(f.apply(p)), p));
        assert!(close(f.then(back).apply(p), p));
    }

    #[test]
    fn rotation_is_clockwise_with_y_down() {
        let f = ParentFrame {
            rotation: 90.0,
            ..ParentFrame::IDENTITY
        };
        // Vers la droite → vers le bas à l'écran.
        assert!(close(
            f.apply(Vec2 { x: 1.0, y: 0.0 }),
            Vec2 { x: 0.0, y: 1.0 }
        ));
    }

    #[test]
    fn a_zero_scale_has_no_inverse() {
        let f = ParentFrame {
            scale: 0.0,
            ..ParentFrame::IDENTITY
        };
        assert!(f.inverse().is_none());
    }
}
