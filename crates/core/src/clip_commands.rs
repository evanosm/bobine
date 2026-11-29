//! Commandes de V4 : fondus, transitions, vitesse constante, recadrage et incrustation.
//!
//! Mêmes règles que `apply.rs` : fonctions PURES, appelées par `apply_command`. Les
//! invariants (fondus qui tiennent dans le clip, transitions sur une coupe, matière du
//! média…) sont revérifiés en fin de transaction.

use crate::apply::{
    active_mut, clip, link_group, locate, neighbor, non_negative, open_gap, shift_clips_from,
    shift_keyframes, snap, snap_floor, sort_tracks, update_clip,
};
use crate::command::*;
use crate::crop::validate_crop;
use crate::error::CommandError;
use crate::fades::{Fade, FadeCurve, clamp_fades};
use crate::ids::{ClipId, TransitionId};
use crate::model::*;
use crate::speed::{MAX_RATE, MIN_RATE, Speed, SpeedSound, source_in_after_head_trim};
use crate::time::{Flicks, Rational};
use crate::transitions::{
    Transition, TransitionKind, allowed_on, default_duration, floor_to_frame, material_after,
    material_before, max_duration,
};

// ---------------------------------------------------------------------------------------
// Fondus
// ---------------------------------------------------------------------------------------

