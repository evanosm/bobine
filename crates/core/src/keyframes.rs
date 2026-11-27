//! Commandes de V5 : keyframes et easing (changer l'easing de plusieurs keyframes, les
//! déplacer, les étirer, les coller, les inverser, effacer une animation).
//!
//! Mêmes règles que `apply.rs` : fonctions PURES, appelées par `apply_command`. Les keyframes
//! d'une propriété restent triés, uniques et dans leur clip (revérifié par les invariants).

use crate::animation::{Lerp, easing_problem, reversed};
use crate::apply::{active_mut, check_prop_applies, clip, update_clip, upsert_key, validate_value};
use crate::command::*;
use crate::error::CommandError;
use crate::ids::ClipId;
use crate::model::*;
use crate::time::Flicks;

/// Easing d'une nouvelle keyframe (knowledge/12, V5) : Doux pour ce qui se voit, Linéaire pour
/// le volume (un fondu sonore easé s'entend comme un trou) et pour la révélation d'un texte
/// (une machine à écrire tape à vitesse régulière).
pub fn default_easing(prop: &PropPath) -> Easing {
    match prop {
        PropPath::VolumeDb | PropPath::TextReveal => Easing::Linear,
        _ => Easing::EaseInOut,
    }
}

/// Toutes les propriétés qu'on peut animer, dans l'ordre d'affichage.
pub const ANIMATABLE: [PropPath; 7] = [
    PropPath::Position,
    PropPath::Scale,
    PropPath::ScaleXy,
    PropPath::Rotation,
    PropPath::Opacity,
    PropPath::TextReveal,
    PropPath::VolumeDb,
];

/// Accès en écriture à l'animation d'une propriété, qu'elle porte des nombres ou des `Vec2`.
// `'a` : cette référence emprunte le clip, elle ne peut pas vivre plus longtemps que lui.
pub(crate) enum AnimMut<'a> {
    Number(&'a mut Animatable<f32>),
    Vec2(&'a mut Animatable<Vec2>),
    /// Un tracé de Bézier animé en entier (0.6, `PropPath::ShapePath`).
    Path(&'a mut Animatable<crate::path::BezierPath>),
}

pub(crate) fn anim_mut<'a>(clip: &'a mut Clip, prop: &PropPath) -> Option<AnimMut<'a>> {
    match prop {
        PropPath::VolumeDb => Some(AnimMut::Number(&mut clip.props.volume_db)),
        PropPath::Opacity => Some(AnimMut::Number(&mut clip.props.opacity)),
        PropPath::Scale => Some(AnimMut::Number(&mut clip.props.transform.scale)),
        PropPath::Rotation => Some(AnimMut::Number(&mut clip.props.transform.rotation)),
        PropPath::Position => Some(AnimMut::Vec2(&mut clip.props.transform.position)),
        PropPath::ScaleXy => Some(AnimMut::Vec2(&mut clip.props.transform.scale_xy)),
        PropPath::Anchor => None,
        PropPath::TextReveal => match &mut clip.source {
            ClipSource::Text(text) => Some(AnimMut::Number(&mut text.reveal)),
            _ => None,
        },
        // Paramètre d'un animateur de texte, décalage le long du tracé (0.3).
        PropPath::TextAnimator { animator, param } => match &mut clip.source {
            ClipSource::Text(text) => text
                .animators
                .iter_mut()
                .find(|a| &a.id == animator)?
                .anim_mut(param),
            _ => None,
        },
        PropPath::TextPathOffset => match &mut clip.source {
            ClipSource::Text(text) => Some(AnimMut::Number(&mut text.path.as_mut()?.offset)),
            _ => None,
        },
        // Paramètre d'un effet (0.5) : créé à sa valeur par défaut s'il manquait.
        PropPath::Effect { effect, param } => {
            let found = clip.props.effects.iter_mut().find(|e| &e.id == effect)?;
            if !found.kind.has_param(param) {
                return None;
            }
            let default = crate::clip_effects::param_at(found, param, Flicks::ZERO);
            let anim = found
                .params
                .entry(param.clone())
                .or_insert(Animatable::Static(default));
            Some(AnimMut::Number(anim))
        }
        // Paramètre d'un comportement (0.6), créé à sa valeur par défaut s'il manquait.
        PropPath::Behavior { behavior, param } => {
            crate::behaviors::anim_mut(clip, behavior, param).map(AnimMut::Number)
        }
        // Réglages et tracé d'un masque (0.6).
        PropPath::Mask { mask, param } => crate::masks::anim_mut(clip, mask, *param),
        // Propriétés d'une forme (0.6) : taille, rayons, tracé, contour, trim path.
        PropPath::ShapeSize
        | PropPath::CornerRadius
        | PropPath::ShapeRadius
        | PropPath::InnerRadius
        | PropPath::ShapePath
        | PropPath::StrokeWidth
        | PropPath::TrimStart
        | PropPath::TrimEnd
        | PropPath::TrimOffset => match &mut clip.source {
            ClipSource::Shape(shape) => crate::shapes::anim_mut(shape, prop),
            _ => None,
        },
        // Groupes (0.6-G) : écart, marges, rayon du fond.
        PropPath::LayoutGap | PropPath::LayoutPadding { .. } | PropPath::GroupCornerRadius => {
            match &mut clip.source {
                ClipSource::Group(group) => crate::groups::anim_mut(group, prop),
                _ => None,
            }
        }
    }
}

