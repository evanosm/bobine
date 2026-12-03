//! Compositions et dérush (V1, knowledge/12) : réglages de séquence modifiables à tout moment
//! (`ConformStrategy`, réalignement sur la nouvelle cadence), plusieurs séquences par projet,
//! plages marquées sur les médias (favoris, rejets, points d'entrée et de sortie).
//!
//! Mêmes règles que `apply.rs` : fonctions PURES, appelées par `apply_command`. Les invariants
//! (chevauchements, pistes verrouillées, clips liés, ids uniques) sont revérifiés en fin de
//! transaction : un changement de format qui toucherait une piste verrouillée est refusé.

use crate::apply::{active_mut, shift_keyframes, snap};
use crate::command::*;
use crate::error::CommandError;
use crate::ids::{LinkId, TrackId};
use crate::model::*;
use crate::speed::source_in_after_head_trim;
use crate::time::{Flicks, Rational};
use imbl::Vector;
use std::collections::BTreeSet;

// ---------------------------------------------------------------------------------------
// Réglages de la séquence active
// ---------------------------------------------------------------------------------------

/// Côté demandé valide (absent = inchangé) : entre 1 et `MAX_SEQUENCE_SIDE`.
fn side_ok(side: Option<u32>) -> bool {
    side.is_none_or(|s| (1..=MAX_SEQUENCE_SIDE).contains(&s))
}

pub(crate) fn set_sequence_settings(
    project: &mut Project,
    c: &SetSequenceSettings,
) -> Result<(), CommandError> {
    if !side_ok(c.width) || !side_ok(c.height) {
        return Err(CommandError::out_of_range(
            "size",
            format!("width and height must be between 1 and {MAX_SEQUENCE_SIDE}"),
        ));
    }
    if let Some(fps) = c.fps
        && Rational::new(fps.num, fps.den).is_none()
    {
        return Err(CommandError::out_of_range(
            "fps",
            "numerator and denominator must be > 0",
        ));
    }
    // Les infos des médias servent à recalculer l'échelle des clips : copiées avant d'emprunter
    // la séquence en écriture (Rust interdit de lire `project` pendant qu'on modifie une de
    // ses parties).
    let media = project.media.clone();
    let seq = active_mut(project)?;
    let old_size = (seq.width, seq.height);
    let old_fps = seq.fps;

    if c.width.is_some() || c.height.is_some() || c.fps.is_some() {
        seq.auto_settings = false; // réglage manuel : on n'écrase plus avec le premier clip
    }
    seq.width = c.width.unwrap_or(seq.width);
    seq.height = c.height.unwrap_or(seq.height);
    seq.fps = c.fps.unwrap_or(seq.fps);
    if let Some(auto) = c.auto_settings {
        seq.auto_settings = auto;
    }
    if let Some(micro_fades) = c.micro_fades {
        seq.micro_fades = micro_fades;
    }

    let new_size = (seq.width, seq.height);
    if new_size != old_size {
        conform_size(seq, &media, old_size, c.conform.unwrap_or_default());
    }
    // `Rational` n'est pas normalisé (60/2 et 30/1) : on compare les valeurs.
    if !same_rate(seq.fps, old_fps) {
        conform_frame_rate(seq, &media);
    }
    Ok(())
}

fn same_rate(a: Rational, b: Rational) -> bool {
    u64::from(a.num) * u64::from(b.den) == u64::from(b.num) * u64::from(a.den)
}

/// Facteur de mise à l'échelle de l'ANCIEN cadre dans le nouveau, selon la stratégie.
fn frame_factor(old: (u32, u32), new: (u32, u32), strategy: ConformStrategy) -> f32 {
    let (rx, ry) = (
        new.0 as f32 / old.0.max(1) as f32,
        new.1 as f32 / old.1.max(1) as f32,
    );
    match strategy {
        ConformStrategy::Fit => rx.min(ry),
        ConformStrategy::Fill => rx.max(ry),
        ConformStrategy::KeepPixelSize => 1.0,
    }
}

