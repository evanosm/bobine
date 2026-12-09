//! Application des commandes : `apply_transaction(état, transaction) -> nouvel état`.
//!
//! Fonction PURE : pas de disque, pas d'horloge, pas d'aléatoire. Même état + même
//! transaction = même résultat, sur n'importe quelle machine (knowledge/02, déterminisme).
//!
//! Répartition du travail :
//! - chaque commande valide SES paramètres (existence des objets, bornes, types) ;
//! - les règles globales (pas de chevauchement, pistes verrouillées, clips liés synchrones,
//!   ids uniques, bornes du média) sont vérifiées UNE fois en fin de transaction par
//!   `invariants::check`. Une transaction peut donc passer par des états intermédiaires
//!   invalides, tant que l'état final est valide.

use crate::animation::easing_problem;
use crate::caption_commands;
use crate::clip_commands;
use crate::command::*;
use crate::ducking;
use crate::error::CommandError;
use crate::fades::clamp_fades;
use crate::graphics::{TextSource, TextStyle, validate_text_style};
use crate::ids::{ClipId, LinkId, MarkerId, TrackId};
use crate::invariants;
use crate::keyframes::{self, AnimMut, anim_mut, default_easing};
use crate::model::*;
use crate::sequences;
use crate::speed::{source_in_after_head_trim, trim_room};
use crate::time::{Flicks, Rational};
use crate::transitions;

/// Résultat d'une transaction réussie : le nouvel état et les tâches de fond à lancer.
#[derive(Debug, Clone)]
pub struct Applied {
    pub project: Project,
    pub effects: Vec<SideEffect>,
}

/// Applique toutes les commandes, ou aucune. `project` n'est jamais modifié : on travaille
/// sur une copie (quasi gratuite grâce aux collections persistantes `imbl`).
pub fn apply_transaction(project: &Project, tx: &Transaction) -> Result<Applied, CommandError> {
    if tx.commands.is_empty() {
        return Err(CommandError::EmptyTransaction);
    }
    let mut next = project.clone();
    let mut effects = Vec::new();
    for command in &tx.commands {
        apply_command(&mut next, command, &mut effects)?;
    }
    // Sous-titres (0.6.3) : les mots sortis de leur clip quittent le texte (AVANT les
    // transitions et les marqueurs, qui suivent un clip retiré).
    crate::captions::normalize(&mut next);
    // Transitions dont la coupe a disparu ou trop longues après un rognage (V4).
    transitions::normalize(&mut next);
    // Marqueurs de clip qui suivent leur clip, marqueurs dont la piste ou le clip a disparu.
    crate::markers::normalize(project, &mut next);
    // Groupes (0.6-G) : les enfants d'un groupe rangé supprimé gardent leur place ; la durée
    // d'un groupe suit ses enfants. AVANT la parenté, qui détache ensuite les orphelins.
    crate::groups::normalize(project, &mut next);
    // Enfants d'un parent disparu : ils gardent leur image (0.5).
    crate::parenting::normalize(project, &mut next);
    // Masques qui suivaient un clip disparu : ils gardent leur place.
    crate::masks::normalize(project, &mut next);
    invariants::check(project, &next)?;
    Ok(Applied {
        project: next,
        effects,
    })
}

