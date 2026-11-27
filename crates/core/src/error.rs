//! Erreurs de commande. Chaque variante a un `code` stable (sérialisé dans le champ `code`)
//! que l'UI traduit en FR/EN ; le message anglais (`Display`) sert aux logs et au LLM, qui
//! le reçoit pour corriger sa transaction (knowledge/06, boucle de l'agent).

use crate::ids::{ClipId, LinkId, MarkerId, MediaId, RangeId, SequenceId, TrackId, TransitionId};
use crate::model::PropPath;
use crate::time::Flicks;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize, Type)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum CommandError {
    #[error("sequence {sequence} not found")]
    SequenceNotFound { sequence: SequenceId },

    #[error("sequence {sequence} is the last one of the project: it cannot be deleted")]
    LastSequence { sequence: SequenceId },

    #[error("media {media} not found")]
    MediaNotFound { media: MediaId },

    #[error("media {media} has not been probed yet")]
    MediaNotReady { media: MediaId },

    #[error("track {track} not found")]
    TrackNotFound { track: TrackId },

    #[error("clip {clip} not found")]
    ClipNotFound { clip: ClipId },

    #[error("marker {marker} not found")]
    MarkerNotFound { marker: MarkerId },

    #[error("media range {range} not found")]
    RangeNotFound { range: RangeId },

    #[error("an object with id {id} already exists")]
    DuplicateId { id: String },

    #[error("track {track} is locked")]
    TrackLocked { track: TrackId },

    #[error(
        "track {track} cannot hold this kind of clip (video clips go on video tracks, audio on audio)"
    )]
    WrongTrackKind { track: TrackId },

    #[error("clip {clip} is not a {expected} clip")]
    WrongClipKind { clip: ClipId, expected: String },

    #[error("clips {a} and {b} would overlap on track {track}")]
    Overlap {
        track: TrackId,
        a: ClipId,
        b: ClipId,
    },

    #[error("no free audio track for the audio of clip {clip}: add an audio track first")]
    NoFreeAudioTrack { clip: ClipId },

    #[error("clip {clip} has no clip right next to it on that side")]
    NoNeighbor { clip: ClipId },

    #[error("{what} is out of range: {detail}")]
    OutOfRange { what: String, detail: String },

    #[error("time {time:?} is not strictly inside clip {clip}")]
    NotInsideClip { clip: ClipId, time: Flicks },

    #[error("clip {clip}: source_in + duration exceeds the media duration")]
    BeyondMediaEnd { clip: ClipId },

    #[error("property {prop:?} expects a {expected}")]
    WrongValueType { prop: PropPath, expected: String },

    #[error("property {prop:?} cannot be animated")]
    NotAnimatable { prop: PropPath },

    #[error("clip {clip} has no keyframe at {time:?} on {prop:?}")]
    KeyframeNotFound {
        clip: ClipId,
        prop: PropPath,
        time: Flicks,
    },

    #[error(
        "clips of link {link} must keep the same position and duration; include every linked clip (or unlink them first)"
    )]
    LinkDesync { link: LinkId },

    #[error("clips to link must have the same position and duration")]
    CannotLink,

    #[error("a transaction must contain at least one command")]
    EmptyTransaction,

    #[error("nothing to undo")]
    NothingToUndo,

    #[error("nothing to redo")]
    NothingToRedo,

    #[error("transition {transition} not found")]
    TransitionNotFound { transition: TransitionId },

    #[error(
        "clip {clip} has not enough media beyond its edge for this transition: the longest possible transition is {available:?} (shorten it, or trim the clips to free some media)"
    )]
    NotEnoughMaterial { clip: ClipId, available: Flicks },

    #[error("invariant violated: {detail}")]
    Invariant { detail: String },
}

impl CommandError {
    pub(crate) fn out_of_range(what: &str, detail: impl Into<String>) -> CommandError {
        CommandError::OutOfRange {
            what: what.to_owned(),
            detail: detail.into(),
        }
    }
}