pub(crate) fn set_clip_fade(project: &mut Project, c: &SetClipFade) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let fps = seq.fps;
    for id in &c.clips {
        let (t, _) = locate(seq, id)?;
        let kind = seq.tracks[t].kind;
        let current = clip(seq, id)?.clone();
        let fade = |change: &Option<FadeChange>,
                    now: Option<Fade>|
         -> Result<Option<Fade>, CommandError> {
            let Some(change) = change else {
                return Ok(now); // bord omis : inchangé
            };
            let duration = snap(non_negative(change.duration, "duration")?, fps);
            if duration <= Flicks::ZERO {
                return Ok(None);
            }
            let curve = change
                .curve
                .or(now.map(|f| f.curve))
                .unwrap_or(FadeCurve::default_for(kind));
            Ok(Some(Fade { duration, curve }))
        };
        let fade_in = fade(&c.fade_in, current.props.fade_in)?;
        let fade_out = fade(&c.fade_out, current.props.fade_out)?;
        let total = fade_in.map_or(Flicks::ZERO, |f| f.duration)
            + fade_out.map_or(Flicks::ZERO, |f| f.duration);
        if total > current.duration {
            return Err(CommandError::out_of_range(
                "duration",
                format!("fade_in + fade_out must fit in clip {id} (its duration)"),
            ));
        }
        update_clip(seq, id, |clip| {
            clip.props.fade_in = fade_in;
            clip.props.fade_out = fade_out;
        })?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Transitions
// ---------------------------------------------------------------------------------------

pub(crate) fn add_transition(project: &mut Project, c: &AddTransition) -> Result<(), CommandError> {
    let fps = active_mut(project)?.fps;
    let wanted = snap(c.duration.unwrap_or_else(default_duration), fps);
    if wanted < Flicks::from_frame(1, fps) {
        return Err(CommandError::out_of_range(
            "duration",
            "must be at least one frame",
        ));
    }
    let transition = Transition {
        id: c.id.clone(),
        from: c.clip.clone(),
        to: c.clip.clone(), // remplacé par le voisin dans `place_transition`
        kind: c.kind,
        duration: wanted,
        direction: c.direction.unwrap_or_default(),
        easing: c.easing.unwrap_or(Easing::EaseInOut),
    };
    place_transition(project, transition, true)?;
    // La durée posée peut être plus courte que demandée (clip trop court) : le son l'imite.
    let wanted = find_transition(active_mut(project)?, &c.id)?.duration;

    // Le son lié qui se coupe au même endroit reçoit un fondu enchaîné (ids `<id>.a<n>`).
    if c.with_audio.unwrap_or(true) {
        let partners = audio_cuts(active_mut(project)?, &c.clip)?;
        for (n, from) in partners.into_iter().enumerate() {
            let audio = Transition {
                id: c.id.derive(format!("a{}", n + 1)),
                from: from.clone(),
                to: from,
                kind: TransitionKind::Crossfade,
                duration: wanted,
                direction: Default::default(),
                easing: Easing::Linear,
            };
            // Pas assez de matière pour le son : on raccourcit, sans faire échouer la vidéo.
            place_transition(project, audio, false)?;
        }
    }
    Ok(())
}

/// Clips audio liés à `clip` qui se terminent sur une coupe avec un clip audio lié au voisin
/// vidéo (la vidéo et son son coupés au même endroit).
fn audio_cuts(seq: &Sequence, video: &ClipId) -> Result<Vec<ClipId>, CommandError> {
    let (t, _) = locate(seq, video)?;
    if seq.tracks[t].kind != TrackKind::Video {
        return Ok(Vec::new());
    }
    let Some(next) = neighbor(seq, video, Edge::End)? else {
        return Ok(Vec::new());
    };
    let next_group = link_group(seq, &next)?;
    let mut result = Vec::new();
    for member in link_group(seq, video)? {
        if &member == video {
            continue;
        }
        if let Some(after) = neighbor(seq, &member, Edge::End)?
            && next_group.contains(&after)
        {
            result.push(member);
        }
    }
    Ok(result)
}

/// Plus petit multiple d'image supérieur ou égal à `t`.
fn ceil_to_frame(t: Flicks, fps: Rational) -> Flicks {
    let floor = floor_to_frame(t, fps);
    if floor < t {
        Flicks::from_frame(t.to_frame_floor(fps) + 1, fps)
    } else {
        floor
    }
}

/// Mode strict : une transition prend ses secondes DANS les clips quand la matière manque
/// au-delà des bords (comme CapCut ou iMovie). La fin de `from` et le début de `to` sont
/// rognés de la part manquante ; ces secondes deviennent la marge de la transition, puis `to`
/// et ce qui suit reculent de la même durée (même règle que la suppression qui referme le
/// trou : les pistes des clips concernés seulement). Les clips liés suivent. Si un clip est
/// trop court pour donner sa part, la durée de `transition` est réduite.
fn make_room(project: &mut Project, transition: &mut Transition) -> Result<(), CommandError> {
    let snapshot = project.clone();
    let seq = snapshot
        .active()
        .ok_or_else(|| CommandError::SequenceNotFound {
            sequence: snapshot.active_sequence.clone(),
        })?;
    let fps = seq.fps;
    let (t, _) = locate(seq, &transition.from)?;
    let to_id =
        neighbor(seq, &transition.from, Edge::End)?.ok_or_else(|| CommandError::NoNeighbor {
            clip: transition.from.clone(),
        })?;
    let from = clip(seq, &transition.from)?;
    let to = clip(seq, &to_id)?;
    let others = || {
        seq.tracks[t]
            .transitions
            .iter()
            .filter(|x| x.from != transition.from)
    };
    // Ce que les autres transitions prennent déjà de chaque clip.
    let from_taken = others()
        .filter(|x| x.to == from.id)
        .fold(Flicks::ZERO, |sum, x| sum + x.tail());
    let to_taken = others()
        .filter(|x| x.from == to.id)
        .fold(Flicks::ZERO, |sum, x| sum + x.lead());
    // Matière à prendre dans un clip pour une demi-transition `half` ; illimitée = rien.
    let missing = |half: Flicks, room: Option<Flicks>| match room {
        Some(room) => ceil_to_frame((half - room).max(Flicks::ZERO), fps),
        None => Flicks::ZERO,
    };
    let frame = Flicks::from_frame(1, fps);
    let after = material_after(&snapshot, from);
    let before = material_before(&snapshot, to);

    let mut duration = transition.duration;
    let (need_tail, need_lead) = loop {
        if duration < frame {
            return Err(CommandError::NotEnoughMaterial {
                clip: transition.from.clone(),
                available: Flicks::ZERO,
            });
        }
        let lead = Flicks(duration.0 / 2);
        let tail = duration - lead;
        let need_tail = missing(tail, after);
        let need_lead = missing(lead, before);
        // Chaque clip garde sa moitié de transition (au moins une image) après rognage.
        let from_fits = from.duration - need_tail - from_taken >= tail.max(frame);
        let to_fits = to.duration - need_lead - to_taken >= tail.max(frame);
        if from_fits && to_fits {
            break (need_tail, need_lead);
        }
        duration = duration - frame;
    };
    transition.duration = duration;
    if need_tail == Flicks::ZERO && need_lead == Flicks::ZERO {
        return Ok(());
    }

    let seq = active_mut(project)?;
    let cut = to.timeline_start;
    let from_group = link_group(seq, &from.id)?;
    let to_group = link_group(seq, &to.id)?;
    for id in &from_group {
        update_clip(seq, id, |c| {
            c.duration = c.duration - need_tail;
            clamp_fades(c);
        })?;
    }
    for id in &to_group {
        update_clip(seq, id, |c| {
            if !c.is_graphic() {
                c.source_in = source_in_after_head_trim(c, need_lead);
            }
            c.timeline_start = c.timeline_start + need_lead;
            c.duration = c.duration - need_lead;
            shift_keyframes(c, Flicks::ZERO - need_lead);
            clamp_fades(c);
        })?;
    }
    // Resserrer : sur les pistes de ces clips, tout ce qui commence à la coupe recule.
    let shift = need_tail + need_lead;
    let mut tracks: Vec<usize> = Vec::new();
    for id in from_group.iter().chain(to_group.iter()) {
        let (index, _) = locate(seq, id)?;
        if !tracks.contains(&index) {
            tracks.push(index);
        }
    }
    for index in tracks {
        if seq.tracks[index].locked {
            continue;
        }
        for c in seq.tracks[index].clips.iter_mut() {
            if c.timeline_start >= cut {
                c.timeline_start = c.timeline_start - shift;
            }
        }
    }
    Ok(())
}

/// Pose `transition` sur la coupe à la fin de `transition.from` (remplace celle qui y est).
/// `strict` : les clips donnent la matière qui manque (`make_room`) ; sinon (son lié) la durée
/// est réduite.
fn place_transition(
    project: &mut Project,
    mut transition: Transition,
    strict: bool,
) -> Result<(), CommandError> {
    if strict {
        make_room(project, &mut transition)?;
    }
    let snapshot = project.clone();
    let seq = snapshot
        .active()
        .ok_or_else(|| CommandError::SequenceNotFound {
            sequence: snapshot.active_sequence.clone(),
        })?;
    let (t, _) = locate(seq, &transition.from)?;
    let track = &seq.tracks[t];
    allowed_on(track.kind, transition.kind).map_err(|d| CommandError::out_of_range("kind", d))?;
    let to_id =
        neighbor(seq, &transition.from, Edge::End)?.ok_or_else(|| CommandError::NoNeighbor {
            clip: transition.from.clone(),
        })?;
    transition.to = to_id;
    let from = clip(seq, &transition.from)?;
    let to = clip(seq, &transition.to)?;

    // La transition déjà posée sur cette coupe est remplacée : on ne la compte pas.
    let mut others = track.clone();
    others.transitions.retain(|x| x.from != transition.from);
    let max = floor_to_frame(max_duration(&snapshot, &others, from, to, None), seq.fps);
    if transition.duration > max {
        if strict || max < Flicks::from_frame(1, seq.fps) {
            if !strict {
                return Ok(()); // son sans matière : la vidéo garde sa transition
            }
            return Err(CommandError::NotEnoughMaterial {
                clip: transition.from.clone(),
                available: max.max(Flicks::ZERO),
            });
        }
        transition.duration = max;
    }
    let seq = active_mut(project)?;
    if let Some(target) = seq.tracks.get_mut(t) {
        target.transitions.retain(|x| x.from != transition.from);
        target.transitions.push(transition);
    }
    Ok(())
}

pub(crate) fn remove_transition(
    project: &mut Project,
    c: &RemoveTransition,
) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    for id in &c.transitions {
        let found = seq
            .tracks
            .iter()
            .any(|t| t.transitions.iter().any(|x| &x.id == id));
        if !found {
            return Err(CommandError::TransitionNotFound {
                transition: id.clone(),
            });
        }
        let audio_prefix = format!("{}.a", id.0);
        for track in seq.tracks.iter_mut() {
            track
                .transitions
                .retain(|x| &x.id != id && !x.id.0.starts_with(&audio_prefix));
        }
    }
    Ok(())
}