fn apply_command(
    project: &mut Project,
    command: &Command,
    effects: &mut Vec<SideEffect>,
) -> Result<(), CommandError> {
    match command {
        Command::ImportMedia(c) => import_media(project, c, effects),
        Command::SetMediaInfo(c) => set_media_info(project, c),
        Command::AddClip(c) => add_clip(project, c),
        Command::DuplicateClip(c) => duplicate_clip(project, c),
        Command::PasteClips(c) => paste_clips(project, c),
        Command::MoveClip(c) => move_clip(project, c),
        Command::TrimClip(c) => trim_clip(project, c),
        Command::RollEdit(c) => roll_edit(project, c),
        Command::SlipClip(c) => slip_clip(project, c),
        Command::SlideClip(c) => slide_clip(project, c),
        Command::SplitClip(c) => split_clip(project, c),
        Command::DeleteClips(c) => delete_clips(project, c),
        Command::RippleDeleteRange(c) => {
            remove_range_command(project, &c.tracks, c.start, c.end, &c.id_prefix, true)
        }
        Command::LiftRange(c) => {
            remove_range_command(project, &c.tracks, c.start, c.end, &c.id_prefix, false)
        }
        Command::SetClipEnabled(c) => set_clip_enabled(project, c),
        Command::SetBlendMode(c) => set_blend_mode(project, c),
        Command::SetClipProp(c) => set_clip_prop(project, c),
        Command::SetKeyframe(c) => set_keyframe(project, c),
        Command::RemoveKeyframe(c) => remove_keyframe(project, c),
        Command::SetKeyframeEasing(c) => keyframes::set_keyframe_easing(project, c),
        Command::SetKeyframeTangents(c) => keyframes::set_keyframe_tangents(project, c),
        Command::MoveKeyframes(c) => keyframes::move_keyframes(project, c),
        Command::ScaleKeyframes(c) => keyframes::scale_keyframes(project, c),
        Command::PasteKeyframes(c) => keyframes::paste_keyframes(project, c),
        Command::ReverseKeyframes(c) => keyframes::reverse_keyframes(project, c),
        Command::StaggerKeyframes(c) => keyframes::stagger_keyframes(project, c),
        Command::ClearAnimation(c) => keyframes::clear_animation(project, c),
        Command::AddTrack(c) => add_track(project, c),
        Command::RemoveTrack(c) => remove_track(project, c),
        Command::SetTrackState(c) => set_track_state(project, c),
        Command::SetSequenceSettings(c) => sequences::set_sequence_settings(project, c),
        Command::CreateSequence(c) => sequences::create_sequence(project, c),
        Command::RenameSequence(c) => sequences::rename_sequence(project, c),
        Command::DuplicateSequence(c) => sequences::duplicate_sequence(project, c),
        Command::SetActiveSequence(c) => sequences::set_active_sequence(project, c),
        Command::DeleteSequence(c) => sequences::delete_sequence(project, c),
        Command::SetMediaRange(c) => sequences::set_media_range(project, c),
        Command::RemoveMediaRange(c) => sequences::remove_media_range(project, c),
        Command::RemoveMedia(c) => remove_media(project, c),
        Command::RelinkMedia(c) => relink_media(project, c, effects),
        Command::LinkClips(c) => link_clips(project, c),
        Command::UnlinkClips(c) => unlink_clips(project, c),
        Command::AddMarker(c) => add_marker(project, c),
        Command::UpdateMarker(c) => update_marker(project, c),
        Command::RemoveMarker(c) => remove_marker(project, c),
        Command::AddTextClip(c) => add_text_clip(project, c),
        Command::SetTextContent(c) => set_text_content(project, c),
        Command::SetTextStyle(c) => set_text_style(project, c),
        Command::SetTextAnimators(c) => crate::text_animators::set_text_animators(project, c),
        Command::SetTextPath(c) => crate::text_animators::set_text_path(project, c),
        Command::AddCaptions(c) => crate::caption_commands::add_captions(project, c),
        Command::SplitCaption(c) => crate::caption_commands::split_caption(project, c),
        Command::MergeCaptions(c) => crate::caption_commands::merge_captions(project, c),
        Command::ShiftCaptions(c) => crate::caption_commands::shift_captions(project, c),
        Command::SetCaptionStyle(c) => crate::caption_commands::set_caption_style(project, c),
        Command::SetClipFade(c) => clip_commands::set_clip_fade(project, c),
        Command::AddTransition(c) => clip_commands::add_transition(project, c),
        Command::RemoveTransition(c) => clip_commands::remove_transition(project, c),
        Command::SetTransitionParams(c) => clip_commands::set_transition_params(project, c),
        Command::SetClipSpeed(c) => clip_commands::set_clip_speed(project, c),
        Command::SetCrop(c) => clip_commands::set_crop(project, c),
        Command::SetCleanVoice(c) => clip_commands::set_clean_voice(project, c),
        Command::ReplaceClipMedia(c) => clip_commands::replace_clip_media(project, c),
        Command::AddNull(c) => crate::parenting::add_null(project, c),
        Command::SetParent(c) => crate::parenting::set_parent(project, c),
        Command::ClearParent(c) => crate::parenting::clear_parent(project, c),
        Command::AddEffect(c) => crate::effect_commands::add_effect(project, c),
        Command::RemoveEffect(c) => crate::effect_commands::remove_effect(project, c),
        Command::SetEffect(c) => crate::effect_commands::set_effect(project, c),
        Command::MoveEffect(c) => crate::effect_commands::move_effect(project, c),
        Command::DuplicateEffect(c) => crate::effect_commands::duplicate_effect(project, c),
        Command::ApplyEffectPreset(c) => crate::effect_commands::apply_effect_preset(project, c),
        Command::PunchIn(c) => crate::effect_commands::punch_in(project, c),
        Command::SetEffectLut(c) => crate::effect_commands::set_effect_lut(project, c),
        Command::SetSpeedCurve(c) => clip_commands::set_speed_curve(project, c),
        Command::SetSpeedSound(c) => clip_commands::set_speed_sound(project, c),
        Command::SetRetime(c) => clip_commands::set_retime(project, c),
        Command::FreezeFrame(c) => clip_commands::freeze_frame(project, c),
        Command::PinSpeedFrame(c) => clip_commands::pin_speed_frame(project, c),
        Command::UnpinSpeedFrame(c) => clip_commands::unpin_speed_frame(project, c),
        Command::StretchClip(c) => clip_commands::stretch_clip(project, c),
        Command::ReverseClip(c) => clip_commands::reverse_clip(project, c),
        Command::AddShape(c) => crate::shapes::add_shape(project, c),
        Command::SetShape(c) => crate::shapes::set_shape(project, c),
        Command::SetShapePath(c) => crate::shapes::set_shape_path(project, c),
        Command::AddBehavior(c) => crate::behaviors::add_behavior(project, c),
        Command::RemoveBehavior(c) => crate::behaviors::remove_behavior(project, c),
        Command::SetBehavior(c) => crate::behaviors::set_behavior(project, c),
        Command::AddCamera(c) => crate::camera::add_camera(project, c),
        Command::SetCameraLink(c) => crate::camera::set_camera_link(project, c),
        Command::AddAdjustmentLayer(c) => crate::layer_effects::add_adjustment_layer(project, c),
        Command::AddTrackEffect(c) => crate::layer_effects::add_track_effect(project, c),
        Command::RemoveTrackEffect(c) => crate::layer_effects::remove_track_effect(project, c),
        Command::SetTrackEffect(c) => crate::layer_effects::set_track_effect(project, c),
        Command::MoveTrackEffect(c) => crate::layer_effects::move_track_effect(project, c),
        Command::SetMediaVector(c) => crate::svg::set_media_vector(project, c),
        Command::AddGroup(c) => crate::groups::add_group(project, c),
        Command::SetAutoLayout(c) => crate::groups::set_auto_layout(project, c),
        Command::SetGroupBackground(c) => crate::groups::set_group_background(project, c),
        Command::SetLayoutItem(c) => crate::groups::set_layout_item(project, c),
        Command::ReorderLayoutItem(c) => crate::groups::reorder_layout_item(project, c),
        Command::Ungroup(c) => crate::groups::ungroup(project, c),
        Command::SetSvgLayer(c) => crate::svg::set_svg_layer(project, c),
        Command::SetMediaComposition(c) => crate::composition::set_media_composition(project, c),
        Command::SetCompositionValues(c) => crate::composition::set_composition_values(project, c),
        Command::AddMask(c) => crate::masks::add_mask(project, c),
        Command::RemoveMask(c) => crate::masks::remove_mask(project, c),
        Command::SetMask(c) => crate::masks::set_mask(project, c),
        Command::SetMaskPath(c) => crate::masks::set_mask_path(project, c),
        Command::SetMaskParent(c) => crate::masks::set_mask_parent(project, c),
        Command::PasteAttributes(c) => crate::paste_attributes::paste_attributes(project, c),
        Command::ImportFonts(c) => {
            for path in &c.paths {
                if path.trim().is_empty() {
                    return Err(CommandError::out_of_range("paths", "must not be empty"));
                }
                if !project.fonts.contains(path) {
                    project.fonts.push(path.clone());
                }
            }
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------------------
// Médias
// ---------------------------------------------------------------------------------------

fn import_media(
    project: &mut Project,
    c: &ImportMedia,
    effects: &mut Vec<SideEffect>,
) -> Result<(), CommandError> {
    for asset in &c.assets {
        if project.asset(&asset.id).is_some() {
            return Err(CommandError::DuplicateId {
                id: asset.id.0.clone(),
            });
        }
        project.media.push_back(MediaAsset {
            id: asset.id.clone(),
            path: asset.path.clone(),
            fingerprint: asset.fingerprint.clone(),
            info: None,
            ranges: Vec::new(),
            vector: None,
            composition: None,
        });
        effects.push(SideEffect::ProbeMedia {
            media: asset.id.clone(),
            path: asset.path.clone(),
        });
    }
    Ok(())
}

fn remove_media(project: &mut Project, c: &RemoveMedia) -> Result<(), CommandError> {
    if project.asset(&c.media).is_none() {
        return Err(CommandError::MediaNotFound {
            media: c.media.clone(),
        });
    }
    // Un clip qui perdrait son média ne se lirait plus : on refuse plutôt que de le supprimer.
    let used = project.sequences.iter().any(|seq| {
        seq.tracks.iter().any(|track| {
            track
                .clips
                .iter()
                .any(|clip| clip.media() == Some(&c.media))
        })
    });
    if used {
        return Err(CommandError::out_of_range(
            "media",
            "still used by a clip; remove the clips first",
        ));
    }
    project.media.retain(|m| m.id != c.media);
    Ok(())
}

fn relink_media(
    project: &mut Project,
    c: &RelinkMedia,
    effects: &mut Vec<SideEffect>,
) -> Result<(), CommandError> {
    let asset = project
        .media
        .iter_mut()
        .find(|m| m.id == c.media)
        .ok_or_else(|| CommandError::MediaNotFound {
            media: c.media.clone(),
        })?;
    asset.path = c.path.clone();
    asset.fingerprint = c.fingerprint.clone();
    // `None` : le probe repart (sinon `run_effects` croit le média déjà analysé).
    asset.info = None;
    effects.push(SideEffect::ProbeMedia {
        media: c.media.clone(),
        path: c.path.clone(),
    });
    Ok(())
}

fn set_media_info(project: &mut Project, c: &SetMediaInfo) -> Result<(), CommandError> {
    let asset = project
        .media
        .iter_mut()
        .find(|m| m.id == c.media)
        .ok_or_else(|| CommandError::MediaNotFound {
            media: c.media.clone(),
        })?;
    // Une cadence nulle ferait diviser par zéro dès que la séquence la reprend.
    if c.info.fps.num == 0 || c.info.fps.den == 0 {
        return Err(CommandError::out_of_range("fps", "must be > 0"));
    }
    asset.info = Some(c.info.clone());
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Clips
// ---------------------------------------------------------------------------------------

fn add_clip(project: &mut Project, c: &AddClip) -> Result<(), CommandError> {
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
    // Un SVG (0.6-D) n'a pas de taille en pixels à lui : il ne règle pas la séquence.
    let vector = asset.vector.is_some();
    let still_image_duration = project.settings.still_image_duration;
    let seq = active_mut(project)?;

    let track_index = track_index(seq, &c.track)?;
    let expected_kind = if info.has_video() {
        TrackKind::Video
    } else {
        TrackKind::Audio
    };
    if seq.tracks[track_index].kind != expected_kind {
        return Err(CommandError::WrongTrackKind {
            track: c.track.clone(),
        });
    }

    // Réglage par défaut : la séquence vide prend la résolution et la cadence du premier
    // clip vidéo (knowledge/02).
    let sequence_is_empty = seq.tracks.iter().all(|t| t.clips.is_empty());
    if seq.auto_settings && sequence_is_empty && info.has_video() && !vector {
        // Un panorama de 20 000 px ne fait pas une séquence de 20 000 px : taille gardée.
        if (1..=MAX_SEQUENCE_SIDE).contains(&info.width)
            && (1..=MAX_SEQUENCE_SIDE).contains(&info.height)
        {
            seq.width = info.width;
            seq.height = info.height;
        }
        if info.kind == MediaKind::Video {
            seq.fps = info.fps;
        }
    }

    let at = snap(non_negative(c.at, "at")?, seq.fps);
    let source_in = non_negative(c.source_in.unwrap_or(Flicks::ZERO), "source_in")?;
    let wanted = match (c.duration, info.kind) {
        (Some(d), _) => d,
        (None, MediaKind::Image) => still_image_duration,
        (None, _) => info.duration - source_in,
    };
    // Une durée en frames entières de la séquence, arrondie vers le bas pour ne jamais
    // dépasser la fin du média.
    let duration = snap_floor(wanted, seq.fps);
    if duration <= Flicks::ZERO {
        return Err(CommandError::out_of_range(
            "duration",
            "must be at least one frame",
        ));
    }

    let audio_streams = if info.kind == MediaKind::Video {
        info.audio_streams
    } else {
        0
    };
    let link = (audio_streams > 0).then(|| LinkId::new(c.id.0.clone()));
    let mode = c.mode.unwrap_or_default();
    let end = at + duration;
    // Les clips coupés par une insertion ou un écrasement reçoivent des ids `<id>.e.<n>`.
    let prefix = format!("{}.e", c.id);
    let mut created = 0;
    if mode == EditMode::Insert {
        open_gap(seq, at, duration, &prefix, &mut created);
    }

    // Un clip audio lié par piste audio de la source (knowledge/03, « Plusieurs pistes
    // audio ») : sur la première piste audio libre sur cette plage, ou, en écrasement, sur
    // les premières pistes audio non verrouillées (leur contenu sera remplacé).
    let mut audio_targets: Vec<usize> = Vec::new();
    for _ in 0..audio_streams {
        let target = seq.tracks.iter().enumerate().position(|(i, t)| {
            t.kind == TrackKind::Audio
                && !t.locked
                && !audio_targets.contains(&i)
                && (mode == EditMode::Overwrite || range_is_free(t, at, end))
        });
        let Some(target) = target else {
            return Err(CommandError::NoFreeAudioTrack { clip: c.id.clone() });
        };
        audio_targets.push(target);
    }
    if mode == EditMode::Overwrite {
        let mut tracks = audio_targets.clone();
        tracks.push(track_index);
        lift(seq, &tracks, at, end, &prefix, &mut created)?;
    }

    for (n, target) in (1..=audio_streams).zip(audio_targets) {
        let audio = new_clip(
            c.id.derive(format!("a{n}")),
            &c.media,
            link.clone(),
            at,
            source_in,
            duration,
            n - 1, // piste audio n de la source = flux audio d'index n - 1
        );
        insert_clip(seq, target, audio);
    }
    let mut main = new_clip(c.id.clone(), &c.media, link, at, source_in, duration, 0);
    // Hotfix 0.6.5 : un clip importé garde sa taille en pixels (ni agrandi ni réduit pour
    // remplir le cadre). Le rendu ajuste au cadre à l'échelle 1 : on compense cet ajustement.
    if info.has_video() && !vector {
        let fit = sequences::fit_scale((seq.width, seq.height), (info.width, info.height));
        main.props.transform.scale = Animatable::Static(1.0 / fit);
    }
    insert_clip(seq, track_index, main);
    Ok(())
}

/// Copie un clip et ses clips liés (propriétés et keyframes compris).
fn duplicate_clip(project: &mut Project, c: &DuplicateClip) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let original = clip(seq, &c.clip)?.clone();
    let mut group: Vec<(usize, Clip)> = Vec::new();
    for id in link_group(seq, &c.clip)? {
        let (mut track, _) = locate(seq, &id)?;
        if id == c.clip
            && let Some(target) = &c.track
        {
            let to = track_index(seq, target)?;
            if seq.tracks[to].kind != seq.tracks[track].kind {
                return Err(CommandError::WrongTrackKind {
                    track: target.clone(),
                });
            }
            track = to;
        }
        // Le clip visé d'abord : il reçoit `new_id`, ses clips liés `<new_id>.2`, `.3`…
        let copy = clip(seq, &id)?.clone();
        if id == c.clip {
            group.insert(0, (track, copy));
        } else {
            group.push((track, copy));
        }
    }
    place_copies(seq, group, &original, &c.new_id, c.at, c.mode)
}

/// Couper-coller (audit timeline-5) : les copies viennent de l'instantané pris à la copie.
fn paste_clips(project: &mut Project, c: &PasteClips) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let Some(first) = c.clips.first() else {
        return Ok(());
    };
    let original = first.clip.clone();
    let mut group: Vec<(usize, Clip)> = Vec::new();
    for pasted in &c.clips {
        group.push((track_index(seq, &pasted.track)?, pasted.clip.clone()));
    }
    place_copies(seq, group, &original, &c.new_id, c.at, c.mode)
}

/// Pose un groupe de clips liés (le premier = `original`) à `at` : ids dérivés de `new_id`,
/// lien neuf, place faite selon `mode`. Commun à `DuplicateClip` et `PasteClips`.
fn place_copies(
    seq: &mut Sequence,
    group: Vec<(usize, Clip)>,
    original: &Clip,
    new_id: &ClipId,
    at: Flicks,
    mode: Option<EditMode>,
) -> Result<(), CommandError> {
    let at = snap(non_negative(at, "at")?, seq.fps);
    let delta = at - original.timeline_start;
    let new_link = original
        .link
        .as_ref()
        .map(|_| LinkId::new(new_id.0.clone()));

    // (piste, copie) pour chaque membre du groupe, ids comme pour `SplitClip`.
    let mut copies: Vec<(usize, Clip)> = Vec::new();
    let mut renamed: Vec<(ClipId, ClipId)> = Vec::new();
    for (index, (track, mut copy)) in group.into_iter().enumerate() {
        let id = if index == 0 {
            new_id.clone()
        } else {
            new_id.derive(index as u32 + 1)
        };
        renamed.push((copy.id.clone(), id.clone()));
        copy.id = id;
        copy.link = new_link.clone();
        copy.timeline_start = copy.timeline_start + delta;
        copies.push((track, copy));
    }
    // Parenté (0.5) : copié avec son parent, un clip suit la copie du parent.
    for (_, copy) in copies.iter_mut() {
        crate::parenting::remap_parent(copy, &renamed);
        crate::masks::remap_followed(copy, &renamed);
    }

    let prefix = format!("{new_id}.e");
    let mut created = 0;
    match mode.unwrap_or_default() {
        EditMode::Free => {}
        EditMode::Insert => open_gap(seq, at, original.duration, &prefix, &mut created),
        EditMode::Overwrite => {
            let tracks: Vec<usize> = copies.iter().map(|(t, _)| *t).collect();
            lift(
                seq,
                &tracks,
                at,
                at + original.duration,
                &prefix,
                &mut created,
            )?;
        }
    }
    for (track, copy) in copies {
        insert_clip(seq, track, copy);
    }
    Ok(())
}

fn move_clip(project: &mut Project, c: &MoveClip) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let (from_track, _) = locate(seq, &c.clip)?;
    let at = snap(non_negative(c.at, "at")?, seq.fps);
    let delta = at - clip(seq, &c.clip)?.timeline_start;

    // Un groupe (0.6-G) emmène ses enfants (et leurs groupes, de proche en proche).
    let mut moved = link_group(seq, &c.clip)?;
    for descendant in crate::groups::descendants(seq, &c.clip) {
        for id in link_group(seq, &descendant)? {
            if !moved.contains(&id) {
                moved.push(id);
            }
        }
    }
    for id in moved {
        update_clip(seq, &id, |clip| {
            clip.timeline_start = clip.timeline_start + delta
        })?;
    }

    if let Some(target) = &c.track {
        let to_track = track_index(seq, target)?;
        if seq.tracks[to_track].kind != seq.tracks[from_track].kind {
            return Err(CommandError::WrongTrackKind {
                track: target.clone(),
            });
        }
        if to_track != from_track {
            let moved = take_clip(seq, &c.clip)?;
            insert_clip(seq, to_track, moved);
        }
    }
    sort_tracks(seq);
    Ok(())
}

/// Commande `TrimClip` : un rognage qui dépasse le média s'arrête à son bord.
fn trim_clip(project: &mut Project, c: &TrimClip) -> Result<(), CommandError> {
    trim(project, c, true)
}

/// Rognage. `to_media_edge` : borner au média ; faux pour roll et slide, dont les deux bords
/// doivent bouger ensemble (un dépassement y reste une erreur).
fn trim(project: &mut Project, c: &TrimClip, to_media_edge: bool) -> Result<(), CommandError> {
    let media_durations: std::collections::HashMap<crate::ids::MediaId, Flicks> = project
        .media
        .iter()
        .filter_map(|m| {
            let info = m.info.as_ref()?;
            // Une image fixe n'a pas de fin : elle s'étire à volonté.
            (info.kind != MediaKind::Image).then(|| (m.id.clone(), info.duration))
        })
        .collect();
    let seq = active_mut(project)?;
    let mut delta = snap(c.delta, seq.fps);
    let original = clip(seq, &c.clip)?.clone();
    // Un rognage qui dépasse le média s'arrête à son bord (début ou fin), à l'image près,
    // au lieu d'échouer ou de montrer du noir.
    let media = original.media().and_then(|id| media_durations.get(id));

    if let (Some(&duration), true) = (media, to_media_edge) {
        let (before, after) = trim_room(&original, duration);
        delta = match c.edge {
            Edge::Start => delta.max(Flicks::ZERO - snap_floor(before, seq.fps)),
            Edge::End => delta.min(snap_floor(after, seq.fps)),
        };
    }
    let group = link_group(seq, &c.clip)?;

    for id in &group {
        update_clip(seq, id, |clip| {
            match (c.edge, c.ripple) {
                // Bord gauche sans ripple : le clip commence plus tard, le contenu suit.
                (Edge::Start, false) => {
                    // Un texte ou une forme ne lit pas de fichier : son bord
                    // gauche peut reculer librement (pas de « début du média »).
                    if !clip.is_graphic() {
                        // Selon la vitesse du clip (V4).
                        clip.source_in = source_in_after_head_trim(clip, delta);
                    }
                    clip.timeline_start = clip.timeline_start + delta;
                    clip.duration = clip.duration - delta;
                    shift_keyframes(clip, -delta);
                }
                // Bord gauche avec ripple : le clip reste en place, on retire du contenu au début.
                (Edge::Start, true) => {
                    clip.source_in = source_in_after_head_trim(clip, delta);
                    clip.duration = clip.duration - delta;
                    shift_keyframes(clip, -delta);
                }
                (Edge::End, _) => {
                    let duration = clip.duration + delta;
                    if delta < Flicks::ZERO {
                        // La courbe est coupée avec le clip (0.6.5) : plus de points cachés
                        // après la fin, chaque image reste en place.
                        clip.props.speed = clip.props.speed.split_at(duration).0;
                    }
                    clip.duration = duration;
                }
            }
            // Les fondus raccourcissent avec le clip (invariant fade_in + fade_out ≤ durée).
            clamp_fades(clip);
            // Groupe rogné à la main (0.6-G) : il garde sa durée au lieu de suivre ses enfants.
            if let ClipSource::Group(group) = &mut clip.source {
                group.timing = crate::groups::GroupTiming::Manual;
            }
        })?;
    }
    let trimmed = clip(seq, &c.clip)?;
    if trimmed.source_in < Flicks::ZERO {
        return Err(CommandError::out_of_range(
            "delta",
            "the clip would start before its media",
        ));
    }
    if trimmed.duration <= Flicks::ZERO {
        return Err(CommandError::out_of_range(
            "delta",
            "the clip would have no duration left",
        ));
    }

    if c.ripple {
        // Les clips qui suivent l'ancien bord droit se décalent pour combler (ou ouvrir) l'espace.
        let shift = match c.edge {
            Edge::Start => -delta,
            Edge::End => delta,
        };
        shift_clips_from(seq, original.end(), shift, &group);
    }
    sort_tracks(seq);
    Ok(())
}

/// Roll : la coupe entre deux clips voisins se déplace, la durée totale ne change pas.
fn roll_edit(project: &mut Project, c: &RollEdit) -> Result<(), CommandError> {
    let next = neighbor(active_mut(project)?, &c.clip, Edge::End)?.ok_or_else(|| {
        CommandError::NoNeighbor {
            clip: c.clip.clone(),
        }
    })?;
    trim(
        project,
        &TrimClip {
            clip: c.clip.clone(),
            edge: Edge::End,
            delta: c.delta,
            ripple: false,
        },
        false,
    )?;
    trim(
        project,
        &TrimClip {
            clip: next,
            edge: Edge::Start,
            delta: c.delta,
            ripple: false,
        },
        false,
    )
}

/// Slip : même place sur la timeline, autre partie du média.
fn slip_clip(project: &mut Project, c: &SlipClip) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let delta = snap(c.delta, seq.fps);
    for id in link_group(seq, &c.clip)? {
        update_clip(seq, &id, |clip| clip.source_in = clip.source_in + delta)?;
    }
    // La fin du média est vérifiée par les invariants (`BeyondMediaEnd`).
    if clip(seq, &c.clip)?.source_in < Flicks::ZERO {
        return Err(CommandError::out_of_range(
            "delta",
            "the clip would start before its media",
        ));
    }
    Ok(())
}