/// Les keyframes visés, regroupés par (clip, propriété), dans l'ordre où ils sont cités.
struct Group {
    clip: ClipId,
    prop: PropPath,
    times: Vec<Flicks>,
}

fn group(keys: &[KeyframeRef]) -> Result<Vec<Group>, CommandError> {
    if keys.is_empty() {
        return Err(CommandError::out_of_range("keys", "at least one keyframe"));
    }
    let mut groups: Vec<Group> = Vec::new();
    for key in keys {
        if key.prop == PropPath::Anchor {
            return Err(CommandError::NotAnimatable {
                prop: key.prop.clone(),
            });
        }
        match groups
            .iter_mut()
            .find(|g| g.clip == key.clip && g.prop == key.prop)
        {
            Some(g) if !g.times.contains(&key.time) => g.times.push(key.time),
            Some(_) => {} // cité deux fois : une seule fois suffit
            None => groups.push(Group {
                clip: key.clip.clone(),
                prop: key.prop.clone(),
                times: vec![key.time],
            }),
        }
    }
    Ok(groups)
}

/// Vérifie que chaque instant de `times` porte un keyframe.
fn check_exist<T>(anim: &Animatable<T>, g: &Group) -> Result<(), CommandError> {
    let keys: &[Keyframe<T>] = match anim {
        Animatable::Keyframed(keys) => keys,
        Animatable::Static(_) => &[],
    };
    for &time in &g.times {
        if !keys.iter().any(|k| k.time == time) {
            return Err(CommandError::KeyframeNotFound {
                clip: g.clip.clone(),
                prop: g.prop.clone(),
                time,
            });
        }
    }
    Ok(())
}

/// Applique `op` à l'animation de la propriété du groupe, quel que soit son type de valeur.
/// `op` reçoit les deux versions (nombres, vecteurs) : une seule est appelée.
fn on_group(
    seq: &mut Sequence,
    g: &Group,
    on_number: impl FnOnce(&mut Animatable<f32>, Flicks) -> Result<(), CommandError>,
    on_vec2: impl FnOnce(&mut Animatable<Vec2>, Flicks) -> Result<(), CommandError>,
    on_path: impl FnOnce(&mut Animatable<crate::path::BezierPath>, Flicks) -> Result<(), CommandError>,
) -> Result<(), CommandError> {
    check_prop_applies(seq, &g.clip, &g.prop)?;
    let mut result = Ok(());
    update_clip(seq, &g.clip, |clip| {
        let duration = clip.duration;
        result = match anim_mut(clip, &g.prop) {
            Some(AnimMut::Number(anim)) => on_number(anim, duration),
            Some(AnimMut::Vec2(anim)) => on_vec2(anim, duration),
            Some(AnimMut::Path(anim)) => on_path(anim, duration),
            None => Err(CommandError::NotAnimatable {
                prop: g.prop.clone(),
            }),
        };
    })?;
    result
}

// ---------------------------------------------------------------------------------------
// Easing
// ---------------------------------------------------------------------------------------

