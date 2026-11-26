//! Marqueurs attachés (2026-11-26) : sur la règle (séquence) ou sur un clip.
//!
//! `Marker.time` reste le temps ABSOLU de la séquence pour tous : règle, lecteur, IA et
//! magnétisme le lisent sans rien savoir de l'ancrage. Un marqueur de clip retient en plus
//! l'instant de son média (`source_time`) : après chaque transaction, `normalize` recalcule son
//! `time` depuis la position du clip. Il suit donc le clip quand celui-ci bouge, est rogné ou
//! change de vitesse, et passe sur la moitié droite quand le clip est coupé avant lui.

use crate::error::CommandError;
use crate::ids::ClipId;
use crate::model::{Clip, Marker, MarkerAnchor, Project, Sequence};
use crate::time::Flicks;

/// Vérifie le clip d'un marqueur posé ou déplacé et retient l'instant du média
/// sous `time` (ramené dans le clip).
pub(crate) fn anchor_at_time(seq: &Sequence, marker: &mut Marker) -> Result<(), CommandError> {
    match &mut marker.anchor {
        MarkerAnchor::Sequence => {}
        MarkerAnchor::Clip { clip, source_time } => {
            let found = crate::apply::clip(seq, clip)?;
            let local = (marker.time - found.timeline_start).clamp(Flicks::ZERO, found.duration);
            *source_time = found.source_time_at(local);
            marker.time = found.timeline_start + local;
        }
    }
    Ok(())
}

/// Remet chaque marqueur de clip d'accord avec les clips après une transaction :
/// temps recalculé, marqueur retiré avec son clip. `before` est le
/// projet d'avant la transaction (pour reconnaître les morceaux nés d'une coupe).
pub(crate) fn normalize(before: &Project, project: &mut Project) {
    for index in 0..project.sequences.len() {
        let seq = &project.sequences[index];
        if seq.markers.iter().all(|m| m.anchor.is_sequence()) {
            continue;
        }
        let old = before.sequences.iter().find(|s| s.id == seq.id);
        let mut markers: Vec<Marker> = Vec::with_capacity(seq.markers.len());
        for marker in &seq.markers {
            if let Some(fixed) = follow(seq, old, marker) {
                markers.push(fixed);
            }
        }
        markers.sort_by(|a, b| (a.time, &a.id).cmp(&(b.time, &b.id)));
        // Ne toucher la séquence (copie à l'écriture) que si quelque chose a changé.
        if markers != seq.markers {
            project.sequences[index].markers = markers;
        }
    }
}

/// Le marqueur une fois son ancrage suivi, ou `None` si ce à quoi il tenait a disparu.
fn follow(seq: &Sequence, old: Option<&Sequence>, marker: &Marker) -> Option<Marker> {
    match &marker.anchor {
        MarkerAnchor::Sequence => Some(marker.clone()),
        MarkerAnchor::Clip { clip, source_time } => {
            let (track, owner) = seq
                .tracks
                .iter()
                .find_map(|t| t.clips.iter().find(|c| &c.id == clip).map(|c| (t, c)))?;
            let mut fixed = marker.clone();
            let local = owner.local_at_source(*source_time);
            if local >= Flicks::ZERO && local <= owner.duration {
                fixed.time = owner.timeline_start + local;
                return Some(fixed);
            }
            // L'instant du média n'est plus dans le clip : coupé, il est passé sur un morceau
            // NÉ de cette transaction (moitié droite d'une coupe), sinon il reste au bord.
            let piece = track.clips.iter().find(|c| {
                c.id != owner.id
                    && c.media() == owner.media()
                    && !existed(old, &c.id)
                    && shows(c, *source_time)
            });
            match piece {
                Some(piece) => {
                    fixed.time = piece.timeline_start + piece.local_at_source(*source_time);
                    fixed.anchor = MarkerAnchor::Clip {
                        clip: piece.id.clone(),
                        source_time: *source_time,
                    };
                }
                None => {
                    fixed.time = owner.timeline_start + local.clamp(Flicks::ZERO, owner.duration);
                }
            }
            Some(fixed)
        }
    }
}

fn existed(old: Option<&Sequence>, id: &ClipId) -> bool {
    old.is_some_and(|seq| {
        seq.tracks
            .iter()
            .any(|t| t.clips.iter().any(|c| &c.id == id))
    })
}

fn shows(clip: &Clip, source_time: Flicks) -> bool {
    let local = clip.local_at_source(source_time);
    local >= Flicks::ZERO && local < clip.duration
}
