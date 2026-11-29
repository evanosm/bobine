//! Commandes de la pile d'effets (0.5, lot E2) : ajouter, retirer, régler, réordonner,
//! dupliquer, préréglage, et le zoom d'impact (un effet de la pile depuis FX-0).
//!
//! Mêmes règles que `apply.rs` : fonctions PURES, appelées par `apply_command`. La validité
//! d'une pile (bornes, nombre d'effets, ids) est revérifiée par les invariants.

use crate::apply::{active_mut, clip, locate, update_clip, upsert_key};
use crate::clip_effects::{
    ClipEffect, EffectKind, MAX_EFFECTS_PER_CLIP, apply_preset, new_effect,
    settable_option_problem, value_problem,
};
use crate::command::*;
use crate::error::CommandError;
use crate::ids::{ClipId, EffectId};
use crate::model::*;
use crate::time::Flicks;

fn at_least_one(clips: &[ClipId]) -> Result<(), CommandError> {
    if clips.is_empty() {
        return Err(CommandError::out_of_range("clips", "at least one clip"));
    }
    Ok(())
}

/// Seuls les clips des pistes vidéo (images, vidéos, textes) portent des effets d'image.
fn video_clip<'a>(seq: &'a Sequence, id: &ClipId) -> Result<&'a Clip, CommandError> {
    let (t, _) = locate(seq, id)?;
    if seq.tracks[t].kind != TrackKind::Video {
        return Err(CommandError::WrongClipKind {
            clip: id.clone(),
            expected: "video or text".into(),
        });
    }
    clip(seq, id)
}

/// Premier id libre dans la pile du clip : `base`, puis `base2`, `base3`… (déterministe).
fn free_effect_id(clip: &Clip, base: &str) -> EffectId {
    let taken = |id: &str| clip.props.effects.iter().any(|e| e.id.0 == id);
    let mut n = 1;
    loop {
        let id = if n == 1 {
            base.to_owned()
        } else {
            format!("{base}{n}")
        };
        if !taken(&id) {
            return EffectId::new(id);
        }
        n += 1;
    }
}

fn effect_index(clip: &Clip, effect: &EffectId) -> Result<usize, CommandError> {
    clip.props
        .effects
        .iter()
        .position(|e| &e.id == effect)
        .ok_or_else(|| {
            CommandError::out_of_range("effect", format!("clip {} has no effect {effect}", clip.id))
        })
}

pub(crate) fn add_effect(project: &mut Project, c: &AddEffect) -> Result<(), CommandError> {
    at_least_one(&c.clips)?;
    let effect = new_effect(c.effect.clone(), c.kind, c.preset.as_deref(), None)
        .map_err(|problem| CommandError::out_of_range("preset", problem))?;
    let seq = active_mut(project)?;
    for id in &c.clips {
        let target = video_clip(seq, id)?;
        // Un nul (0.5) n'a pas de pixels : pas d'effet d'image (il peut porter un zoom d'impact).
        // Une caméra (0.6) non plus ; un calque d'effets, si : c'est son rôle.
        if target.is_null() || matches!(target.source, ClipSource::Camera) {
            return Err(CommandError::WrongClipKind {
                clip: id.clone(),
                expected: "video or text".into(),
            });
        }
        if target.props.effects.iter().any(|e| e.id == c.effect) {
            return Err(CommandError::DuplicateId {
                id: c.effect.0.clone(),
            });
        }
        if target.props.effects.len() >= MAX_EFFECTS_PER_CLIP {
            return Err(CommandError::out_of_range(
                "effects",
                format!("at most {MAX_EFFECTS_PER_CLIP} effects on a clip"),
            ));
        }
        let index = c.index.map_or(target.props.effects.len(), |i| {
            (i as usize).min(target.props.effects.len())
        });
        let effect = effect.clone();
        update_clip(seq, id, |clip| clip.props.effects.insert(index, effect))?;
    }
    Ok(())
}

pub(crate) fn remove_effect(project: &mut Project, c: &RemoveEffect) -> Result<(), CommandError> {
    at_least_one(&c.clips)?;
    let seq = active_mut(project)?;
    for id in &c.clips {
        let index = effect_index(clip(seq, id)?, &c.effect)?;
        update_clip(seq, id, |clip| {
            clip.props.effects.remove(index);
        })?;
    }
    Ok(())
}