/// Échelle « ajustée au cadre » d'une source (même règle que le rendu, `layer_matrix`) : à
/// l'échelle 1, un clip est ajusté au cadre. Changer la taille du cadre change donc cette
/// base, et il faut la compenser.
pub(crate) fn fit_scale(frame: (u32, u32), source: (u32, u32)) -> f32 {
    let (cw, ch) = (frame.0.max(1) as f32, frame.1.max(1) as f32);
    let (sw, sh) = (source.0.max(1) as f32, source.1.max(1) as f32);
    (cw / sw).min(ch / sh)
}

/// Adapte les clips vidéo à un nouveau cadre. Chaque point d'un clip, en pixels de séquence
/// depuis le centre, est multiplié par `f` (le facteur de l'ancien cadre dans le nouveau) :
/// l'image d'ensemble est mise à l'échelle comme un tout, rotation et ancre comprises.
///
/// Avec la formule du rendu (`w = position + fit·ancre + R·fit·échelle·(l − ancre)`) :
/// `échelle' = échelle · f · fit_avant / fit_après` et
/// `position' = f · position + (f · fit_avant − fit_après) · ancre`.
fn conform_size(
    seq: &mut Sequence,
    media: &Vector<MediaAsset>,
    old: (u32, u32),
    strategy: ConformStrategy,
) {
    let new = (seq.width, seq.height);
    let f = frame_factor(old, new, strategy);
    for track in seq.tracks.iter_mut() {
        if track.kind != TrackKind::Video {
            continue;
        }
        for clip in track.clips.iter_mut() {
            // Texte et forme (V3) : taille en pixels de séquence, pas d'ajustement au cadre
            // (base 1 avant comme après).
            let (before, after) = if clip.is_graphic() {
                (1.0, 1.0)
            } else {
                let Some(info) = media
                    .iter()
                    .find(|m| Some(&m.id) == clip.media())
                    .and_then(|m| m.info.as_ref())
                else {
                    continue; // média pas encore analysé : pas de taille connue, rien à adapter
                };
                let source = (info.width, info.height);
                (fit_scale(old, source), fit_scale(new, source))
            };
            let ratio = f * before / after;
            let anchor = clip.props.transform.anchor;
            let shift = f * before - after;
            let t = &mut clip.props.transform;
            t.scale = t.scale.mapped(|s| s * ratio);
            t.position = t.position.mapped(|p| Vec2 {
                x: f * p.x + shift * anchor.x,
                y: f * p.y + shift * anchor.y,
            });
        }
    }
}

/// Réaligne les coupes sur la nouvelle grille d'images (la cadence vient de changer).
/// Chaque début et fin de clip garde sa position en temps, puis va à l'image la plus proche.
/// Fonction monotone : deux clips qui se suivaient sans se chevaucher ne se chevauchent pas.
fn conform_frame_rate(seq: &mut Sequence, media: &Vector<MediaAsset>) {
    let fps = seq.fps;
    let one_frame = Flicks::from_frame(1, fps);
    for track in seq.tracks.iter_mut() {
        for clip in track.clips.iter_mut() {
            let start = snap(clip.timeline_start, fps);
            let mut end = snap(clip.end(), fps);
            if end <= start {
                end = start + one_frame; // jamais de clip vide
            }
            // Le contenu suit le début : on montre la même image au même instant (selon la
            // vitesse du clip, V4), puis la fin va à sa nouvelle place.
            let delta = start - clip.timeline_start;
            clip.source_in = source_in_after_head_trim(clip, delta).max(Flicks::ZERO);
            clip.timeline_start = start;
            clip.duration = clip.duration - delta;
            shift_keyframes(clip, Flicks::ZERO - delta);
            let duration = end - start;
            clip.duration = duration;
            if let Some(info) = media
                .iter()
                .find(|m| Some(&m.id) == clip.media())
                .and_then(|m| m.info.as_ref())
                && info.kind != MediaKind::Image
                && (clip.material_range().0 < Flicks::ZERO
                    || clip.material_range().1 > info.duration)
            {
                // Arrondi vers le bas : jamais au-delà de la fin du média.
                let room = clip
                    .props
                    .speed
                    .local_for_offset_floor(clip.room_ahead(info.duration));
                clip.duration = Flicks::from_frame(room.to_frame_floor(fps), fps).max(one_frame);
            }
            crate::fades::clamp_fades(clip);
        }
    }
    for marker in seq.markers.iter_mut() {
        marker.time = snap(marker.time, fps);
        if marker.duration > Flicks::ZERO {
            marker.duration = snap(marker.duration, fps).max(one_frame);
        }
    }
}