/// Slide : le clip se déplace, ses voisins s'allongent ou raccourcissent pour suivre.
fn slide_clip(project: &mut Project, c: &SlideClip) -> Result<(), CommandError> {
    let (before, after, start, delta) = {
        let seq = active_mut(project)?;
        let mut before: Vec<ClipId> = Vec::new();
        let mut after: Vec<ClipId> = Vec::new();
        // Les voisins de chaque membre du groupe (la vidéo ET son audio).
        for id in link_group(seq, &c.clip)? {
            if let Some(prev) = neighbor(seq, &id, Edge::Start)? {
                push_group_once(seq, &mut before, prev)?;
            }
            if let Some(next) = neighbor(seq, &id, Edge::End)? {
                push_group_once(seq, &mut after, next)?;
            }
        }
        let start = clip(seq, &c.clip)?.timeline_start;
        (before, after, start, snap(c.delta, seq.fps))
    };
    for prev in before {
        trim(
            project,
            &TrimClip {
                clip: prev,
                edge: Edge::End,
                delta,
                ripple: false,
            },
            false,
        )?;
    }
    for next in after {
        trim(
            project,
            &TrimClip {
                clip: next,
                edge: Edge::Start,
                delta,
                ripple: false,
            },
            false,
        )?;
    }
    move_clip(
        project,
        &MoveClip {
            clip: c.clip.clone(),
            track: None,
            at: start + delta,
        },
    )
}

