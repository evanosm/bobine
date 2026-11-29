//! « Coller les attributs » (0.6.4, UX-3, comme le Alt+V de Resolve) : recopie les effets, la
//! transformation ou les masques d'un clip sur d'autres, en une étape d'annulation.
//!
//! Ce qui est collé REMPLACE ce que la cible avait dans ce domaine (pile d'effets entière,
//! transformation entière, masques entiers). Les keyframes gardent leurs instants (relatifs au
//! début du clip) ; sur une cible plus courte, l'animation est coupée à sa fin par `split_at`
//! (même forme de courbe jusque-là). La vitesse ne passe pas par ici : l'app envoie les
//! commandes de vitesse existantes AVANT celle-ci dans la même transaction (elles changent la
//! durée, que cette commande lit ensuite).
//!
//! Réservée à l'app (`FORBIDDEN` de `crates/ai/src/commands.rs`) : le catalogue de Bob n'a pas
//! la place d'une ligne de plus.

use crate::animation::Lerp;
use crate::apply::{active_mut, clip, locate, update_clip};
use crate::error::CommandError;
use crate::ids::ClipId;
use crate::masks::{Mask, source_takes_masks};
use crate::model::{Animatable, ClipSource, TrackKind};
use crate::time::Flicks;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Copy attributes of `source` onto `clips` (the app's "Paste attributes"). Each chosen part
/// REPLACES the target's: `effects` (the whole stack), `transform` (position, scale, rotation,
/// opacity, crop, with keyframes), `masks`. Keyframes keep their times; on a shorter clip the
/// animation is cut at its end. Video tracks only. App only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct PasteAttributes {
    pub source: ClipId,
    pub clips: Vec<ClipId>,
    pub effects: bool,
    pub transform: bool,
    pub masks: bool,
}

pub(crate) fn paste_attributes(
    project: &mut crate::model::Project,
    c: &PasteAttributes,
) -> Result<(), CommandError> {
    if c.clips.is_empty() {
        return Err(CommandError::out_of_range("clips", "at least one clip"));
    }
    if !(c.effects || c.transform || c.masks) {
        return Err(CommandError::out_of_range(
            "attributes",
            "choose effects, transform or masks",
        ));
    }
    let seq = active_mut(project)?;
    // Copie de la source : on écrit ensuite dans la séquence (pas d'emprunt en même temps).
    let source = clip(seq, &c.source)?.props.clone();
    for id in &c.clips {
        if *id == c.source {
            continue; // la source collée sur elle-même ne change rien
        }
        let (t, _) = locate(seq, id)?;
        let target = clip(seq, id)?;
        if seq.tracks[t].kind != TrackKind::Video {
            return Err(CommandError::WrongClipKind {
                clip: id.clone(),
                expected: "a clip on a video track".into(),
            });
        }
        // Mêmes refus que `AddEffect` et `AddMask` : un nul ou une caméra n'a pas de pixels.
        let no_pixels = target.is_null() || matches!(target.source, ClipSource::Camera);
        if c.effects && no_pixels {
            return Err(CommandError::WrongClipKind {
                clip: id.clone(),
                expected: "video or text".into(),
            });
        }
        if c.masks && !source_takes_masks(&target.source) {
            return Err(CommandError::WrongClipKind {
                clip: id.clone(),
                expected: "a media, text, shape or effect layer clip".into(),
            });
        }
        let end = target.duration;
        update_clip(seq, id, |clip| {
            let p = &mut clip.props;
            if c.effects {
                p.effects = source.effects.clone();
                for effect in &mut p.effects {
                    for anim in effect.params.values_mut() {
                        *anim = fit(anim, end);
                    }
                }
            }
            if c.transform {
                p.transform = source.transform.clone();
                p.transform.position = fit(&source.transform.position, end);
                p.transform.scale = fit(&source.transform.scale, end);
                p.transform.scale_xy = fit(&source.transform.scale_xy, end);
                p.transform.rotation = fit(&source.transform.rotation, end);
                p.opacity = fit(&source.opacity, end);
                p.crop = source.crop;
            }
            if c.masks {
                p.masks = source.masks.iter().map(|m| fit_mask(m, end)).collect();
            }
        })?;
    }
    Ok(())
}

/// L'animation dans [0, `end`] : rien ne change si aucune keyframe ne dépasse la fin, sinon
/// elle est coupée à la fin (une keyframe posée à `end` garde la valeur de cet instant).
fn fit<T: Lerp>(anim: &Animatable<T>, end: Flicks) -> Animatable<T> {
    match anim {
        Animatable::Keyframed(keys) if keys.iter().any(|k| k.time > end) => anim.split_at(end).0,
        _ => anim.clone(),
    }
}

fn fit_mask(mask: &Mask, end: Flicks) -> Mask {
    let mut out = mask.clone();
    out.path = fit(&mask.path, end);
    out.feather = fit(&mask.feather, end);
    out.opacity = fit(&mask.opacity, end);
    out.expansion = fit(&mask.expansion, end);
    out
}