/// Nombre de coupes (débuts et fins de clips, comptés une fois par instant) qui bougeront si
/// la séquence passe à `fps`. Le dialogue « Réglages de la composition » l'annonce.
pub fn moved_cuts(seq: &Sequence, fps: Rational) -> u32 {
    let cuts: BTreeSet<Flicks> = seq
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .flat_map(|c| [c.timeline_start, c.end()])
        .collect();
    cuts.into_iter().filter(|t| snap(*t, fps) != *t).count() as u32
}

// ---------------------------------------------------------------------------------------
// Plusieurs séquences (compositions)
// ---------------------------------------------------------------------------------------

fn sequence_index(project: &Project, id: &crate::ids::SequenceId) -> Result<usize, CommandError> {
    project
        .sequences
        .iter()
        .position(|s| &s.id == id)
        .ok_or_else(|| CommandError::SequenceNotFound {
            sequence: id.clone(),
        })
}

fn valid_name(name: &str) -> Result<String, CommandError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CommandError::out_of_range("name", "must not be empty"));
    }
    Ok(name.to_owned())
}

pub(crate) fn create_sequence(
    project: &mut Project,
    c: &CreateSequence,
) -> Result<(), CommandError> {
    if project.sequences.iter().any(|s| s.id == c.id) {
        return Err(CommandError::DuplicateId { id: c.id.0.clone() });
    }
    let custom = c.width.is_some() || c.height.is_some() || c.fps.is_some();
    let defaults = &project.settings;
    let fps = c.fps.unwrap_or(defaults.fps);
    if !side_ok(c.width) || !side_ok(c.height) || Rational::new(fps.num, fps.den).is_none() {
        return Err(CommandError::out_of_range(
            "settings",
            format!("width and height must be between 1 and {MAX_SEQUENCE_SIDE}, fps > 0"),
        ));
    }
    let track = |suffix: &str, kind, name: &str| Track {
        id: TrackId::new(c.id.derive(suffix).0),
        kind,
        name: name.to_owned(),
        muted: false,
        solo: false,
        locked: false,
        volume_db: 0.0,
        pan: 0.0,
        role: Default::default(),
        ducking: Default::default(),
        clips: Vector::new(),
        transitions: Vec::new(),
        effects: Vec::new(),
    };
    let sequence = Sequence {
        id: c.id.clone(),
        name: valid_name(&c.name)?,
        width: c.width.unwrap_or(defaults.width),
        height: c.height.unwrap_or(defaults.height),
        fps,
        sample_rate: defaults.sample_rate,
        auto_settings: !custom,
        tracks: Vector::from(vec![
            track("v1", TrackKind::Video, "V1"),
            track("a1", TrackKind::Audio, "A1"),
        ]),
        markers: Vec::new(),
        micro_fades: true,
    };
    project.sequences.push_back(sequence);
    project.active_sequence = c.id.clone();
    Ok(())
}

pub(crate) fn rename_sequence(
    project: &mut Project,
    c: &RenameSequence,
) -> Result<(), CommandError> {
    let index = sequence_index(project, &c.sequence)?;
    let name = valid_name(&c.name)?;
    if let Some(seq) = project.sequences.get_mut(index) {
        seq.name = name;
    }
    Ok(())
}