/// Ajoute `id` à la liste, sauf si un clip de son groupe lié y est déjà : `trim_clip` traite
/// tout le groupe d'un coup, il ne faut pas le raccourcir deux fois.
fn push_group_once(seq: &Sequence, list: &mut Vec<ClipId>, id: ClipId) -> Result<(), CommandError> {
    let group = link_group(seq, &id)?;
    if !list.iter().any(|known| group.contains(known)) {
        list.push(id);
    }
    Ok(())
}

/// Clip de la même piste qui finit exactement au début de `id` (`Start`), ou qui commence
/// exactement à sa fin (`End`).
pub(crate) fn neighbor(
    seq: &Sequence,
    id: &ClipId,
    side: Edge,
) -> Result<Option<ClipId>, CommandError> {
    let (t, i) = locate(seq, id)?;
    let clips = &seq.tracks[t].clips;
    let me = &clips[i];
    let found = match side {
        Edge::Start => i
            .checked_sub(1)
            .and_then(|p| clips.get(p))
            .filter(|prev| prev.end() == me.timeline_start),
        Edge::End => clips
            .get(i + 1)
            .filter(|next| next.timeline_start == me.end()),
    };
    Ok(found.map(|c| c.id.clone()))
}

pub(crate) fn split_clip(project: &mut Project, c: &SplitClip) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let at = snap(c.at, seq.fps);
    let primary = clip(seq, &c.clip)?.clone();
    if at <= primary.timeline_start || at >= primary.end() {
        return Err(CommandError::NotInsideClip {
            clip: c.clip.clone(),
            time: at,
        });
    }
    let new_link = primary
        .link
        .as_ref()
        .map(|_| LinkId::new(c.new_id.0.clone()));

    // Ids des moitiés droites : `new_id` pour le clip visé, `new_id.2`, `new_id.3`… pour les
    // clips liés, dans l'ordre d'affichage des pistes (déterministe).
    let mut partner_number = 1;
    for id in link_group(seq, &c.clip)? {
        let right_id = if id == c.clip {
            c.new_id.clone()
        } else {
            partner_number += 1;
            c.new_id.derive(partner_number)
        };
        let (track, _) = locate(seq, &id)?;
        let left = take_clip(seq, &id)?;
        let (left, right) = cut(&left, at - left.timeline_start, right_id, new_link.clone());
        // La transition à la fin du clip coupé appartient maintenant à sa moitié droite.
        if let Some(t) = seq.tracks.get_mut(track) {
            retarget_outgoing(t, &id, &right.id);
        }
        insert_clip(seq, track, left);
        insert_clip(seq, track, right);
    }
    Ok(())
}

fn delete_clips(project: &mut Project, c: &DeleteClips) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let mut doomed: Vec<ClipId> = Vec::new();
    for id in &c.clips {
        for member in link_group(seq, id)? {
            if !doomed.contains(&member) {
                doomed.push(member);
            }
        }
    }

    // 0.6.3 : les sous-titres d'un média supprimé partent avec lui (et se referment en ripple).
    // Plages de la fin vers le début : une coupe ne décale pas celles qui restent à faire.
    let mut ranges: Vec<(Flicks, Flicks, crate::ids::MediaId)> = Vec::new();
    let mut doomed_tracks = Vec::new();
    for (t, track) in seq.tracks.iter().enumerate() {
        for clip in track.clips.iter().filter(|k| doomed.contains(&k.id)) {
            if !doomed_tracks.contains(&t) {
                doomed_tracks.push(t);
            }
            if let Some(media) = clip.media() {
                let range = (clip.timeline_start, clip.end(), media.clone());
                if !ranges.contains(&range) {
                    ranges.push(range);
                }
            }
        }
    }
    ranges.sort_by_key(|r| std::cmp::Reverse(r.0));
    let prefix = format!("{}.cap", c.clips.first().map_or("", |id| id.0.as_str()));
    let mut created = 0;
    for (start, end, media) in &ranges {
        caption_commands::follow_cut(
            seq,
            std::slice::from_ref(media),
            &doomed_tracks,
            *start,
            *end,
            &prefix,
            &mut created,
            c.ripple,
        )?;
    }

    for track in seq.tracks.iter_mut() {
        if !track.clips.iter().any(|clip| doomed.contains(&clip.id)) {
            continue;
        }
        let mut kept: Vec<Clip> = Vec::new();
        // Durée supprimée jusqu'ici sur cette piste : ce dont il faut reculer les clips suivants.
        let mut removed = Flicks::ZERO;
        for clip in track.clips.iter() {
            if doomed.contains(&clip.id) {
                removed = removed + clip.duration;
            } else {
                let mut clip = clip.clone();
                if c.ripple {
                    clip.timeline_start = clip.timeline_start - removed;
                }
                kept.push(clip);
            }
        }
        track.clips = kept.into_iter().collect();
    }
    Ok(())
}

/// `RippleDeleteRange` (extract, `ripple` = true) et `LiftRange` (lift, trou laissé).
fn remove_range_command(
    project: &mut Project,
    tracks: &[TrackId],
    start: Flicks,
    end: Flicks,
    id_prefix: &str,
    ripple: bool,
) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let start = snap(non_negative(start, "start")?, seq.fps);
    let end = snap(end, seq.fps);
    if end <= start {
        return Err(CommandError::out_of_range("end", "must be after start"));
    }
    let mut created = 0;
    let mut indices = Vec::new();
    for track_id in tracks {
        indices.push(track_index(seq, track_id)?);
    }
    // 0.6.3 : les sous-titres du média coupé suivent la coupe.
    let media = caption_commands::media_in_range(seq, &indices, start, end);
    for &index in &indices {
        remove_range(seq, index, start, end, id_prefix, &mut created, ripple)?;
    }
    caption_commands::follow_cut(
        seq,
        &media,
        &indices,
        start,
        end,
        id_prefix,
        &mut created,
        ripple,
    )?;
    sort_tracks(seq);
    Ok(())
}

/// Retire [start, end) d'une piste. Avec `ripple`, ce qui suit recule pour fermer le trou.
/// Les moitiés droites créées reçoivent les ids `<prefix>.<n>` (`created` compte sur toute
/// la commande) et le lien `<prefix>.<lien>`, commun aux clips liés coupés ensemble.
pub(crate) fn remove_range(
    seq: &mut Sequence,
    index: usize,
    start: Flicks,
    end: Flicks,
    prefix: &str,
    created: &mut u32,
    ripple: bool,
) -> Result<(), CommandError> {
    if seq.tracks[index].locked {
        return Err(CommandError::TrackLocked {
            track: seq.tracks[index].id.clone(),
        });
    }
    let shift = if ripple { end - start } else { Flicks::ZERO };
    // Après la plage, le contenu reprend à `end`, ou à `start` si on referme le trou.
    let resume = end - shift;
    let mut result: Vec<Clip> = Vec::new();
    // (clip coupé, sa moitié droite) : les transitions de sortie suivent la moitié droite.
    let mut retargets: Vec<(ClipId, ClipId)> = Vec::new();
    for clip in seq.tracks[index].clips.iter() {
        let (clip_start, clip_end) = (clip.timeline_start, clip.end());
        if clip_end <= start {
            result.push(clip.clone()); // avant la plage : intact
        } else if clip_start >= end {
            let mut moved = clip.clone(); // après la plage : recule (ripple) ou reste
            moved.timeline_start = clip_start - shift;
            result.push(moved);
        } else if clip_start >= start && clip_end <= end {
            // entièrement dans la plage : supprimé
        } else if clip_start < start && clip_end > end {
            // déborde des deux côtés : coupé en deux, le milieu disparaît
            *created += 1;
            let right_id = ClipId::new(format!("{prefix}.{created}"));
            let right_link = clip
                .link
                .as_ref()
                .map(|l| LinkId::new(format!("{prefix}.{l}")));
            let (left, _) = cut(clip, start - clip_start, right_id.clone(), None);
            let (_, mut right) = cut(clip, end - clip_start, right_id, right_link);
            right.timeline_start = resume;
            retargets.push((clip.id.clone(), right.id.clone()));
            result.push(left);
            result.push(right);
        } else if clip_start < start {
            // déborde à gauche : on garde le début
            let (left, _) = cut(clip, start - clip_start, clip.id.clone(), None);
            result.push(left);
        } else {
            // déborde à droite : on garde la fin
            let (_, mut right) = cut(clip, end - clip_start, clip.id.clone(), clip.link.clone());
            right.timeline_start = resume;
            result.push(right);
        }
    }
    if let Some(track) = seq.tracks.get_mut(index) {
        track.clips = result.into_iter().collect();
        for (old, new) in &retargets {
            retarget_outgoing(track, old, new);
        }
    }
    Ok(())
}

