//! Invariants du modèle, vérifiés après CHAQUE transaction (knowledge/02).
//!
//! Si une transaction laisse le projet dans un état qui viole l'un d'eux, elle est refusée
//! en bloc et le projet reste tel qu'il était. Le test de propriétés (`tests/properties.rs`)
//! vérifie qu'aucune suite de commandes aléatoires ne peut les contourner.

use crate::crop::validate_crop;
use crate::error::CommandError;
use crate::graphics::validate_text_style;
use crate::ids::LinkId;
use crate::model::*;
use crate::speed::Speed;
use crate::time::Flicks;
use std::collections::{HashMap, HashSet};

/// Vérifie `after`. `before` sert à repérer les pistes verrouillées qui auraient changé.
pub fn check(before: &Project, after: &Project) -> Result<(), CommandError> {
    unique_ids(after)?;
    active_sequence_exists(after)?;
    for media in after.media.iter() {
        media_ranges_valid(media)?;
        fingerprint_is_a_file_name(media)?;
        if let Some(problem) = crate::svg::media_problem(media) {
            return Err(invariant(problem));
        }
        if let Some(problem) = crate::composition::media_problem(media) {
            return Err(invariant(problem));
        }
    }
    for seq in after.sequences.iter() {
        for track in seq.tracks.iter() {
            clips_sorted_without_overlap(track)?;
            for clip in track.clips.iter() {
                clip_is_valid(after, clip)?;
                // Objet nul et parenté (0.5) : nul sur une piste vidéo, parent sain.
                if clip.is_null() && track.kind != TrackKind::Video {
                    return Err(invariant(format!(
                        "null {} is not on a video track",
                        clip.id
                    )));
                }
                if let Some(problem) = crate::parenting::chain_problem(seq, clip) {
                    return Err(invariant(problem));
                }
                // Animateurs et tracé d'un texte (0.3).
                if let crate::model::ClipSource::Text(text) = &clip.source
                    && let Some(problem) = crate::text_animators::animators_problem(&text.animators)
                        .or_else(|| {
                            text.path
                                .as_ref()
                                .and_then(crate::text_animators::path_problem)
                        })
                {
                    return Err(invariant(format!("clip {}: {problem}", clip.id)));
                }
                // Pile d'effets (0.5) : bornée et valide, sur une piste vidéo seulement.
                if !clip.props.effects.is_empty() {
                    let problem = if clip.is_null() {
                        Some("a null object has no effects".to_owned())
                    } else if track.kind == TrackKind::Video {
                        crate::clip_effects::stack_problem(&clip.props.effects)
                    } else {
                        Some("effects are only allowed on video tracks".to_owned())
                    };
                    if let Some(problem) = problem {
                        return Err(invariant(format!("clip {}: {problem}", clip.id)));
                    }
                }
                // 0.6 : formes, comportements, caméra, calques d'effets (un domaine = un appel).
                if let Some(problem) = motion_design_problem(seq, track, clip) {
                    return Err(invariant(format!("clip {}: {problem}", clip.id)));
                }
                // Calque d'un SVG (0.6-D) : sur un média vectoriel, dans ses calques.
                if let Some(problem) = crate::svg::clip_layer_problem(after, clip) {
                    return Err(invariant(problem));
                }
                // Réglages d'une composition (0.9) : sur une composition, valides.
                if let Some(problem) = crate::composition::clip_values_problem(after, clip) {
                    return Err(invariant(problem));
                }
            }
            // Effets de piste (0.6).
            if let Some(problem) = crate::layer_effects::track_problem(track) {
                return Err(invariant(problem));
            }
            // Transitions (V4) : sur une coupe, une par coupe, avec assez de matière.
            crate::transitions::check_track(after, track).map_err(invariant)?;
        }
        links_are_in_sync(seq)?;
        // Groupes (0.6-G) : enfants, profondeur, valeurs de la mise en page.
        if let Some(problem) = crate::groups::sequence_problem(seq) {
            return Err(invariant(problem));
        }
        markers_sorted(seq)?;
        locked_tracks_unchanged(before, seq)?;
    }
    Ok(())
}