pub(crate) fn set_transition_params(
    project: &mut Project,
    c: &SetTransitionParams,
) -> Result<(), CommandError> {
    let fps = active_mut(project)?.fps;
    let current = find_transition(active_mut(project)?, &c.transition)?;
    let mut changed = current.clone();
    if let Some(kind) = c.kind {
        changed.kind = kind;
    }
    if let Some(direction) = c.direction {
        changed.direction = direction;
    }
    if let Some(easing) = c.easing {
        changed.easing = easing;
    }
    if let Some(duration) = c.duration {
        changed.duration = snap(duration, fps);
        if changed.duration < Flicks::from_frame(1, fps) {
            return Err(CommandError::out_of_range(
                "duration",
                "must be at least one frame",
            ));
        }
    }
    place_transition(project, changed.clone(), true)?;
    // Les fondus enchaînés audio posés avec elle suivent la durée.
    if c.duration.is_some() {
        let prefix = format!("{}.a", c.transition.0);
        let audio: Vec<Transition> = active_mut(project)?
            .tracks
            .iter()
            .flat_map(|t| t.transitions.iter())
            .filter(|x| x.id.0.starts_with(&prefix))
            .cloned()
            .collect();
        for mut transition in audio {
            transition.duration = changed.duration;
            place_transition(project, transition, false)?;
        }
    }
    Ok(())
}