/// Écrasement : vide [start, end) sur ces pistes ET sur celles des clips liés à ce qui est
/// coupé (sinon une vidéo perdrait sa synchro avec son son).
pub(crate) fn lift(
    seq: &mut Sequence,
    tracks: &[usize],
    start: Flicks,
    end: Flicks,
    prefix: &str,
    created: &mut u32,
) -> Result<(), CommandError> {
    let mut all = tracks.to_vec();
    let mut i = 0;
    // On ajoute les pistes des partenaires jusqu'à ce que la liste ne grandisse plus.
    while i < all.len() {
        let links: Vec<LinkId> = seq.tracks[all[i]]
            .clips
            .iter()
            .filter(|c| c.timeline_start < end && c.end() > start)
            .filter_map(|c| c.link.clone())
            .collect();
        for (t, track) in seq.tracks.iter().enumerate() {
            let linked = track
                .clips
                .iter()
                .any(|c| c.link.as_ref().is_some_and(|l| links.contains(l)));
            if linked && !all.contains(&t) {
                all.push(t);
            }
        }
        i += 1;
    }
    for index in all {
        remove_range(seq, index, start, end, prefix, created, false)?;
    }
    Ok(())
}

/// Insertion : à partir de `at`, tout recule de `length` sur chaque piste non verrouillée.
/// Un clip à cheval sur `at` est coupé (ids `<prefix>.<n>`, comme `remove_range`).
pub(crate) fn open_gap(
    seq: &mut Sequence,
    at: Flicks,
    length: Flicks,
    prefix: &str,
    created: &mut u32,
) {
    for t in 0..seq.tracks.len() {
        if seq.tracks[t].locked {
            continue;
        }
        let mut result: Vec<Clip> = Vec::new();
        let mut retargets: Vec<(ClipId, ClipId)> = Vec::new();
        for clip in seq.tracks[t].clips.iter() {
            if clip.end() <= at {
                result.push(clip.clone());
            } else if clip.timeline_start >= at {
                let mut moved = clip.clone();
                moved.timeline_start = clip.timeline_start + length;
                result.push(moved);
            } else {
                *created += 1;
                let right_id = ClipId::new(format!("{prefix}.{created}"));
                let right_link = clip
                    .link
                    .as_ref()
                    .map(|l| LinkId::new(format!("{prefix}.{l}")));
                let (left, mut right) = cut(clip, at - clip.timeline_start, right_id, right_link);
                right.timeline_start = right.timeline_start + length;
                retargets.push((clip.id.clone(), right.id.clone()));
                result.push(left);
                result.push(right);
            }
        }
        if let Some(track) = seq.tracks.get_mut(t) {
            track.clips = result.into_iter().collect();
            for (old, new) in &retargets {
                retarget_outgoing(track, old, new);
            }
        }
    }
}

fn set_clip_enabled(project: &mut Project, c: &SetClipEnabled) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    for id in &c.clips {
        for member in link_group(seq, id)? {
            update_clip(seq, &member, |clip| clip.enabled = c.enabled)?;
        }
    }
    Ok(())
}

