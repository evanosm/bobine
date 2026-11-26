//! Commandes de V4 : fondus, transitions, vitesse constante, recadrage et incrustation.
//!
//! Mêmes règles que `apply.rs` : fonctions PURES, appelées par `apply_command`. Les
//! invariants (fondus qui tiennent dans le clip, transitions sur une coupe, matière du
//! média…) sont revérifiés en fin de transaction.

use crate::apply::{
    active_mut, clip, link_group, locate, neighbor, non_negative, shift_clips_from,
    shift_keyframes, snap, snap_floor, sort_tracks, update_clip,
};
use crate::command::*;
use crate::crop::validate_crop;
use crate::error::CommandError;
use crate::fades::{Fade, FadeCurve, clamp_fades};
use crate::ids::{ClipId, TransitionId};
use crate::model::*;
use crate::speed::{MAX_RATE, MIN_RATE, Speed, source_in_after_head_trim};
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
    let seq = active_mut(project)?;
    let original = media_clip(seq, id)?;
    let span = original.source_span();
    speed
        .validate()
        .map_err(|d| CommandError::out_of_range("speed", d))?;
    let one_frame = Flicks::from_frame(1, seq.fps);
    let mut duration = snap_floor(speed.local_for_offset(span), seq.fps).max(one_frame);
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