/// Les règles des domaines de la 0.6 pour un clip reçu ou modifié.
fn motion_design_problem(
    seq: &crate::model::Sequence,
    track: &crate::model::Track,
    clip: &crate::model::Clip,
) -> Option<String> {
    use crate::model::ClipSource;
    let on_video = track.kind == TrackKind::Video;
    let new_kind = matches!(
        clip.source,
        ClipSource::Shape(_) | ClipSource::Camera | ClipSource::Adjustment
    );
    if new_kind && !on_video {
        return Some("shapes, cameras and effect layers are on video tracks".into());
    }
    if !clip.props.behaviors.is_empty() && !on_video {
        return Some("behaviors are only allowed on video tracks".into());
    }
    if let ClipSource::Shape(shape) = &clip.source
        && let Some(problem) = crate::shapes::shape_problem(shape)
    {
        return Some(problem);
    }
    crate::behaviors::list_problem(&clip.props.behaviors)
        .or_else(|| crate::masks::clip_problem(on_video, clip))
        .or_else(|| {
            (clip.props.masks.iter())
                .filter_map(|m| m.parent.as_ref())
                .find_map(|p| crate::masks::follow_problem(seq, &clip.id, p))
        })
        .or_else(|| crate::camera::clip_problem(seq, track, clip))
        .or_else(|| crate::layer_effects::adjustment_problem(clip))
}

fn unique_ids(project: &Project) -> Result<(), CommandError> {
    // Un seul ensemble pour tous les types : deux objets ne partagent jamais un id,
    // ce qui simplifie le journal et la future collaboration.
    let mut seen: HashSet<&str> = HashSet::new();
    for media in project.media.iter() {
        first_time(&mut seen, &media.id.0)?;
        for range in &media.ranges {
            first_time(&mut seen, &range.id.0)?;
        }
    }
    for seq in project.sequences.iter() {
        first_time(&mut seen, &seq.id.0)?;
        for track in seq.tracks.iter() {
            first_time(&mut seen, &track.id.0)?;
            for clip in track.clips.iter() {
                first_time(&mut seen, &clip.id.0)?;
            }
            for transition in &track.transitions {
                first_time(&mut seen, &transition.id.0)?;
            }
        }
        for marker in &seq.markers {
            first_time(&mut seen, &marker.id.0)?;
        }
    }
    Ok(())
}

// `'a` dit au compilateur que les chaînes rangées dans `seen` vivent aussi longtemps que le
// projet qu'on parcourt : on peut donc les stocker sans les copier.
fn first_time<'a>(seen: &mut HashSet<&'a str>, id: &'a str) -> Result<(), CommandError> {
    if !seen.insert(id) {
        return Err(CommandError::DuplicateId { id: id.to_owned() });
    }
    Ok(())
}

fn clips_sorted_without_overlap(track: &Track) -> Result<(), CommandError> {
    for (a, b) in track.clips.iter().zip(track.clips.iter().skip(1)) {
        if b.timeline_start < a.end() {
            return Err(CommandError::Overlap {
                track: track.id.clone(),
                a: a.id.clone(),
                b: b.id.clone(),
            });
        }
    }
    Ok(())
}

fn clip_is_valid(project: &Project, clip: &Clip) -> Result<(), CommandError> {
    if clip.duration <= Flicks::ZERO {
        return Err(invariant(format!("clip {} has no duration", clip.id)));
    }
    if clip.timeline_start < Flicks::ZERO {
        return Err(CommandError::out_of_range(
            "timeline_start",
            format!("clip {} starts before 0", clip.id),
        ));
    }
    // Clip inversé (E1) : sa matière finit à `source_in`, elle commence `span` plus tôt.
    if clip.source_in < Flicks::ZERO || clip.material_range().0 < Flicks::ZERO {
        return Err(CommandError::out_of_range(
            "source_in",
            format!("clip {} starts before its media", clip.id),
        ));
    }
    v4_props_valid(clip)?;
    let media = match &clip.source {
        ClipSource::Media { id } => id,
        // Texte (V3) : pas de fichier, mais un style valide.
        ClipSource::Text(text) => {
            validate_text_style(&text.style)
                .map_err(|d| invariant(format!("clip {}: {d}", clip.id)))?;
            if let Some(problem) = crate::captions::problem(text) {
                return Err(invariant(format!("clip {}: {problem}", clip.id)));
            }
            return keyframes_valid(clip);
        }
        // Objet nul (0.5) : ni fichier ni style.
        // Objet nul (0.5), forme, caméra, calque d'effets (0.6) : pas de fichier ; la forme est
        // vérifiée par `motion_design_problem`.
        ClipSource::Null
        | ClipSource::Shape(_)
        | ClipSource::Camera
        | ClipSource::Adjustment
        | ClipSource::Group(_) => {
            return keyframes_valid(clip);
        }
    };
    let asset = project
        .asset(media)
        .ok_or_else(|| CommandError::MediaNotFound {
            media: media.clone(),
        })?;
    // Une image fixe n'a pas de durée propre : on peut l'étirer à volonté. La matière lue
    // dépend de la vitesse (V4).
    if let Some(info) = &asset.info
        && info.kind != MediaKind::Image
        && (clip.material_range().1 > info.duration
            || (clip.props.speed == Speed::Freeze && clip.source_in >= info.duration))
    {
        return Err(CommandError::BeyondMediaEnd {
            clip: clip.id.clone(),
        });
    }
    keyframes_valid(clip)
}