/// Mode de fusion (P2) : clips des pistes vidéo, hors calque d'effets, caméra et nul (ils ne
/// dessinent rien qui se mélange). Les liés ne sont pas touchés : le mode est propre au calque.
fn set_blend_mode(project: &mut Project, c: &SetBlendMode) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    for id in &c.clips {
        let (track, clip) = locate(seq, id)?;
        if seq.tracks[track].kind != TrackKind::Video {
            return Err(CommandError::WrongTrackKind {
                track: seq.tracks[track].id.clone(),
            });
        }
        if matches!(
            seq.tracks[track].clips[clip].source,
            ClipSource::Adjustment | ClipSource::Camera | ClipSource::Null
        ) {
            return Err(CommandError::out_of_range(
                "clips",
                format!("`{}` draws nothing that can blend", id.0),
            ));
        }
        update_clip(seq, id, |clip| clip.props.blend_mode = c.mode)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Propriétés et keyframes
// ---------------------------------------------------------------------------------------

fn set_clip_prop(project: &mut Project, c: &SetClipProp) -> Result<(), CommandError> {
    validate_value(&c.prop, c.value)?;
    let seq = active_mut(project)?;
    check_prop_applies(seq, &c.clip, &c.prop)?;
    check_effect_value(seq, &c.clip, &c.prop, c.value)?;
    update_clip(seq, &c.clip, |clip| {
        if let (PropPath::Anchor, PropValue::Vec2(v)) = (&c.prop, c.value) {
            clip.props.transform.anchor = v;
            return;
        }
        match (anim_mut(clip, &c.prop), c.value) {
            (Some(AnimMut::Number(anim)), PropValue::Number(v)) => *anim = Animatable::Static(v),
            (Some(AnimMut::Vec2(anim)), PropValue::Vec2(v)) => *anim = Animatable::Static(v),
            _ => {} // impossible : `validate_value` a vérifié le type
        }
    })
}

/// `text_reveal` n'existe que sur un clip texte ; un paramètre d'animateur de texte doit exister.
pub(crate) fn check_prop_applies(
    seq: &Sequence,
    id: &ClipId,
    prop: &PropPath,
) -> Result<(), CommandError> {
    let target = clip(seq, id)?;
    match prop {
        PropPath::TextReveal if !matches!(target.source, ClipSource::Text(_)) => {
            Err(CommandError::WrongClipKind {
                clip: id.clone(),
                expected: "text".into(),
            })
        }
        PropPath::TextAnimator { animator, param } => {
            let ClipSource::Text(text) = &target.source else {
                return Err(CommandError::WrongClipKind {
                    clip: id.clone(),
                    expected: "text".into(),
                });
            };
            let Some(found) = text.animators.iter().find(|a| &a.id == animator) else {
                return Err(CommandError::out_of_range(
                    "animator",
                    format!("clip {id} has no text animator \"{animator}\""),
                ));
            };
            if !found.params().contains(param) {
                return Err(CommandError::out_of_range(
                    "param",
                    format!("text animator {animator} has no parameter \"{param}\""),
                ));
            }
            Ok(())
        }
        PropPath::TextPathOffset => match &target.source {
            ClipSource::Text(text) if text.path.is_some() => Ok(()),
            _ => Err(CommandError::out_of_range(
                "text_path_offset",
                "the clip is not a text laid along a path (SetTextPath first)",
            )),
        },
        // Paramètre d'un effet de la pile (0.5).
        PropPath::Effect { effect, param } => {
            let Some(found) = target.props.effects.iter().find(|e| &e.id == effect) else {
                return Err(CommandError::out_of_range(
                    "effect",
                    format!("clip {id} has no effect {effect}"),
                ));
            };
            if !found.kind.has_param(param) {
                return Err(CommandError::out_of_range(
                    "param",
                    format!(
                        "effect {effect} ({:?}) has no parameter \"{param}\"",
                        found.kind
                    ),
                ));
            }
            Ok(())
        }
        // Formes et comportements (0.6) : la propriété doit exister sur ce clip.
        PropPath::Behavior { .. } => match crate::behaviors::prop_problem(target, prop, None) {
            Some(problem) => Err(CommandError::out_of_range("behavior", problem)),
            None => Ok(()),
        },
        PropPath::Mask { .. } => match crate::masks::prop_problem(target, prop, None) {
            Some(problem) => Err(CommandError::out_of_range("mask", problem)),
            None => Ok(()),
        },
        // Groupes (0.6-G) : écart et marges d'un groupe rangé, rayon d'un fond.
        p if crate::groups::is_group_prop(p) => match crate::groups::prop_problem(target, p) {
            Some(problem) => Err(CommandError::out_of_range("group", problem)),
            None => Ok(()),
        },
        p if crate::shapes::is_shape_prop(p) => match crate::shapes::prop_problem(target, p) {
            Some(problem) => Err(CommandError::out_of_range("shape", problem)),
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

/// Bornes d'un paramètre d'effet (le type de l'effet n'est connu qu'avec le clip).
fn check_effect_value(
    seq: &Sequence,
    id: &ClipId,
    prop: &PropPath,
    value: PropValue,
) -> Result<(), CommandError> {
    if let (PropPath::Effect { effect, param }, PropValue::Number(v)) = (prop, value)
        && let Some(found) = clip(seq, id)?
            .props
            .effects
            .iter()
            .find(|e| &e.id == effect)
        && let Some(problem) = crate::clip_effects::value_problem(found.kind, param, v)
    {
        return Err(CommandError::out_of_range("effect", problem));
    }
    // Paramètre d'un comportement (0.6) : bornes selon son type.
    if let (PropPath::Behavior { .. }, PropValue::Number(v)) = (prop, value)
        && let Some(problem) = crate::behaviors::prop_problem(clip(seq, id)?, prop, Some(v))
    {
        return Err(CommandError::out_of_range("behavior", problem));
    }
    // Réglage d'un masque (0.6) : bornes selon le réglage.
    if let (PropPath::Mask { .. }, PropValue::Number(v)) = (prop, value)
        && let Some(problem) = crate::masks::prop_problem(clip(seq, id)?, prop, Some(v))
    {
        return Err(CommandError::out_of_range("mask", problem));
    }
    Ok(())
}

fn set_keyframe(project: &mut Project, c: &SetKeyframe) -> Result<(), CommandError> {
    validate_value(&c.prop, c.value)?;
    if c.prop == PropPath::Anchor {
        return Err(CommandError::NotAnimatable {
            prop: c.prop.clone(),
        });
    }
    let seq = active_mut(project)?;
    check_prop_applies(seq, &c.clip, &c.prop)?;
    check_effect_value(seq, &c.clip, &c.prop, c.value)?;
    let duration = clip(seq, &c.clip)?.duration;
    if c.time < Flicks::ZERO || c.time > duration {
        return Err(CommandError::out_of_range(
            "time",
            "must be between 0 and the clip duration",
        ));
    }
    if let Some(problem) = c.easing.and_then(easing_problem) {
        return Err(CommandError::out_of_range("easing", problem));
    }
    let easing = c.easing;
    let default = default_easing(&c.prop);
    update_clip(seq, &c.clip, |clip| {
        match (anim_mut(clip, &c.prop), c.value) {
            (Some(AnimMut::Number(anim)), PropValue::Number(v)) => {
                upsert_key(anim, c.time, v, easing, default)
            }
            (Some(AnimMut::Vec2(anim)), PropValue::Vec2(v)) => {
                upsert_key(anim, c.time, v, easing, default)
            }
            _ => {}
        }
    })
}

fn remove_keyframe(project: &mut Project, c: &RemoveKeyframe) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let mut found = false;
    update_clip(seq, &c.clip, |clip| {
        found = match anim_mut(clip, &c.prop) {
            Some(AnimMut::Number(anim)) => remove_key(anim, c.time),
            Some(AnimMut::Vec2(anim)) => remove_key(anim, c.time),
            Some(AnimMut::Path(anim)) => remove_key(anim, c.time),
            None => false,
        };
    })?;
    if !found {
        return Err(CommandError::KeyframeNotFound {
            clip: c.clip.clone(),
            prop: c.prop.clone(),
            time: c.time,
        });
    }
    Ok(())
}

pub(crate) fn validate_value(prop: &PropPath, value: PropValue) -> Result<(), CommandError> {
    let finite = match value {
        PropValue::Number(v) => v.is_finite(),
        PropValue::Vec2(v) => v.x.is_finite() && v.y.is_finite(),
    };
    if !finite {
        return Err(CommandError::out_of_range(
            "value",
            "must be a finite number",
        ));
    }
    // Un tracé (0.6) n'est ni un nombre ni un vecteur : il passe par `SetShapePath`.
    if *prop == PropPath::ShapePath {
        return Err(CommandError::WrongValueType {
            prop: prop.clone(),
            expected: "a Bézier path: use SetShapePath".into(),
        });
    }
    if let PropPath::Mask {
        param: crate::masks::MaskParam::Path,
        ..
    } = prop
    {
        return Err(CommandError::WrongValueType {
            prop: prop.clone(),
            expected: "a Bézier path: use SetMaskPath".into(),
        });
    }
    let wants_vec2 = match prop {
        PropPath::Position | PropPath::ScaleXy | PropPath::Anchor | PropPath::ShapeSize => true,
        PropPath::TextAnimator { param, .. } => crate::text_animators::param_is_vec2(param),
        _ => false,
    };
    match (wants_vec2, value) {
        (true, PropValue::Number(_)) => {
            return Err(CommandError::WrongValueType {
                prop: prop.clone(),
                expected: "{x, y} vector".into(),
            });
        }
        (false, PropValue::Vec2(_)) => {
            return Err(CommandError::WrongValueType {
                prop: prop.clone(),
                expected: "number".into(),
            });
        }
        _ => {}
    }
    match (prop, value) {
        (PropPath::Opacity, PropValue::Number(v)) if !(0.0..=1.0).contains(&v) => Err(
            CommandError::out_of_range("opacity", "must be between 0 and 1"),
        ),
        (PropPath::Scale, PropValue::Number(v)) if v < 0.0 => {
            Err(CommandError::out_of_range("scale", "must be positive"))
        }
        (PropPath::ScaleXy, PropValue::Vec2(v)) if v.x < 0.0 || v.y < 0.0 => {
            Err(CommandError::out_of_range("scale_xy", "must be positive"))
        }
        (PropPath::TextReveal, PropValue::Number(v)) if !(0.0..=1.0).contains(&v) => Err(
            CommandError::out_of_range("text_reveal", "must be between 0 and 1"),
        ),
        (PropPath::TextAnimator { param, .. }, PropValue::Number(v)) => {
            match crate::text_animators::number_problem(param, v) {
                Some(problem) => Err(CommandError::out_of_range("text_animator", problem)),
                None => Ok(()),
            }
        }
        (p, PropValue::Number(v)) if crate::groups::is_group_prop(p) => {
            match crate::groups::number_problem(v) {
                Some(problem) => Err(CommandError::out_of_range("group", problem)),
                None => Ok(()),
            }
        }
        // Formes (0.6) : tailles, rayons, contour, trim path bornés.
        (p, PropValue::Number(v)) if crate::shapes::is_shape_prop(p) => {
            match crate::shapes::number_problem(p, v) {
                Some(problem) => Err(CommandError::out_of_range("shape", problem)),
                None => Ok(()),
            }
        }
        (p, PropValue::Vec2(v)) if crate::shapes::is_shape_prop(p) => {
            match crate::shapes::vec2_problem(p, v) {
                Some(problem) => Err(CommandError::out_of_range("shape", problem)),
                None => Ok(()),
            }
        }
        _ => Ok(()),
    }
}

/// Pose ou remplace le keyframe à `time`. Sans easing donné : celui du keyframe remplacé
/// (modifier une valeur ne change pas la courbe), sinon `default`.
pub(crate) fn upsert_key<T: Clone>(
    anim: &mut Animatable<T>,
    time: Flicks,
    value: T,
    easing: Option<Easing>,
    default: Easing,
) {
    let replaced = match anim {
        Animatable::Keyframed(keys) => keys.iter().find(|k| k.time == time),
        Animatable::Static(_) => None,
    };
    // Une keyframe remplacée garde son easing (s'il n'est pas donné) et ses tangentes (0.6).
    let key = Keyframe {
        time,
        value,
        easing: easing.or(replaced.map(|k| k.easing)).unwrap_or(default),
        tangents: replaced.and_then(|k| k.tangents),
    };
    match anim {
        Animatable::Static(_) => *anim = Animatable::Keyframed(vec![key]),
        Animatable::Keyframed(keys) => {
            keys.retain(|k| k.time != time);
            keys.push(key);
            keys.sort_by_key(|k| k.time);
        }
    }
}

/// Retire le keyframe à `time`. Renvoie `false` s'il n'existe pas.
fn remove_key<T: Clone>(anim: &mut Animatable<T>, time: Flicks) -> bool {
    let Animatable::Keyframed(keys) = anim else {
        return false;
    };
    let Some(index) = keys.iter().position(|k| k.time == time) else {
        return false;
    };
    let removed = keys.remove(index);
    if keys.is_empty() {
        *anim = Animatable::Static(removed.value);
    }
    true
}

pub(crate) fn shift_keyframes(clip: &mut Clip, delta: Flicks) {
    let p = &mut clip.props;
    p.volume_db = p.volume_db.shifted(delta);
    p.opacity = p.opacity.shifted(delta);
    p.transform.position = p.transform.position.shifted(delta);
    p.transform.scale = p.transform.scale.shifted(delta);
    p.transform.scale_xy = p.transform.scale_xy.shifted(delta);
    p.transform.rotation = p.transform.rotation.shifted(delta);
    // Effets (0.5) : leurs keyframes suivent celles du clip.
    for effect in p.effects.iter_mut() {
        for anim in effect.params.values_mut() {
            *anim = anim.shifted(delta);
        }
    }
    // Courbe de vitesse (E1) : ses keyframes suivent le contenu comme les autres.
    p.speed = p.speed.shifted(delta);
    // Comportements (0.6) : leurs paramètres animés suivent aussi.
    crate::behaviors::shift(&mut p.behaviors, delta);
    crate::masks::shift(&mut p.masks, delta);
    match &mut clip.source {
        ClipSource::Shape(shape) => **shape = shape.shifted(delta),
        ClipSource::Group(group) => **group = group.shifted(delta),
        ClipSource::Text(text) => {
            text.reveal = text.reveal.shifted(delta);
            // Animateurs et tracé (0.3) : mêmes repères que les autres keyframes.
            for animator in text.animators.iter_mut() {
                *animator = animator.shifted(delta);
            }
            text.path = text.path.as_ref().map(|p| p.shifted(delta));
            // Sous-titre (0.6.3) : ses mots suivent le contenu du clip.
            if let Some(caption) = text.caption.as_mut() {
                caption.shift(delta);
            }
        }
        ClipSource::Media { .. }
        | ClipSource::Null
        | ClipSource::Camera
        | ClipSource::Adjustment => {}
    }
}

// ---------------------------------------------------------------------------------------
// Texte et formes (V3)
// ---------------------------------------------------------------------------------------

fn add_text_clip(project: &mut Project, c: &AddTextClip) -> Result<(), CommandError> {
    let mut style = TextStyle::default();
    if let Some(patch) = &c.style {
        patch.apply_to(&mut style);
    }
    validate_text_style(&style).map_err(|detail| CommandError::out_of_range("style", detail))?;
    let source = ClipSource::Text(Box::new(TextSource::new(&c.text, style)));
    let place = GraphicPlacement {
        id: &c.id,
        track: &c.track,
        at: c.at,
        duration: c.duration,
        position: c.position,
        mode: c.mode.unwrap_or_default(),
    };
    add_graphic_clip(project, place, source)
}

/// Où poser un clip texte.
pub(crate) struct GraphicPlacement<'a> {
    pub(crate) id: &'a ClipId,
    pub(crate) track: &'a TrackId,
    pub(crate) at: Flicks,
    pub(crate) duration: Option<Flicks>,
    pub(crate) position: Option<Vec2>,
    pub(crate) mode: EditMode,
}

/// Pose un clip texte ou forme sur une piste vidéo, comme `add_clip` pour un média, mais sans
/// son lié ni réglage automatique de la séquence.
pub(crate) fn add_graphic_clip(
    project: &mut Project,
    place: GraphicPlacement,
    source: ClipSource,
) -> Result<(), CommandError> {
    let default_duration = project.settings.still_image_duration;
    let seq = active_mut(project)?;
    let track = track_index(seq, place.track)?;
    if seq.tracks[track].kind != TrackKind::Video {
        return Err(CommandError::WrongTrackKind {
            track: place.track.clone(),
        });
    }
    if let Some(p) = place.position
        && !(p.x.is_finite() && p.y.is_finite())
    {
        return Err(CommandError::out_of_range(
            "position",
            "must be finite numbers",
        ));
    }
    let at = snap(non_negative(place.at, "at")?, seq.fps);
    let duration = snap(place.duration.unwrap_or(default_duration), seq.fps);
    if duration <= Flicks::ZERO {
        return Err(CommandError::out_of_range(
            "duration",
            "must be at least one frame",
        ));
    }
    let prefix = format!("{}.e", place.id);
    let mut created = 0;
    match place.mode {
        EditMode::Insert => open_gap(seq, at, duration, &prefix, &mut created),
        EditMode::Overwrite => lift(seq, &[track], at, at + duration, &prefix, &mut created)?,
        EditMode::Free => {}
    }
    let mut props = ClipProps::default();
    if let Some(p) = place.position {
        props.transform.position = Animatable::Static(p);
    }
    let clip = Clip {
        id: place.id.clone(),
        source,
        link: None,
        timeline_start: at,
        source_in: Flicks::ZERO,
        duration,
        enabled: true,
        audio_stream: 0,
        props,
    };
    insert_clip(seq, track, clip);
    Ok(())
}

fn set_text_content(project: &mut Project, c: &SetTextContent) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let mut is_text = false;
    update_clip(seq, &c.clip, |clip| {
        let duration = clip.duration;
        if let ClipSource::Text(text) = &mut clip.source {
            text.text = c.text.clone();
            // Sous-titre (0.6.3) : un mot corrigé garde son temps ; un nombre de mots
            // différent répartit les mots à parts égales sur le clip.
            if let Some(caption) = text.caption.as_mut() {
                let count = crate::captions::tokens(&c.text).len();
                if caption.words.len() != count {
                    caption.words = crate::captions::even_words(count, duration);
                }
            }
            is_text = true;
        }
    })?;
    if !is_text {
        return Err(CommandError::WrongClipKind {
            clip: c.clip.clone(),
            expected: "text".into(),
        });
    }
    Ok(())
}

fn set_text_style(project: &mut Project, c: &SetTextStyle) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    for id in &c.clips {
        let mut result = Err(CommandError::WrongClipKind {
            clip: id.clone(),
            expected: "text".into(),
        });
        update_clip(seq, id, |clip| {
            if let ClipSource::Text(text) = &mut clip.source {
                c.style.apply_to(&mut text.style);
                result = validate_text_style(&text.style)
                    .map_err(|detail| CommandError::out_of_range("style", detail));
            }
        })?;
        result?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Pistes et séquence
// ---------------------------------------------------------------------------------------

pub(crate) fn add_track(project: &mut Project, c: &AddTrack) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    if seq.tracks.iter().any(|t| t.id == c.id) {
        return Err(CommandError::DuplicateId { id: c.id.0.clone() });
    }
    let same_kind = seq.tracks.iter().filter(|t| t.kind == c.kind).count();
    let prefix = match c.kind {
        TrackKind::Video => "V",
        TrackKind::Audio => "A",
    };
    let default_index = seq
        .tracks
        .iter()
        .rposition(|t| t.kind == c.kind)
        .map_or(seq.tracks.len(), |i| i + 1);
    let index = c
        .index
        .map_or(default_index, |i| (i as usize).min(seq.tracks.len()));
    seq.tracks.insert(
        index,
        Track {
            id: c.id.clone(),
            kind: c.kind,
            name: c
                .name
                .clone()
                .unwrap_or_else(|| format!("{prefix}{}", same_kind + 1)),
            muted: false,
            solo: false,
            locked: false,
            volume_db: 0.0,
            pan: 0.0,
            role: Default::default(),
            ducking: Default::default(),
            clips: Default::default(),
            transitions: Vec::new(),
            effects: Vec::new(),
        },
    );
    Ok(())
}

fn remove_track(project: &mut Project, c: &RemoveTrack) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let index = track_index(seq, &c.track)?;
    if seq.tracks[index].locked {
        return Err(CommandError::TrackLocked {
            track: c.track.clone(),
        });
    }
    seq.tracks.remove(index);
    Ok(())
}