fn find_transition(seq: &Sequence, id: &TransitionId) -> Result<Transition, CommandError> {
    seq.tracks
        .iter()
        .flat_map(|t| t.transitions.iter())
        .find(|x| &x.id == id)
        .cloned()
        .ok_or_else(|| CommandError::TransitionNotFound {
            transition: id.clone(),
        })
}

// ---------------------------------------------------------------------------------------
// Vitesse
// ---------------------------------------------------------------------------------------

/// Une vitesse ne s'applique qu'aux clips de fichiers (pas aux textes ni aux formes).
fn media_clip(seq: &Sequence, id: &ClipId) -> Result<Clip, CommandError> {
    let found = clip(seq, id)?;
    if found.media().is_none() {
        return Err(CommandError::WrongClipKind {
            clip: id.clone(),
            expected: "media".into(),
        });
    }
    Ok(found.clone())
}

/// Média lisible depuis le début du clip, jusqu'à la fin du fichier. `None` : sans limite
/// (image fixe, média pas encore analysé).
fn media_room(project: &Project, clip: &Clip) -> Option<Flicks> {
    let info = project.asset(clip.media()?)?.info.as_ref()?;
    (info.kind != MediaKind::Image).then(|| clip.room_ahead(info.duration))
}

fn check_rate(rate: f32, what: &str) -> Result<(), CommandError> {
    if !rate.is_finite() || !(MIN_RATE - 1e-4..=MAX_RATE + 1e-4).contains(&rate) {
        return Err(CommandError::out_of_range(
            what,
            "speed must be between 0.1 (10 %) and 10 (1000 %)",
        ));
    }
    Ok(())
}

pub(crate) fn set_clip_speed(project: &mut Project, c: &SetClipSpeed) -> Result<(), CommandError> {
    check_rate(c.rate, "rate")?;
    for id in &c.clips {
        retime(project, id, c.ripple, Speed::Constant { rate: c.rate })?;
    }
    Ok(())
}