/// Fondus, vitesse, recadrage et incrustation (V4).
fn v4_props_valid(clip: &Clip) -> Result<(), CommandError> {
    let p = &clip.props;
    let (fade_in, fade_out) = clip.fade_lengths();
    if fade_in + fade_out > clip.duration {
        return Err(invariant(format!(
            "clip {}: fade_in + fade_out exceed its duration",
            clip.id
        )));
    }
    p.speed
        .validate()
        .map_err(|d| invariant(format!("clip {}: {d}", clip.id)))?;
    if clip.is_graphic() && clip.is_retimed() {
        return Err(invariant(format!(
            "clip {}: only media clips have a speed",
            clip.id
        )));
    }
    validate_crop(&p.crop).map_err(|d| invariant(format!("clip {}: {d}", clip.id)))?;
    if !(0.0..=1.0).contains(&p.clean_voice) {
        return Err(invariant(format!(
            "clip {}: clean_voice must be between 0 and 1",
            clip.id
        )));
    }
    Ok(())
}

fn keyframes_valid(clip: &Clip) -> Result<(), CommandError> {
    fn sorted<T>(anim: &Animatable<T>) -> bool {
        match anim {
            Animatable::Static(_) => true,
            Animatable::Keyframed(keys) => {
                !keys.is_empty()
                    && keys
                        .iter()
                        .zip(keys.iter().skip(1))
                        .all(|(a, b)| a.time < b.time)
            }
        }
    }
    let p = &clip.props;
    let ok = sorted(&p.volume_db)
        && sorted(&p.opacity)
        && sorted(&p.transform.position)
        && sorted(&p.transform.scale)
        && sorted(&p.transform.scale_xy)
        && sorted(&p.transform.rotation)
        && match &clip.source {
            ClipSource::Text(text) => sorted(&text.reveal),
            _ => true,
        };
    if !ok {
        return Err(invariant(format!(
            "clip {} has unsorted or empty keyframes",
            clip.id
        )));
    }
    if let Some(problem) = crate::keyframes::easings_problem(clip) {
        return Err(invariant(format!("clip {}: {problem}", clip.id)));
    }
    // Tangentes spatiales (0.6) : bornées sur la position, absentes de l'échelle non uniforme
    // (les autres vecteurs ne passent par aucune commande qui en pose ; non finies, elles
    // comptent pour nulles au rendu).
    if let Animatable::Keyframed(keys) = &p.transform.position
        && let Some(problem) = keys
            .iter()
            .find_map(|k| k.tangents.and_then(crate::keyframes::tangents_problem))
    {
        return Err(invariant(format!("clip {}: {problem}", clip.id)));
    }
    if let Animatable::Keyframed(keys) = &p.transform.scale_xy
        && keys.iter().any(|k| k.tangents.is_some())
    {
        return Err(invariant(format!(
            "clip {}: only position keyframes have tangents",
            clip.id
        )));
    }
    Ok(())
}