fn set_track_state(project: &mut Project, c: &SetTrackState) -> Result<(), CommandError> {
    if let Some(v) = c.volume_db
        && !(-60.0..=12.0).contains(&v)
    {
        return Err(CommandError::out_of_range(
            "volume_db",
            "must be between -60 and 12 dB",
        ));
    }
    if let Some(v) = c.pan
        && !(-1.0..=1.0).contains(&v)
    {
        return Err(CommandError::out_of_range(
            "pan",
            "must be between -1 and 1",
        ));
    }
    let seq = active_mut(project)?;
    let index = track_index(seq, &c.track)?;
    if let Some(track) = seq.tracks.get_mut(index) {
        // Validé avant tout changement : une valeur refusée ne laisse pas la piste à moitié modifiée.
        if let Some(change) = &c.ducking {
            track.ducking = ducking::changed(track.ducking, change)?;
        }
        if let Some(muted) = c.muted {
            track.muted = muted;
        }
        if let Some(solo) = c.solo {
            track.solo = solo;
        }
        if let Some(locked) = c.locked {
            track.locked = locked;
        }
        if let Some(name) = &c.name {
            track.name = name.clone();
        }
        if let Some(volume_db) = c.volume_db {
            track.volume_db = volume_db;
        }
        if let Some(pan) = c.pan {
            track.pan = pan;
        }
        if let Some(role) = c.role {
            if role == TrackRole::Captions && track.kind != TrackKind::Video {
                return Err(CommandError::WrongTrackKind {
                    track: c.track.clone(),
                });
            }
            track.role = role;
        }
    }
    Ok(())
}

fn link_clips(project: &mut Project, c: &LinkClips) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let mut span = None;
    for id in &c.clips {
        let clip = clip(seq, id)?;
        let this = (clip.timeline_start, clip.duration);
        if *span.get_or_insert(this) != this {
            return Err(CommandError::CannotLink);
        }
    }
    for id in &c.clips {
        update_clip(seq, id, |clip| clip.link = Some(c.link.clone()))?;
    }
    Ok(())
}

fn unlink_clips(project: &mut Project, c: &UnlinkClips) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    for id in &c.clips {
        update_clip(seq, id, |clip| clip.link = None)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Marqueurs
// ---------------------------------------------------------------------------------------

fn add_marker(project: &mut Project, c: &AddMarker) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    if seq.markers.iter().any(|m| m.id == c.marker.id) {
        return Err(CommandError::DuplicateId {
            id: c.marker.id.0.clone(),
        });
    }
    let mut marker = c.marker.clone();
    crate::markers::anchor_at_time(seq, &mut marker)?;
    validate_marker(&marker)?;
    seq.markers.push(marker);
    sort_markers(seq);
    Ok(())
}

fn update_marker(project: &mut Project, c: &UpdateMarker) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let mut marker = marker_mut(seq, &c.id)?.clone();
    if let Some(time) = c.time {
        marker.time = time;
        // Un marqueur de clip déplacé reste dans son clip, sur un autre instant du média.
        crate::markers::anchor_at_time(seq, &mut marker)?;
    }
    if let Some(duration) = c.duration {
        marker.duration = duration;
    }
    if let Some(label) = &c.label {
        marker.label = label.clone();
    }
    if let Some(color) = c.color {
        marker.color = color;
    }
    if let Some(resolved) = c.resolved {
        marker.resolved = resolved;
    }
    validate_marker(&marker)?;
    *marker_mut(seq, &c.id)? = marker;
    sort_markers(seq);
    Ok(())
}

fn remove_marker(project: &mut Project, c: &RemoveMarker) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    marker_mut(seq, &c.id)?;
    seq.markers.retain(|m| m.id != c.id);
    Ok(())
}

fn validate_marker(marker: &Marker) -> Result<(), CommandError> {
    if marker.time < Flicks::ZERO || marker.duration < Flicks::ZERO {
        return Err(CommandError::out_of_range(
            "marker",
            "time and duration must be >= 0",
        ));
    }
    Ok(())
}

fn marker_mut<'a>(seq: &'a mut Sequence, id: &MarkerId) -> Result<&'a mut Marker, CommandError> {
    seq.markers
        .iter_mut()
        .find(|m| &m.id == id)
        .ok_or_else(|| CommandError::MarkerNotFound { marker: id.clone() })
}

fn sort_markers(seq: &mut Sequence) {
    // Tri par temps puis par id : l'ordre est le même sur toutes les machines.
    seq.markers
        .sort_by(|a, b| (a.time, &a.id).cmp(&(b.time, &b.id)));
}

// ---------------------------------------------------------------------------------------
// Outils
// ---------------------------------------------------------------------------------------

pub(crate) fn active_mut(project: &mut Project) -> Result<&mut Sequence, CommandError> {
    let id = project.active_sequence.clone();
    project
        .sequences
        .iter_mut()
        .find(|s| s.id == id)
        .ok_or(CommandError::SequenceNotFound { sequence: id })
}

pub(crate) fn track_index(seq: &Sequence, id: &TrackId) -> Result<usize, CommandError> {
    seq.tracks
        .iter()
        .position(|t| &t.id == id)
        .ok_or_else(|| CommandError::TrackNotFound { track: id.clone() })
}