/// Change la vitesse d'un clip et de ses clips liés en gardant la même matière : nouvelle
/// durée = temps qu'il faut pour lire `span` à la nouvelle vitesse.
fn retime(
    project: &mut Project,
    id: &ClipId,
    ripple: bool,
    speed: Speed,
) -> Result<(), CommandError> {
    let original = moving_clip(active_mut(project)?, id)?;
    let room = media_room(project, &original);
    let seq = active_mut(project)?;
    let span = original.source_span();
    speed
        .validate()
        .map_err(|d| CommandError::out_of_range("speed", d))?;
    let one_frame = Flicks::from_frame(1, seq.fps);
    // L'image la plus proche de la durée exacte (0.5-C : l'arrondi vers le bas perdait une
    // image) ; une image de moins tant qu'elle lirait après la fin du média.
    let mut duration = snap(speed.local_for_offset(span), seq.fps).max(one_frame);
    while duration > one_frame && room.is_some_and(|room| speed.offset(duration) > room) {
        duration = snap_floor(duration - Flicks(1), seq.fps);
    }
    let group = link_group(seq, id)?;
    if !ripple && duration > original.duration {
        // Sans ripple, le clip s'arrête au clip suivant de chacune de ses pistes.
        for member in &group {
            let (t, i) = locate(seq, member)?;
            if let Some(next) = seq.tracks[t].clips.get(i + 1) {
                duration = duration.min(next.timeline_start - original.timeline_start);
            }
        }
    }
    for member in &group {
        update_clip(seq, member, |clip| {
            clip.props.speed = speed.clone();
            clip.duration = duration;
            clamp_fades(clip);
        })?;
    }
    if ripple && duration != original.duration {
        shift_clips_from(seq, original.end(), duration - original.duration, &group);
    }
    sort_tracks(seq);
    Ok(())
}

/// Pose une vitesse en gardant la durée du clip et de ses clips liés (0.6.5) : c'est la
/// matière lue qui change. Refusé si elle sort du média.
fn set_speed_keeping_duration(
    project: &mut Project,
    id: &ClipId,
    speed: Speed,
) -> Result<(), CommandError> {
    let original = moving_clip(active_mut(project)?, id)?;
    let room = media_room(project, &original);
    speed
        .validate()
        .map_err(|d| CommandError::out_of_range("speed", d))?;
    if room.is_some_and(|room| speed.offset(original.duration) > room) {
        return Err(CommandError::out_of_range(
            "speed",
            "at this speed the clip reads past the end of its media: shorten it or slow it down",
        ));
    }
    let seq = active_mut(project)?;
    for member in link_group(seq, id)? {
        update_clip(seq, &member, |clip| clip.props.speed = speed.clone())?;
    }
    Ok(())
}

/// Épingle une image sur un instant (0.6.5) : la courbe se refait autour, durée gardée.
pub(crate) fn pin_speed_frame(
    project: &mut Project,
    c: &PinSpeedFrame,
) -> Result<(), CommandError> {
    let original = moving_clip(active_mut(project)?, &c.clip)?;
    let inside = |t: Flicks| t >= Flicks::ZERO && t < original.duration;
    let (from, to) = (
        c.frame_at - original.timeline_start,
        c.to - original.timeline_start,
    );
    if !inside(from) {
        return Err(CommandError::out_of_range("frame_at", "inside the clip"));
    }
    if !inside(to) {
        return Err(CommandError::out_of_range("to", "inside the clip"));
    }
    let speed = &original.props.speed;
    let moving = speed.pins().contains(&from).then_some(from);
    let pinned = speed
        .pinned(original.duration, speed.offset(from), to, moving)
        .map_err(|d| CommandError::out_of_range("to", d))?;
    set_speed_keeping_duration(project, &c.clip, pinned)
}

/// Retire une épingle (0.6.5) : son point reste sur la courbe.
pub(crate) fn unpin_speed_frame(
    project: &mut Project,
    c: &UnpinSpeedFrame,
) -> Result<(), CommandError> {
    let original = moving_clip(active_mut(project)?, &c.clip)?;
    let at = c.at - original.timeline_start;
    let Speed::Curve { keyframes, pins } = &original.props.speed else {
        return Err(CommandError::out_of_range("at", "no pin at this instant"));
    };
    if !pins.contains(&at) {
        return Err(CommandError::out_of_range("at", "no pin at this instant"));
    }
    let speed = Speed::Curve {
        keyframes: keyframes.clone(),
        pins: pins.iter().copied().filter(|&p| p != at).collect(),
    };
    set_speed_keeping_duration(project, &c.clip, speed)
}