pub(crate) fn set_keyframe_easing(
    project: &mut Project,
    c: &SetKeyframeEasing,
) -> Result<(), CommandError> {
    if let Some(problem) = easing_problem(c.easing) {
        return Err(CommandError::out_of_range("easing", problem));
    }
    let seq = active_mut(project)?;
    for g in group(&c.keys)? {
        on_group(
            seq,
            &g,
            |anim, _| set_easing(anim, &g, c.easing),
            |anim, _| set_easing(anim, &g, c.easing),
            |anim, _| set_easing(anim, &g, c.easing),
        )?;
    }
    Ok(())
}

fn set_easing<T>(anim: &mut Animatable<T>, g: &Group, easing: Easing) -> Result<(), CommandError> {
    check_exist(anim, g)?;
    if let Animatable::Keyframed(keys) = anim {
        for key in keys.iter_mut().filter(|k| g.times.contains(&k.time)) {
            key.easing = easing;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Tangentes spatiales de la position (0.6)
// ---------------------------------------------------------------------------------------

/// Plus grande poignée acceptée, en pixels de séquence (bien au-delà de tout cadre 8K).
pub const MAX_TANGENT: f32 = 100_000.0;

/// Décrit pourquoi des tangentes sont invalides (`None` si elles sont valides).
pub fn tangents_problem(t: Tangents) -> Option<&'static str> {
    let values = [t.in_handle.x, t.in_handle.y, t.out_handle.x, t.out_handle.y];
    if !values.iter().all(|v| v.is_finite()) {
        Some("tangents must be finite numbers")
    } else if values.iter().any(|v| v.abs() > MAX_TANGENT) {
        Some("tangents must stay within 100000 px")
    } else {
        None
    }
}

/// Pose (ou retire, `None`) les tangentes de la keyframe de position à `time`. Des poignées
/// nulles valent une ligne droite : elles ne sont pas gardées.
pub(crate) fn set_keyframe_tangents(
    project: &mut Project,
    c: &SetKeyframeTangents,
) -> Result<(), CommandError> {
    if let Some(problem) = c.tangents.and_then(tangents_problem) {
        return Err(CommandError::out_of_range("tangents", problem));
    }
    let tangents = c.tangents.filter(|t| *t != Tangents::default());
    let seq = active_mut(project)?;
    check_prop_applies(seq, &c.clip, &PropPath::Position)?;
    let mut found = false;
    update_clip(seq, &c.clip, |clip| {
        if let Animatable::Keyframed(keys) = &mut clip.props.transform.position
            && let Some(key) = keys.iter_mut().find(|k| k.time == c.time)
        {
            key.tangents = tangents;
            found = true;
        }
    })?;
    if !found {
        return Err(CommandError::KeyframeNotFound {
            clip: c.clip.clone(),
            prop: PropPath::Position,
            time: c.time,
        });
    }
    Ok(())
}
// ---------------------------------------------------------------------------------------
// Déplacer, étirer, inverser : tous changent les instants d'une sélection
// ---------------------------------------------------------------------------------------

pub(crate) fn move_keyframes(project: &mut Project, c: &MoveKeyframes) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    for g in group(&c.keys)? {
        let map = |t: Flicks| t + c.delta;
        on_group(
            seq,
            &g,
            |anim, d| retime(anim, &g, map, d),
            |anim, d| retime(anim, &g, map, d),
            |anim, d| retime(anim, &g, map, d),
        )?;
    }
    Ok(())
}

pub(crate) fn scale_keyframes(
    project: &mut Project,
    c: &ScaleKeyframes,
) -> Result<(), CommandError> {
    if c.num == 0 || c.den == 0 {
        return Err(CommandError::out_of_range(
            "num / den",
            "the factor must be strictly positive",
        ));
    }
    let seq = active_mut(project)?;
    for g in group(&c.keys)? {
        let start = clip(seq, &g.clip)?.timeline_start;
        // Calcul en i128 : un instant en flicks multiplié par un numérateur dépasserait i64.
        let map = |t: Flicks| {
            let from_pivot = i128::from((start + t - c.pivot).0);
            let scaled = (from_pivot * i128::from(c.num) * 2 + i128::from(c.den))
                .div_euclid(i128::from(c.den) * 2); // arrondi au flick le plus proche
            c.pivot + Flicks(scaled as i64) - start
        };
        on_group(
            seq,
            &g,
            |anim, d| retime(anim, &g, map, d),
            |anim, d| retime(anim, &g, map, d),
            |anim, d| retime(anim, &g, map, d),
        )?;
    }
    Ok(())
}

pub(crate) fn reverse_keyframes(
    project: &mut Project,
    c: &ReverseKeyframes,
) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    for g in group(&c.keys)? {
        on_group(
            seq,
            &g,
            |anim, _| reverse(anim, &g),
            |anim, _| reverse(anim, &g),
            |anim, _| reverse(anim, &g),
        )?;
    }
    Ok(())
}