/// (index de piste, index du clip dans la piste).
pub(crate) fn locate(seq: &Sequence, id: &ClipId) -> Result<(usize, usize), CommandError> {
    for (t, track) in seq.tracks.iter().enumerate() {
        if let Some(c) = track.clips.iter().position(|clip| &clip.id == id) {
            return Ok((t, c));
        }
    }
    Err(CommandError::ClipNotFound { clip: id.clone() })
}

pub(crate) fn clip<'a>(seq: &'a Sequence, id: &ClipId) -> Result<&'a Clip, CommandError> {
    let (t, c) = locate(seq, id)?;
    Ok(&seq.tracks[t].clips[c])
}

/// Le clip et tous ceux qui partagent son lien, dans l'ordre d'affichage des pistes.
pub(crate) fn link_group(seq: &Sequence, id: &ClipId) -> Result<Vec<ClipId>, CommandError> {
    let Some(link) = clip(seq, id)?.link.clone() else {
        return Ok(vec![id.clone()]);
    };
    Ok(seq
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.link.as_ref() == Some(&link))
        .map(|c| c.id.clone())
        .collect())
}

/// Modifie un clip en place. `FnOnce(&mut Clip)` : une fonction qu'on appelle une fois avec
/// un accès en écriture au clip (comme un callback `(clip) => { … }` en TS).
pub(crate) fn update_clip(
    seq: &mut Sequence,
    id: &ClipId,
    f: impl FnOnce(&mut Clip),
) -> Result<(), CommandError> {
    let (t, c) = locate(seq, id)?;
    if let Some(clip) = seq
        .tracks
        .get_mut(t)
        .and_then(|track| track.clips.get_mut(c))
    {
        f(clip);
    }
    Ok(())
}

pub(crate) fn take_clip(seq: &mut Sequence, id: &ClipId) -> Result<Clip, CommandError> {
    let (t, c) = locate(seq, id)?;
    match seq.tracks.get_mut(t) {
        Some(track) => Ok(track.clips.remove(c)),
        None => Err(CommandError::ClipNotFound { clip: id.clone() }),
    }
}

/// Insère un clip à sa place (les clips d'une piste restent triés par position).
pub(crate) fn insert_clip(seq: &mut Sequence, track: usize, clip: Clip) {
    if let Some(track) = seq.tracks.get_mut(track) {
        let index = track
            .clips
            .iter()
            .position(|c| (c.timeline_start, &c.id) > (clip.timeline_start, &clip.id))
            .unwrap_or(track.clips.len());
        track.clips.insert(index, clip);
    }
}

/// Retrie les pistes dont l'ordre a pu changer. Les pistes déjà triées ne sont pas touchées
/// (elles gardent leur mémoire partagée avec l'état précédent).
pub(crate) fn sort_tracks(seq: &mut Sequence) {
    for t in 0..seq.tracks.len() {
        let sorted = seq.tracks[t]
            .clips
            .iter()
            .zip(seq.tracks[t].clips.iter().skip(1))
            .all(|(a, b)| (a.timeline_start, &a.id) <= (b.timeline_start, &b.id));
        if !sorted && let Some(track) = seq.tracks.get_mut(t) {
            let mut clips: Vec<Clip> = track.clips.iter().cloned().collect();
            clips.sort_by(|a, b| (a.timeline_start, &a.id).cmp(&(b.timeline_start, &b.id)));
            track.clips = clips.into_iter().collect();
        }
    }
}

/// Décale de `delta` tous les clips qui commencent à `point` ou après, sur toutes les pistes
/// non verrouillées, sauf ceux de `exclude`.
pub(crate) fn shift_clips_from(
    seq: &mut Sequence,
    point: Flicks,
    delta: Flicks,
    exclude: &[ClipId],
) {
    for t in 0..seq.tracks.len() {
        let track = &seq.tracks[t];
        let affected = !track.locked
            && track
                .clips
                .iter()
                .any(|c| c.timeline_start >= point && !exclude.contains(&c.id));
        if affected && let Some(track) = seq.tracks.get_mut(t) {
            for clip in track.clips.iter_mut() {
                if clip.timeline_start >= point && !exclude.contains(&clip.id) {
                    clip.timeline_start = clip.timeline_start + delta;
                }
            }
        }
    }
}

pub(crate) fn range_is_free(track: &Track, start: Flicks, end: Flicks) -> bool {
    track
        .clips
        .iter()
        .all(|c| c.end() <= start || c.timeline_start >= end)
}

fn new_clip(
    id: ClipId,
    media: &crate::ids::MediaId,
    link: Option<LinkId>,
    at: Flicks,
    source_in: Flicks,
    duration: Flicks,
    audio_stream: u32,
) -> Clip {
    Clip {
        id,
        source: ClipSource::Media { id: media.clone() },
        link,
        timeline_start: at,
        source_in,
        duration,
        enabled: true,
        audio_stream,
        props: ClipProps::default(),
    }
}

/// Coupe `clip` à `offset` (relatif à son début). La partie gauche garde l'id et le lien
/// d'origine ; la droite reçoit `right_id` et `right_link`. L'animation est coupée sans
/// changer les valeurs (voir `Animatable::split_at`).
/// Une coupe crée une moitié droite : la transition qui sortait du clip coupé (à sa fin)
/// part désormais de cette moitié.
fn retarget_outgoing(track: &mut Track, old: &ClipId, new: &ClipId) {
    for transition in track.transitions.iter_mut() {
        if &transition.from == old {
            transition.from = new.clone();
        }
    }
}

fn cut(clip: &Clip, offset: Flicks, right_id: ClipId, right_link: Option<LinkId>) -> (Clip, Clip) {
    let mut left = clip.clone();
    let mut right = clip.clone();
    left.duration = offset;
    right.id = right_id;
    right.link = right_link;
    right.timeline_start = clip.timeline_start + offset;
    right.source_in = source_in_after_head_trim(clip, offset);
    right.duration = clip.duration - offset;

    // Le fondu d'entrée reste à gauche, celui de sortie à droite.
    left.props.fade_out = None;
    right.props.fade_in = None;
    clamp_fades(&mut left);
    clamp_fades(&mut right);

    let (p, l, r) = (&clip.props, &mut left.props, &mut right.props);
    (l.volume_db, r.volume_db) = p.volume_db.split_at(offset);
    (l.opacity, r.opacity) = p.opacity.split_at(offset);
    (l.transform.position, r.transform.position) = p.transform.position.split_at(offset);
    (l.transform.scale, r.transform.scale) = p.transform.scale.split_at(offset);
    (l.transform.scale_xy, r.transform.scale_xy) = p.transform.scale_xy.split_at(offset);
    (l.transform.rotation, r.transform.rotation) = p.transform.rotation.split_at(offset);
    // Effets (0.5) : chaque moitié garde la pile, keyframes coupées au même point.
    for ((whole, left), right) in p
        .effects
        .iter()
        .zip(l.effects.iter_mut())
        .zip(r.effects.iter_mut())
    {
        for (key, anim) in &whole.params {
            let (a, b) = anim.split_at(offset);
            left.params.insert(key.clone(), a);
            right.params.insert(key.clone(), b);
        }
    }
    (l.speed, r.speed) = p.speed.split_at(offset);
    // Comportements et forme (0.6) : même mouvement, même dessin de part et d'autre.
    crate::behaviors::split(&p.behaviors, &mut l.behaviors, &mut r.behaviors, offset);
    crate::masks::split(&p.masks, &mut l.masks, &mut r.masks, offset);
    if let (ClipSource::Shape(whole), ClipSource::Shape(l), ClipSource::Shape(r)) =
        (&clip.source, &mut left.source, &mut right.source)
    {
        let (a, b) = whole.split_at(offset);
        (**l, **r) = (a, b);
    }
    // Groupe (0.6-G) : ses enfants restent à la moitié gauche ; les deux moitiés gardent leur
    // durée (`manual`), sinon la gauche voudrait reprendre toute celle des enfants.
    if let (ClipSource::Group(whole), ClipSource::Group(l), ClipSource::Group(r)) =
        (&clip.source, &mut left.source, &mut right.source)
    {
        let (a, b) = whole.split_at(offset);
        (**l, **r) = (a, b);
        l.timing = crate::groups::GroupTiming::Manual;
        r.timing = crate::groups::GroupTiming::Manual;
    }
    if let (ClipSource::Text(whole), ClipSource::Text(l), ClipSource::Text(r)) =
        (&clip.source, &mut left.source, &mut right.source)
    {
        (l.reveal, r.reveal) = whole.reveal.split_at(offset);
        (l.animators, r.animators) = whole.animators.iter().map(|a| a.split_at(offset)).unzip();
        if let Some(path) = &whole.path {
            let (left_path, right_path) = path.split_at(offset);
            (l.path, r.path) = (Some(left_path), Some(right_path));
        }
        // Sous-titre (0.6.3) : les deux moitiés gardent tous les mots ; la droite les décale à
        // son début, et `captions::normalize` retire de chaque texte ceux qui sortent du clip.
        if let Some(caption) = r.caption.as_mut() {
            caption.shift(Flicks::ZERO - offset);
        }
    }
    (left, right)
}

pub(crate) fn non_negative(t: Flicks, what: &str) -> Result<Flicks, CommandError> {
    if t < Flicks::ZERO {
        return Err(CommandError::out_of_range(what, "must be >= 0"));
    }
    Ok(t)
}

/// Aligne un temps sur la frame la plus proche de la séquence.
pub fn snap(t: Flicks, fps: Rational) -> Flicks {
    Flicks::from_frame(t.to_frame_nearest(fps), fps)
}

/// Aligne un temps sur la frame précédente (ou celle-ci si déjà aligné).
pub fn snap_floor(t: Flicks, fps: Rational) -> Flicks {
    Flicks::from_frame(t.to_frame_floor(fps), fps)
}