/// Étire un clip (0.6.5, « rate stretch ») : même matière, même forme de courbe, la vitesse
/// suit la nouvelle durée. Le début reste en place.
pub(crate) fn stretch_clip(project: &mut Project, c: &StretchClip) -> Result<(), CommandError> {
    let original = media_clip(active_mut(project)?, &c.clip)?;
    let room = media_room(project, &original);
    let seq = active_mut(project)?;
    if c.duration < Flicks::from_frame(1, seq.fps) {
        return Err(CommandError::out_of_range("duration", "at least one frame"));
    }
    let group = link_group(seq, &c.clip)?;
    let mut duration = c.duration;
    if !c.ripple && duration > original.duration {
        // Sans ripple, le clip s'arrête au clip suivant de chacune de ses pistes.
        for member in &group {
            let (t, i) = locate(seq, member)?;
            if let Some(next) = seq.tracks[t].clips.get(i + 1) {
                duration = duration.min(next.timeline_start - original.timeline_start);
            }
        }
    }
    let mut speed = original.props.speed.stretched(original.duration, duration);
    // Les vitesses arrondies au millionième peuvent lire quelques flicks de trop : on ralentit
    // d'autant, sans jamais sortir du média.
    for _ in 0..8 {
        let read = speed.offset(duration);
        match room {
            Some(room) if read > room && read > Flicks::ZERO => {
                speed = speed.rates_scaled(room.0 as f64 / read.0 as f64 * (1.0 - 1e-7));
            }
            _ => break,
        }
    }
    speed.validate().map_err(|_| {
        CommandError::out_of_range("duration", "the speed would leave 10 % to 1000 %")
    })?;
    if room.is_some_and(|room| speed.offset(duration) > room) {
        return Err(CommandError::out_of_range(
            "duration",
            "past the end of the media",
        ));
    }
    for member in &group {
        update_clip(seq, member, |clip| {
            clip.props.speed = speed.clone();
            clip.duration = duration;
            clamp_fades(clip);
        })?;
    }
    if c.ripple && duration != original.duration {
        shift_clips_from(seq, original.end(), duration - original.duration, &group);
    }
    sort_tracks(seq);
    Ok(())
}

/// Un clip de fichier qui bouge : un arrêt sur image n'a ni vitesse ni sens à changer.
fn moving_clip(seq: &Sequence, id: &ClipId) -> Result<Clip, CommandError> {
    let found = media_clip(seq, id)?;
    if found.props.speed == Speed::Freeze {
        return Err(CommandError::WrongClipKind {
            clip: id.clone(),
            expected: "moving (not a freeze frame)".into(),
        });
    }
    Ok(found)
}

/// Courbe de vitesse (E1) : un préréglage posé sur la matière du clip, ou des keyframes.
pub(crate) fn set_speed_curve(
    project: &mut Project,
    c: &SetSpeedCurve,
) -> Result<(), CommandError> {
    if c.clips.is_empty() {
        return Err(CommandError::out_of_range("clips", "at least one clip"));
    }
    if c.preset.is_some() == c.keyframes.is_some() {
        return Err(CommandError::out_of_range(
            "preset",
            "give either a preset or keyframes",
        ));
    }
    if let Some(keyframes) = &c.keyframes {
        Speed::Curve {
            keyframes: keyframes.clone(),
            pins: Vec::new(),
        }
        .validate()
        .map_err(|d| CommandError::out_of_range("keyframes", d))?;
    }
    let sound = c.sound.or(c.preset.map(|p| p.sound()));
    for id in &c.clips {
        let original = moving_clip(active_mut(project)?, id)?;
        let speed = match (c.preset, &c.keyframes) {
            (Some(preset), _) if c.keep_duration => {
                // La forme du préréglage étirée sur la durée du clip : même matière, même durée.
                let span = original.source_span();
                let curve = preset.curve(span);
                let natural = curve.local_for_offset(span);
                curve.stretched(natural, original.duration)
            }
            (Some(preset), _) => preset.curve(original.source_span()),
            (None, Some(keyframes)) => Speed::Curve {
                // Une épingle reste tant qu'un point est encore à son instant.
                pins: original
                    .props
                    .speed
                    .pins()
                    .iter()
                    .copied()
                    .filter(|p| keyframes.iter().any(|k| k.time == *p))
                    .collect(),
                keyframes: keyframes.clone(),
            },
            (None, None) => continue, // refusé plus haut
        };
        if c.keep_duration {
            set_speed_keeping_duration(project, id, speed)?;
        } else {
            retime(project, id, c.ripple, speed)?;
        }
        if let Some(sound) = sound {
            set_sound(active_mut(project)?, id, sound)?;
        }
    }
    Ok(())
}