/// Cascade (0.6-A) : toutes les keyframes du n-ième clip cité (à partir de 0) avancent de
/// n × `step`. Un clip cité deux fois, ou une keyframe qui sortirait de son clip : refus.
pub(crate) fn stagger_keyframes(
    project: &mut Project,
    c: &StaggerKeyframes,
) -> Result<(), CommandError> {
    if c.clips.len() < 2 {
        return Err(CommandError::out_of_range("clips", "at least two clips"));
    }
    let seq = active_mut(project)?;
    for (index, id) in c.clips.iter().enumerate() {
        if c.clips[..index].contains(id) {
            return Err(CommandError::out_of_range(
                "clips",
                format!("clip {id} is listed twice"),
            ));
        }
        // `checked_mul` : `None` si le produit dépasse un i64 (pas de débordement silencieux).
        let delta = i64::try_from(index)
            .ok()
            .and_then(|n| c.step.0.checked_mul(n))
            .map(Flicks)
            .ok_or_else(|| CommandError::out_of_range("step", "too large"))?;
        let props = animatable_props(clip(seq, id)?);
        if delta == Flicks::ZERO {
            continue;
        }
        let mut result = Ok(());
        update_clip(seq, id, |clip| {
            let duration = clip.duration;
            for prop in &props {
                let shifted = match anim_mut(clip, prop) {
                    Some(AnimMut::Number(anim)) => shift_within(anim, delta, duration),
                    Some(AnimMut::Vec2(anim)) => shift_within(anim, delta, duration),
                    Some(AnimMut::Path(anim)) => shift_within(anim, delta, duration),
                    None => true,
                };
                if !shifted {
                    result = Err(CommandError::out_of_range(
                        "step",
                        format!("clip {}: keyframes must stay within the clip", clip.id),
                    ));
                    return;
                }
            }
        })?;
        result?;
    }
    Ok(())
}

/// Décale toutes les keyframes de `delta` si elles restent dans [0, `duration`] ; sinon ne
/// touche à rien et renvoie `false`.
fn shift_within<T>(anim: &mut Animatable<T>, delta: Flicks, duration: Flicks) -> bool {
    let Animatable::Keyframed(keys) = anim else {
        return true;
    };
    let fits = keys
        .iter()
        .all(|k| k.time + delta >= Flicks::ZERO && k.time + delta <= duration);
    if fits {
        for key in keys.iter_mut() {
            key.time = key.time + delta;
        }
    }
    fits
}

/// Change l'instant de chaque keyframe du groupe par `map`. Un keyframe déplacé remplace un
/// keyframe NON déplacé au même instant ; deux keyframes déplacés au même instant, ou hors du
/// clip, sont refusés.
fn retime<T: Clone>(
    anim: &mut Animatable<T>,
    g: &Group,
    map: impl Fn(Flicks) -> Flicks,
    duration: Flicks,
) -> Result<(), CommandError> {
    check_exist(anim, g)?;
    let Animatable::Keyframed(keys) = anim else {
        return Ok(());
    };
    let (mut moved, kept): (Vec<Keyframe<T>>, Vec<Keyframe<T>>) = keys
        .iter()
        .cloned()
        .partition(|k| g.times.contains(&k.time));
    for key in moved.iter_mut() {
        key.time = map(key.time);
        if key.time < Flicks::ZERO || key.time > duration {
            return Err(CommandError::out_of_range(
                "keyframes",
                format!("clip {}: keyframes must stay within the clip", g.clip),
            ));
        }
    }
    moved.sort_by_key(|k| k.time);
    if moved.windows(2).any(|pair| pair[0].time == pair[1].time) {
        return Err(CommandError::out_of_range(
            "keyframes",
            format!("clip {}: two keyframes would land on the same time", g.clip),
        ));
    }
    let mut next: Vec<Keyframe<T>> = kept
        .into_iter()
        .filter(|k| !moved.iter().any(|m| m.time == k.time))
        .collect();
    next.extend(moved);
    next.sort_by_key(|k| k.time);
    *keys = next;
    Ok(())
}