/// Les clips d'un même lien ont toujours la même position et la même durée.
fn links_are_in_sync(seq: &Sequence) -> Result<(), CommandError> {
    let mut spans: HashMap<&LinkId, (Flicks, Flicks)> = HashMap::new();
    for clip in seq.tracks.iter().flat_map(|t| t.clips.iter()) {
        if let Some(link) = &clip.link {
            let span = (clip.timeline_start, clip.duration);
            if *spans.entry(link).or_insert(span) != span {
                return Err(CommandError::LinkDesync { link: link.clone() });
            }
        }
    }
    Ok(())
}

fn markers_sorted(seq: &Sequence) -> Result<(), CommandError> {
    let sorted = seq
        .markers
        .iter()
        .zip(seq.markers.iter().skip(1))
        .all(|(a, b)| a.time <= b.time);
    if !sorted {
        return Err(invariant("markers are not sorted by time".into()));
    }
    // Un marqueur de clip tient à un clip de cette séquence (projet reçu compris).
    for marker in &seq.markers {
        let attached = match &marker.anchor {
            MarkerAnchor::Sequence => true,
            MarkerAnchor::Clip { clip, .. } => seq
                .tracks
                .iter()
                .any(|t| t.clips.iter().any(|c| &c.id == clip)),
        };
        if !attached {
            return Err(invariant(format!(
                "marker {} is attached to nothing in its sequence",
                marker.id
            )));
        }
    }
    Ok(())
}

/// Une piste verrouillée avant ET après la transaction ne doit pas avoir changé de contenu.
fn locked_tracks_unchanged(before: &Project, seq: &Sequence) -> Result<(), CommandError> {
    let Some(old_seq) = before.sequences.iter().find(|s| s.id == seq.id) else {
        return Ok(());
    };
    for track in seq.tracks.iter().filter(|t| t.locked) {
        let old = old_seq.tracks.iter().find(|t| t.id == track.id);
        if let Some(old) = old
            && old.locked
            && (old.clips != track.clips
                || old.transitions != track.transitions
                || old.effects != track.effects)
        {
            return Err(CommandError::TrackLocked {
                track: track.id.clone(),
            });
        }
    }
    // Une piste verrouillée ne peut pas non plus disparaître.
    for old in old_seq.tracks.iter().filter(|t| t.locked) {
        if !seq.tracks.iter().any(|t| t.id == old.id) {
            return Err(CommandError::TrackLocked {
                track: old.id.clone(),
            });
        }
    }
    Ok(())
}

fn active_sequence_exists(project: &Project) -> Result<(), CommandError> {
    if project.active().is_none() {
        return Err(CommandError::SequenceNotFound {
            sequence: project.active_sequence.clone(),
        });
    }
    Ok(())
}

/// Plages d'un média (V1) : triées, non vides, dans le média, une seule plage « marquée ».
/// L'empreinte sert de nom de fichier dans le cache : jamais de `/`, `\`, `.` (donc ni `..`
/// ni chemin absolu), qu'elle vienne d'un projet partagé ou d'un client MCP. Format réel :
/// `"<taille>-<hash hexadécimal>"` (`editor_media::fingerprint`).
fn fingerprint_is_a_file_name(media: &MediaAsset) -> Result<(), CommandError> {
    let safe = media.fingerprint.len() <= 128
        && media
            .fingerprint
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if safe {
        Ok(())
    } else {
        Err(invariant(format!(
            "media {} has an invalid fingerprint (letters, digits, - and _ only)",
            media.id
        )))
    }
}

fn media_ranges_valid(media: &MediaAsset) -> Result<(), CommandError> {
    let sorted = media
        .ranges
        .iter()
        .zip(media.ranges.iter().skip(1))
        .all(|(a, b)| a.start <= b.start);
    let marked = media
        .ranges
        .iter()
        .filter(|r| r.kind == MediaRangeKind::Marked)
        .count();
    let inside = media.ranges.iter().all(|r| {
        r.start >= Flicks::ZERO
            && r.end > r.start
            && media
                .info
                .as_ref()
                .is_none_or(|i| i.kind == MediaKind::Image || r.end <= i.duration)
    });
    if !sorted || marked > 1 || !inside {
        return Err(invariant(format!("invalid ranges on media {}", media.id)));
    }
    Ok(())
}

fn invariant(detail: String) -> CommandError {
    CommandError::Invariant { detail }
}