pub(crate) fn set_speed_sound(
    project: &mut Project,
    c: &SetSpeedSound,
) -> Result<(), CommandError> {
    if c.clips.is_empty() {
        return Err(CommandError::out_of_range("clips", "at least one clip"));
    }
    let seq = active_mut(project)?;
    for id in &c.clips {
        media_clip(seq, id)?;
        set_sound(seq, id, c.sound)?;
    }
    Ok(())
}

/// Traitement du ralenti (0.6.5) : images répétées ou mélangées, sur chaque clip média visé
/// (le son n'en a pas l'usage : pas de propagation aux clips liés).
pub(crate) fn set_retime(project: &mut Project, c: &SetRetime) -> Result<(), CommandError> {
    if c.clips.is_empty() {
        return Err(CommandError::out_of_range("clips", "at least one clip"));
    }
    let seq = active_mut(project)?;
    for id in &c.clips {
        media_clip(seq, id)?;
        update_clip(seq, id, |clip| clip.props.retime = c.mode)?;
    }
    Ok(())
}

/// Le réglage du son pendant la vitesse, sur le clip et ses clips liés.
fn set_sound(seq: &mut Sequence, id: &ClipId, sound: SpeedSound) -> Result<(), CommandError> {
    for member in link_group(seq, id)? {
        update_clip(seq, &member, |clip| clip.props.speed_sound = sound)?;
    }
    Ok(())
}

/// Lecture inverse (E1) : même matière, lue de la fin vers le début. `source_in` devient la
/// fin de la matière (ou redevient son début).
pub(crate) fn reverse_clip(project: &mut Project, c: &ReverseClip) -> Result<(), CommandError> {
    if c.clips.is_empty() {
        return Err(CommandError::out_of_range("clips", "at least one clip"));
    }
    let seq = active_mut(project)?;
    for id in &c.clips {
        moving_clip(seq, id)?;
        for member in link_group(seq, id)? {
            update_clip(seq, &member, |clip| {
                if clip.props.reversed != c.reversed {
                    let (start, end) = clip.material_range();
                    clip.source_in = if c.reversed { end } else { start };
                    clip.props.reversed = c.reversed;
                }
            })?;
        }
    }
    Ok(())
}