pub(crate) fn set_effect(project: &mut Project, c: &SetEffect) -> Result<(), CommandError> {
    at_least_one(&c.clips)?;
    let seq = active_mut(project)?;
    for id in &c.clips {
        let target = clip(seq, id)?;
        let index = effect_index(target, &c.effect)?;
        let mut effect: ClipEffect = target.props.effects[index].clone();
        for (key, value) in &c.params {
            if let Some(problem) = value_problem(effect.kind, key, *value) {
                return Err(CommandError::out_of_range("params", problem));
            }
            effect
                .params
                .insert(key.clone(), Animatable::Static(*value));
        }
        for (key, value) in &c.options {
            if let Some(problem) = settable_option_problem(effect.kind, key, value) {
                return Err(CommandError::out_of_range("options", problem));
            }
            effect.options.insert(key.clone(), value.clone());
        }
        if let Some(enabled) = c.enabled {
            effect.enabled = enabled;
        }
        if let Some(seed) = c.seed {
            effect.seed = seed;
        }
        update_clip(seq, id, |clip| clip.props.effects[index] = effect)?;
    }
    Ok(())
}

pub(crate) fn move_effect(project: &mut Project, c: &MoveEffect) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let target = clip(seq, &c.clip)?;
    let from = effect_index(target, &c.effect)?;
    let to = (c.index as usize).min(target.props.effects.len() - 1);
    update_clip(seq, &c.clip, |clip| {
        let effect = clip.props.effects.remove(from);
        clip.props.effects.insert(to, effect);
    })
}

pub(crate) fn duplicate_effect(
    project: &mut Project,
    c: &DuplicateEffect,
) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let target = clip(seq, &c.clip)?;
    let index = effect_index(target, &c.effect)?;
    if target.props.effects.iter().any(|e| e.id == c.new_effect) {
        return Err(CommandError::DuplicateId {
            id: c.new_effect.0.clone(),
        });
    }
    if target.props.effects.len() >= MAX_EFFECTS_PER_CLIP {
        return Err(CommandError::out_of_range(
            "effects",
            format!("at most {MAX_EFFECTS_PER_CLIP} effects on a clip"),
        ));
    }
    let mut copy = target.props.effects[index].clone();
    copy.id = c.new_effect.clone();
    update_clip(seq, &c.clip, |clip| {
        clip.props.effects.insert(index + 1, copy)
    })
}

pub(crate) fn apply_effect_preset(
    project: &mut Project,
    c: &ApplyEffectPreset,
) -> Result<(), CommandError> {
    at_least_one(&c.clips)?;
    let seq = active_mut(project)?;
    for id in &c.clips {
        let target = clip(seq, id)?;
        let index = effect_index(target, &c.effect)?;
        let mut effect = target.props.effects[index].clone();
        apply_preset(&mut effect, &c.preset)
            .map_err(|problem| CommandError::out_of_range("preset", problem))?;
        update_clip(seq, id, |clip| clip.props.effects[index] = effect)?;
    }
    Ok(())
}