/// Miroir des keyframes du groupe entre le premier et le dernier d'entre eux. Le segment qui
/// allait de A à B va maintenant de B' à A' : son easing est porté par B' et joué à l'envers.
fn reverse<T: Clone>(anim: &mut Animatable<T>, g: &Group) -> Result<(), CommandError> {
    check_exist(anim, g)?;
    let Animatable::Keyframed(keys) = anim else {
        return Ok(());
    };
    let mut selected: Vec<Keyframe<T>> = keys
        .iter()
        .filter(|k| g.times.contains(&k.time))
        .cloned()
        .collect();
    let n = selected.len();
    if n < 2 {
        return Ok(()); // un seul keyframe : rien à inverser
    }
    // Easing des segments internes (du i-ème au suivant), et celui qui sort du dernier.
    let inner: Vec<Easing> = selected[..n - 1].iter().map(|k| k.easing).collect();
    let last_out = selected[n - 1].easing;
    let (first, last) = (selected[0].time, selected[n - 1].time);
    selected.reverse();
    for (j, key) in selected.iter_mut().enumerate() {
        key.time = first + last - key.time;
        key.easing = if j + 1 < n {
            reversed(inner[n - 2 - j])
        } else {
            last_out
        };
        // Le chemin se parcourt à l'envers : entrée et sortie des tangentes s'échangent.
        key.tangents = key.tangents.map(|t| Tangents {
            in_handle: t.out_handle,
            out_handle: t.in_handle,
        });
    }
    let times: Vec<Flicks> = selected.iter().map(|k| k.time).collect();
    // Les instants sont les mêmes qu'avant (miroir dans [first, last]) : on remplace seulement
    // les valeurs et les easings, sans toucher aux keyframes non sélectionnés hors de la plage.
    let mut next: Vec<Keyframe<T>> = keys
        .iter()
        .filter(|k| !g.times.contains(&k.time) && !times.contains(&k.time))
        .cloned()
        .collect();
    next.extend(selected);
    next.sort_by_key(|k| k.time);
    *keys = next;
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Coller, effacer
// ---------------------------------------------------------------------------------------

pub(crate) fn paste_keyframes(
    project: &mut Project,
    c: &PasteKeyframes,
) -> Result<(), CommandError> {
    if c.keys.is_empty() {
        return Err(CommandError::out_of_range("keys", "at least one keyframe"));
    }
    let seq = active_mut(project)?;
    let duration = clip(seq, &c.clip)?.duration;
    for key in &c.keys {
        if key.prop == PropPath::Anchor {
            return Err(CommandError::NotAnimatable {
                prop: key.prop.clone(),
            });
        }
        validate_value(&key.prop, key.value)?;
        check_prop_applies(seq, &c.clip, &key.prop)?;
        if let Some(problem) = easing_problem(key.easing) {
            return Err(CommandError::out_of_range("easing", problem));
        }
        let time = c.at + key.offset;
        if time < Flicks::ZERO || time > duration {
            return Err(CommandError::out_of_range(
                "at",
                format!(
                    "the pasted keyframes must fit in clip {} (they span past its end)",
                    c.clip
                ),
            ));
        }
        update_clip(seq, &c.clip, |clip| {
            let easing = Some(key.easing);
            match (anim_mut(clip, &key.prop), key.value) {
                (Some(AnimMut::Number(anim)), PropValue::Number(v)) => {
                    upsert_key(anim, time, v, easing, key.easing)
                }
                (Some(AnimMut::Vec2(anim)), PropValue::Vec2(v)) => {
                    upsert_key(anim, time, v, easing, key.easing)
                }
                _ => {} // types vérifiés par `validate_value`
            }
        })?;
    }
    Ok(())
}

pub(crate) fn clear_animation(
    project: &mut Project,
    c: &ClearAnimation,
) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let props: Vec<PropPath> = match &c.prop {
        Some(PropPath::Anchor) => {
            return Err(CommandError::NotAnimatable {
                prop: PropPath::Anchor,
            });
        }
        Some(prop) => {
            check_prop_applies(seq, &c.clip, prop)?;
            vec![prop.clone()]
        }
        None => animatable_props(clip(seq, &c.clip)?),
    };
    let at = c.at.unwrap_or(Flicks::ZERO);
    if at < Flicks::ZERO || at > clip(seq, &c.clip)?.duration {
        return Err(CommandError::out_of_range(
            "at",
            "must be between 0 and the clip duration",
        ));
    }
    update_clip(seq, &c.clip, |clip| {
        for prop in &props {
            match anim_mut(clip, prop) {
                Some(AnimMut::Number(anim)) => freeze(anim, at),
                Some(AnimMut::Vec2(anim)) => freeze(anim, at),
                Some(AnimMut::Path(anim)) => freeze(anim, at),
                None => {}
            }
        }
    })
}