/// Arrêt sur image (E1) : l'image montrée à `at` figée `duration`, insérée à `at` (tout ce
/// qui suit sur les pistes non verrouillées recule, le son s'arrête aussi).
pub(crate) fn freeze_frame(project: &mut Project, c: &FreezeFrame) -> Result<(), CommandError> {
    let audio_only = project
        .active()
        .and_then(|seq| clip(seq, &c.clip).ok())
        .and_then(|found| found.media())
        .and_then(|media| project.asset(media))
        .and_then(|asset| asset.info.as_ref())
        .is_some_and(|info| info.kind == MediaKind::Audio);
    let seq = active_mut(project)?;
    let original = moving_clip(seq, &c.clip)?;
    let (track, _) = locate(seq, &c.clip)?;
    if seq.tracks[track].kind != TrackKind::Video || audio_only {
        return Err(CommandError::WrongClipKind {
            clip: c.clip.clone(),
            expected: "video".into(),
        });
    }
    let at = snap(c.at, seq.fps);
    if at < original.timeline_start || at >= original.end() {
        return Err(CommandError::NotInsideClip {
            clip: c.clip.clone(),
            time: at,
        });
    }
    let default = Flicks(3 * crate::time::FLICKS_PER_SECOND);
    let duration = snap(c.duration.unwrap_or(default), seq.fps);
    if duration < Flicks::from_frame(1, seq.fps) {
        return Err(CommandError::out_of_range(
            "duration",
            "must be at least one frame",
        ));
    }
    let local = at - original.timeline_start;
    let mut still = original.clone();
    still.id = c.new_id.clone();
    still.link = None;
    still.timeline_start = at;
    still.source_in = original.source_time_at(local);
    still.duration = duration;
    // Ce qui reste animé (effets) repart de l'instant figé, comme la moitié droite d'une coupe.
    shift_keyframes(&mut still, Flicks::ZERO - local);
    // L'image figée garde l'apparence du clip à cet instant (valeurs fixes, sans fondu).
    let p = &original.props;
    let s = &mut still.props;
    s.opacity = Animatable::Static(p.opacity.value_at(local));
    s.volume_db = Animatable::Static(p.volume_db.value_at(local));
    s.transform.position = Animatable::Static(p.transform.position.value_at(local));
    s.transform.scale = Animatable::Static(p.transform.scale.value_at(local));
    s.transform.scale_xy = Animatable::Static(p.transform.scale_xy.value_at(local));
    s.transform.rotation = Animatable::Static(p.transform.rotation.value_at(local));
    s.fade_in = None;
    s.fade_out = None;
    s.speed = Speed::Freeze;
    s.reversed = false;
    s.speed_sound = SpeedSound::Follow;

    let mut created = 0;
    open_gap(seq, at, duration, &format!("{}.e", c.new_id), &mut created);
    if let Some(target) = seq.tracks.get_mut(track) {
        let index = target
            .clips
            .iter()
            .position(|x| x.timeline_start >= at)
            .unwrap_or(target.clips.len());
        target.clips.insert(index, still);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Recadrage et incrustation
// ---------------------------------------------------------------------------------------

pub(crate) fn set_crop(project: &mut Project, c: &SetCrop) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    for id in &c.clips {
        let mut crop = clip(seq, id)?.props.crop;
        c.crop.apply_to(&mut crop);
        validate_crop(&crop).map_err(|d| CommandError::out_of_range("crop", d))?;
        update_clip(seq, id, |clip| clip.props.crop = crop)?;
    }
    Ok(())
}

/// Nettoyage de la voix (réduction de bruit) : sur des clips de piste audio seulement.
pub(crate) fn set_clean_voice(
    project: &mut Project,
    c: &SetCleanVoice,
) -> Result<(), CommandError> {
    if c.clips.is_empty() {
        return Err(CommandError::out_of_range("clips", "at least one clip"));
    }
    if !(0.0..=1.0).contains(&c.amount) {
        return Err(CommandError::out_of_range(
            "amount",
            "must be between 0 and 1",
        ));
    }
    let seq = active_mut(project)?;
    for id in &c.clips {
        let (track, _) = locate(seq, id)?;
        if seq.tracks[track].kind != TrackKind::Audio {
            return Err(CommandError::WrongClipKind {
                clip: id.clone(),
                expected: "audio".into(),
            });
        }
        update_clip(seq, id, |clip| clip.props.clean_voice = c.amount)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Remplacer le média d'un clip (lot P5 des plugins : rendu de Scaline)
// ---------------------------------------------------------------------------------------

/// Le clip lit un autre média, à la même place : seuls `source` et `source_in` changent.
/// Le clip son lié garde l'original (le rendu n'a pas de son).
pub(crate) fn replace_clip_media(
    project: &mut Project,
    c: &ReplaceClipMedia,
) -> Result<(), CommandError> {
    let source_in = non_negative(c.source_in, "source_in")?;
    let asset = project
        .asset(&c.media)
        .ok_or_else(|| CommandError::MediaNotFound {
            media: c.media.clone(),
        })?;
    let info = asset
        .info
        .clone()
        .ok_or_else(|| CommandError::MediaNotReady {
            media: c.media.clone(),
        })?;
    if !info.has_video() {
        return Err(CommandError::out_of_range(
            "media",
            "the new media has no image",
        ));
    }
    let seq = active_mut(project)?;
    let (track, _) = locate(seq, &c.clip)?;
    let current = media_clip(seq, &c.clip)?;
    if seq.tracks[track].kind != TrackKind::Video {
        return Err(CommandError::WrongClipKind {
            clip: c.clip.clone(),
            expected: "video".into(),
        });
    }
    // Une image fixe n'a pas de durée ; sinon la matière lue doit tenir dans le nouveau média.
    if info.kind != MediaKind::Image && source_in + current.source_span() > info.duration {
        return Err(CommandError::BeyondMediaEnd {
            clip: c.clip.clone(),
        });
    }
    update_clip(seq, &c.clip, |clip| {
        clip.source = ClipSource::Media {
            id: c.media.clone(),
        };
        clip.source_in = source_in;
    })
}