/// Zoom d'impact (FX-0) : un effet `PunchIn` dans la pile du clip, qui s'ajoute au rendu
/// par-dessus son cadre. L'échelle du clip et ses keyframes ne bougent jamais. Un nul ou une
/// caméra n'a pas de calque à zoomer : là, le zoom reste des keyframes d'échelle (la caméra
/// zoome tout ce qu'elle cadre, le nul ses enfants).
pub(crate) fn punch_in(project: &mut Project, c: &PunchIn) -> Result<(), CommandError> {
    let amount = c.amount.unwrap_or(4.0);
    let frames = c.frames.unwrap_or(6);
    let release = c.release.unwrap_or(12);
    if !(amount.is_finite() && (0.5..=100.0).contains(&amount)) {
        return Err(CommandError::out_of_range(
            "amount",
            "must be between 0.5 and 100 (%)",
        ));
    }
    if !(1..=240).contains(&frames) || release > 480 {
        return Err(CommandError::out_of_range(
            "frames / release",
            "frames from 1 to 240, release from 0 to 480",
        ));
    }
    let seq = active_mut(project)?;
    let fps = seq.fps;
    let target = video_clip(seq, &c.clip)?;
    let duration = target.duration;
    let frame = |n: u32| Flicks::from_frame(i64::from(n), fps);
    let start = c.at;
    let peak = start + frame(frames);
    if start < Flicks::ZERO || peak > duration {
        return Err(CommandError::out_of_range(
            "at",
            "the zoom must start and peak inside the clip",
        ));
    }
    if !(target.is_null() || matches!(target.source, ClipSource::Camera)) {
        let id = match &c.effect {
            Some(id) => id.clone(),
            None => free_effect_id(target, "punch"),
        };
        if target.props.effects.iter().any(|e| e.id == id) {
            return Err(CommandError::DuplicateId { id: id.0 });
        }
        if target.props.effects.len() >= MAX_EFFECTS_PER_CLIP {
            return Err(CommandError::out_of_range(
                "effects",
                format!("at most {MAX_EFFECTS_PER_CLIP} effects on a clip"),
            ));
        }
        let mut effect = new_effect(id, EffectKind::PunchIn, None, None)
            .map_err(|problem| CommandError::out_of_range("preset", problem))?;
        let offset = start.to_frame_nearest(fps) as f32;
        for (key, value) in [
            ("amount", amount),
            ("frames", frames as f32),
            ("release", release as f32),
            ("offset", offset),
        ] {
            if let Some(problem) = value_problem(EffectKind::PunchIn, key, value) {
                return Err(CommandError::out_of_range("at", problem));
            }
            effect
                .params
                .insert(key.to_owned(), Animatable::Static(value));
        }
        return update_clip(seq, &c.clip, |clip| clip.props.effects.push(effect));
    }
    let scale = &target.props.transform.scale;
    let base = scale.value_at(start);
    let zoomed = base * (1.0 + amount / 100.0);
    // Retour : la valeur d'origine à cet instant (l'animation qui suivait reprend), coupé à la fin du clip.
    let back = (release > 0).then(|| {
        let at = (peak + frame(release)).min(duration);
        (at, scale.value_at(at))
    });
    let easing = |e: Easing| Some(e);
    update_clip(seq, &c.clip, |clip| {
        let anim = &mut clip.props.transform.scale;
        // Les keyframes déjà posés pendant le zoom sont remplacés par lui.
        let end = back.map_or(peak, |(at, _)| at.max(peak));
        if let Animatable::Keyframed(keys) = anim {
            keys.retain(|k| k.time <= start || k.time >= end);
        }
        upsert_key(anim, start, base, easing(Easing::EaseOut), Easing::EaseOut);
        upsert_key(
            anim,
            peak,
            zoomed,
            easing(Easing::EaseInOut),
            Easing::EaseInOut,
        );
        if let Some((at, value)) = back
            && at > peak
        {
            upsert_key(
                anim,
                at,
                value,
                easing(Easing::EaseInOut),
                Easing::EaseInOut,
            );
        }
    })
}

/// Fichier `.cube` d'un effet `lut` (FX-3), sur un clip ou une piste. Seule la forme du chemin
/// est vérifiée ici (`lut::path_problem`) : l'app le lit plus tard par `persist::read_limited`.
pub(crate) fn set_effect_lut(project: &mut Project, c: &SetEffectLut) -> Result<(), CommandError> {
    if let Some(problem) = crate::lut::path_problem(&c.path) {
        return Err(CommandError::out_of_range("path", problem));
    }
    let set = |effect: &mut ClipEffect| -> Result<(), CommandError> {
        if effect.kind != EffectKind::Lut {
            return Err(CommandError::out_of_range(
                "effect",
                format!("effect {} is not a LUT", effect.id),
            ));
        }
        effect.options.insert("file".to_owned(), c.path.clone());
        Ok(())
    };
    let seq = active_mut(project)?;
    match (&c.clip, &c.track) {
        (Some(id), None) => {
            let target = clip(seq, id)?;
            let index = effect_index(target, &c.effect)?;
            let mut effect = target.props.effects[index].clone();
            set(&mut effect)?;
            update_clip(seq, id, |clip| clip.props.effects[index] = effect)
        }
        (None, Some(track)) => {
            let index = crate::apply::track_index(seq, track)?;
            let found = &mut seq.tracks[index];
            let effect = found
                .effects
                .iter_mut()
                .find(|e| e.id == c.effect)
                .ok_or_else(|| {
                    CommandError::out_of_range(
                        "effect",
                        format!("track {track} has no effect {}", c.effect),
                    )
                })?;
            set(effect)
        }
        _ => Err(CommandError::out_of_range(
            "clip / track",
            "give a clip or a track, not both",
        )),
    }
}