/// Une propriété animée devient constante, à sa valeur à l'instant `at`.
fn freeze<T: Lerp>(anim: &mut Animatable<T>, at: Flicks) {
    if let Animatable::Keyframed(_) = anim {
        *anim = Animatable::Static(anim.value_at(at));
    }
}

/// Tous les easings d'un clip sont valides (invariant de fin de transaction).
pub(crate) fn easings_problem(clip: &Clip) -> Option<&'static str> {
    fn first<T>(anim: &Animatable<T>) -> Option<&'static str> {
        match anim {
            Animatable::Keyframed(keys) => keys.iter().find_map(|k| easing_problem(k.easing)),
            Animatable::Static(_) => None,
        }
    }
    let p = &clip.props;
    first(&p.volume_db)
        .or_else(|| first(&p.opacity))
        .or_else(|| first(&p.transform.position))
        .or_else(|| first(&p.transform.scale))
        .or_else(|| first(&p.transform.scale_xy))
        .or_else(|| first(&p.transform.rotation))
        .or_else(|| {
            p.effects
                .iter()
                .find_map(|e| e.params.values().find_map(first))
        })
        .or_else(|| match &clip.source {
            ClipSource::Text(text) => first(&text.reveal)
                .or_else(|| {
                    text.animators.iter().find_map(|a| {
                        a.number_anims()
                            .into_iter()
                            .find_map(first)
                            .or_else(|| first(&a.position))
                    })
                })
                .or_else(|| text.path.as_ref().and_then(|p| first(&p.offset))),
            ClipSource::Shape(shape) => shape.easing_problem(),
            ClipSource::Group(group) => group.easing_problem(),
            _ => None,
        })
}

/// L'animation d'une propriété en JSON (constante ou keyframes), `None` si le clip ne l'a pas.
/// Lecture seule, pour les requêtes de Bob et du MCP (0.6 : formes, comportements).
pub fn anim_json(clip: &Clip, prop: &PropPath) -> Option<serde_json::Value> {
    let mut copy = clip.clone();
    let value = match anim_mut(&mut copy, prop)? {
        AnimMut::Number(anim) => serde_json::to_value(&*anim),
        AnimMut::Vec2(anim) => serde_json::to_value(&*anim),
        AnimMut::Path(anim) => serde_json::to_value(&*anim),
    };
    value.ok()
}

/// Toutes les propriétés animables d'un clip : celles d'`ANIMATABLE` et chaque paramètre de
/// ses effets (V6).
pub fn animatable_props(clip: &Clip) -> Vec<PropPath> {
    let mut props = ANIMATABLE.to_vec();
    if let ClipSource::Text(text) = &clip.source {
        for animator in &text.animators {
            for param in animator.params() {
                props.push(PropPath::TextAnimator {
                    animator: animator.id.clone(),
                    param,
                });
            }
        }
        if text.path.is_some() {
            props.push(PropPath::TextPathOffset);
        }
    }
    for effect in &clip.props.effects {
        for param in effect.params.keys() {
            props.push(PropPath::Effect {
                effect: effect.id.clone(),
                param: param.clone(),
            });
        }
    }
    // Comportements et forme (0.6).
    for behavior in &clip.props.behaviors {
        for param in behavior.kind.param_keys() {
            props.push(PropPath::Behavior {
                behavior: behavior.id.clone(),
                param: param.to_owned(),
            });
        }
    }
    if let ClipSource::Shape(shape) = &clip.source {
        props.extend(crate::shapes::animatable_props(shape));
    }
    props.extend(crate::masks::animatable_props(clip));
    if let ClipSource::Group(group) = &clip.source {
        props.extend(crate::groups::animatable_props(group));
    }
    props
}