pub(crate) fn duplicate_sequence(
    project: &mut Project,
    c: &DuplicateSequence,
) -> Result<(), CommandError> {
    let index = sequence_index(project, &c.sequence)?;
    let original = project.sequences[index].clone();
    // Tous les ids de la copie sont dérivés de `new_id` : déterministe, et uniques tant que
    // les ids d'origine le sont (vérifié par les invariants).
    let prefix = c.new_id.clone();
    let mut copy = original.clone();
    copy.id = prefix.clone();
    copy.name = match &c.name {
        Some(name) => valid_name(name)?,
        None => format!("{} (copy)", original.name),
    };
    for track in copy.tracks.iter_mut() {
        track.id = TrackId::new(prefix.derive(&track.id).0);
        for clip in track.clips.iter_mut() {
            clip.id = crate::ids::ClipId::new(prefix.derive(&clip.id).0);
            clip.link = clip.link.as_ref().map(|l| LinkId::new(prefix.derive(l).0));
            // Parenté (0.5) : le parent est dans la copie, sous son id dérivé.
            clip.props.parent =
                (clip.props.parent.as_ref()).map(|p| crate::ids::ClipId::new(prefix.derive(p).0));
            // Masques qui suivent un clip (2026-11-30) : la copie de ce clip.
            for mask in clip.props.masks.iter_mut() {
                mask.parent =
                    (mask.parent.as_ref()).map(|p| crate::ids::ClipId::new(prefix.derive(p).0));
            }
        }
        // Transitions (V4) : leur id et les clips qu'elles relient suivent la copie.
        for transition in track.transitions.iter_mut() {
            transition.id = crate::ids::TransitionId::new(prefix.derive(&transition.id).0);
            transition.from = crate::ids::ClipId::new(prefix.derive(&transition.from).0);
            transition.to = crate::ids::ClipId::new(prefix.derive(&transition.to).0);
        }
    }
    for marker in copy.markers.iter_mut() {
        marker.id = crate::ids::MarkerId::new(prefix.derive(&marker.id).0);
        // Un marqueur de clip suit la copie de son clip.
        if let MarkerAnchor::Clip { clip, .. } = &mut marker.anchor {
            *clip = crate::ids::ClipId::new(prefix.derive(&*clip).0);
        }
    }
    project.sequences.insert(index + 1, copy);
    project.active_sequence = prefix;
    Ok(())
}

pub(crate) fn set_active_sequence(
    project: &mut Project,
    c: &SetActiveSequence,
) -> Result<(), CommandError> {
    sequence_index(project, &c.sequence)?;
    project.active_sequence = c.sequence.clone();
    Ok(())
}

pub(crate) fn delete_sequence(
    project: &mut Project,
    c: &DeleteSequence,
) -> Result<(), CommandError> {
    let index = sequence_index(project, &c.sequence)?;
    if project.sequences.len() <= 1 {
        return Err(CommandError::LastSequence {
            sequence: c.sequence.clone(),
        });
    }
    project.sequences.remove(index);
    if project.active_sequence == c.sequence {
        // L'onglet de droite prend sa place, sinon celui de gauche (c'était le dernier).
        let next = index.min(project.sequences.len() - 1);
        project.active_sequence = project.sequences[next].id.clone();
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Plages marquées sur les médias (dérush)
// ---------------------------------------------------------------------------------------

pub(crate) fn set_media_range(
    project: &mut Project,
    c: &SetMediaRange,
) -> Result<(), CommandError> {
    let asset = project
        .media
        .iter_mut()
        .find(|m| m.id == c.media)
        .ok_or_else(|| CommandError::MediaNotFound {
            media: c.media.clone(),
        })?;
    if c.start < Flicks::ZERO || c.end <= c.start {
        return Err(CommandError::out_of_range(
            "range",
            "start must be >= 0 and end after start",
        ));
    }
    if let Some(info) = &asset.info
        && info.kind != MediaKind::Image
        && c.end > info.duration
    {
        return Err(CommandError::out_of_range(
            "range",
            "end is after the end of the media",
        ));
    }
    // Une seule plage « marquée » (points I/O) par média : la nouvelle remplace l'ancienne.
    asset
        .ranges
        .retain(|r| r.id != c.id && !(c.kind == MediaRangeKind::Marked && r.kind == c.kind));
    asset.ranges.push(MediaRange {
        id: c.id.clone(),
        kind: c.kind,
        start: c.start,
        end: c.end,
        label: c.label.clone().unwrap_or_default(),
        group: c.group.clone(),
        by_ai: c.by_ai,
    });
    asset
        .ranges
        .sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
    Ok(())
}

pub(crate) fn remove_media_range(
    project: &mut Project,
    c: &RemoveMediaRange,
) -> Result<(), CommandError> {
    let asset = project
        .media
        .iter_mut()
        .find(|m| m.id == c.media)
        .ok_or_else(|| CommandError::MediaNotFound {
            media: c.media.clone(),
        })?;
    let before = asset.ranges.len();
    asset.ranges.retain(|r| r.id != c.id);
    if asset.ranges.len() == before {
        return Err(CommandError::RangeNotFound {
            range: c.id.clone(),
        });
    }
    Ok(())
}
