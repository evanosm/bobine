//! Commandes des sous-titres (0.6.3) : `AddCaptions`, `SplitCaption`, `MergeCaptions`,
//! `ShiftCaptions`, et le suivi des coupes du média sous-titré. Le modèle est dans `captions.rs`.
//! Mêmes règles qu'`apply.rs` : fonctions pures appelées par `apply_command`.

use crate::apply::{
    GraphicPlacement, active_mut, add_graphic_clip, add_track, clip, locate, remove_range, snap,
    split_clip, take_clip, track_index, update_clip,
};
use crate::captions::{self, CaptionSource, CaptionWord, MAX_WORDS};
use crate::command::*;
use crate::error::CommandError;
use crate::graphics::{TextSource, TextStyle, validate_text_style};
use crate::ids::{ClipId, MediaId};
use crate::model::{Animatable, ClipSource, Project, Sequence, TrackKind, TrackRole};
use crate::time::Flicks;

/// Sous-titres posés par une seule commande (borne dure : un projet reçu est hostile).
const MAX_ITEMS: usize = 5000;

fn bad(what: &str, detail: impl Into<String>) -> CommandError {
    CommandError::out_of_range(what, detail)
}

/// Les mots et le texte d'un sous-titre d'un clip texte, ou l'erreur « pas un sous-titre ».
fn caption_of(clip: &crate::model::Clip) -> Result<(&TextSource, &CaptionSource), CommandError> {
    match &clip.source {
        ClipSource::Text(text) => match &text.caption {
            Some(caption) => Ok((text, caption)),
            None => Err(CommandError::WrongClipKind {
                clip: clip.id.clone(),
                expected: "caption".into(),
            }),
        },
        _ => Err(CommandError::WrongClipKind {
            clip: clip.id.clone(),
            expected: "caption".into(),
        }),
    }
}

pub(crate) fn add_captions(project: &mut Project, c: &AddCaptions) -> Result<(), CommandError> {
    if c.items.is_empty() || c.items.len() > MAX_ITEMS {
        return Err(bad("items", format!("1 to {MAX_ITEMS} subtitles")));
    }
    let mut style = TextStyle::default();
    if let Some(patch) = &c.style {
        patch.apply_to(&mut style);
    }
    validate_text_style(&style).map_err(|detail| bad("style", detail))?;
    for item in &c.items {
        let words = item.caption.words.len();
        if words == 0 || words > MAX_WORDS || words != captions::tokens(&item.text).len() {
            return Err(bad("items", "one entry of caption.words per word of text"));
        }
        if item.duration <= Flicks::ZERO
            || item.caption.words.iter().any(|w| w.end < w.start)
            || item.caption.source_end < item.caption.source_start
        {
            return Err(bad("items", "durations and word times must be positive"));
        }
        if let Some(problem) = item.caption.highlight.as_ref().and_then(|h| h.problem()) {
            return Err(bad("items", problem));
        }
    }
    let seq = active_mut(project)?;
    match seq.tracks.iter().find(|t| t.id == c.track) {
        Some(t) if t.kind == TrackKind::Video && t.role == TrackRole::Captions => {}
        Some(_) => {
            return Err(CommandError::WrongTrackKind {
                track: c.track.clone(),
            });
        }
        None => {
            let new = AddTrack {
                id: c.track.clone(),
                kind: TrackKind::Video,
                // Tout en haut (index 0 = dessinée en dernier) : sous la vidéo, les sous-titres seraient cachés.
                index: Some(0),
                name: c.name.clone(),
            };
            add_track(project, &new)?;
            let index = track_index(active_mut(project)?, &c.track)?;
            if let Some(track) = active_mut(project)?.tracks.get_mut(index) {
                track.role = TrackRole::Captions;
            }
        }
    }
    for (n, item) in c.items.iter().enumerate() {
        let id = ClipId(format!("{}.{n}", c.id_prefix));
        let place = GraphicPlacement {
            id: &id,
            track: &c.track,
            at: item.at,
            duration: Some(item.duration),
            position: c.position,
            mode: EditMode::Free,
        };
        let mut text = TextSource::new(&item.text, style.clone());
        text.caption = Some(item.caption.clone());
        add_graphic_clip(project, place, ClipSource::Text(Box::new(text)))?;
    }
    Ok(())
}

pub(crate) fn split_caption(project: &mut Project, c: &SplitCaption) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let found = clip(seq, &c.clip)?;
    let (_, source) = caption_of(found)?;
    let k = c.before_word as usize;
    if k == 0 || k >= source.words.len() {
        return Err(bad("before_word", "must be between 1 and the last word"));
    }
    let gap = Flicks((source.words[k - 1].end.0 + source.words[k].start.0).div_euclid(2));
    let at = snap(found.timeline_start + gap, seq.fps);
    // Les mots qui restent à gauche sont ceux dont le milieu précède la coupe (`cut`).
    let local = at - found.timeline_start;
    let left = source.words.iter().filter(|w| middle(w) < local).count();
    if left != k {
        return Err(bad(
            "before_word",
            "the words are too close to be split here",
        ));
    }
    split_clip(
        project,
        &SplitClip {
            clip: c.clip.clone(),
            at,
            new_id: c.new_id.clone(),
        },
    )
}

fn middle(word: &CaptionWord) -> Flicks {
    Flicks((word.start.0 + word.end.0).div_euclid(2))
}

pub(crate) fn merge_captions(project: &mut Project, c: &MergeCaptions) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let (t, i) = locate(seq, &c.first)?;
    let (t2, j) = locate(seq, &c.second)?;
    if t != t2 || j != i + 1 {
        return Err(bad("second", "must follow `first` on the same track"));
    }
    if seq.tracks[t].locked {
        return Err(CommandError::TrackLocked {
            track: seq.tracks[t].id.clone(),
        });
    }
    let (first, second) = (
        seq.tracks[t].clips[i].clone(),
        seq.tracks[t].clips[j].clone(),
    );
    let (a_text, a) = caption_of(&first)?;
    let (b_text, b) = caption_of(&second)?;
    let gap = second.timeline_start - first.timeline_start;
    let mut words = a.words.clone();
    words.extend(b.words.iter().map(|w| CaptionWord {
        start: w.start + gap,
        end: w.end + gap,
    }));
    if words.len() > MAX_WORDS {
        return Err(bad("second", "too many words for one subtitle"));
    }
    let all: Vec<&str> = captions::tokens(&a_text.text)
        .into_iter()
        .chain(captions::tokens(&b_text.text))
        .map(|(_, word)| word)
        .collect();
    let mut source = a.clone();
    source.words = words;
    if a.media == b.media {
        source.source_end = b.source_end;
    }
    let text = captions::balance_lines(&all, captions::line_chars(seq.width, seq.height));
    let duration = second.end() - first.timeline_start;
    take_clip(seq, &c.second)?;
    crate::apply::update_clip(seq, &c.first, |clip| {
        clip.duration = duration;
        if let ClipSource::Text(t) = &mut clip.source {
            t.text = text;
            t.caption = Some(source);
        }
    })
}

pub(crate) fn set_caption_style(
    project: &mut Project,
    c: &SetCaptionStyle,
) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let index = track_index(seq, &c.track)?;
    let track = &seq.tracks[index];
    if track.role != TrackRole::Captions {
        return Err(CommandError::WrongTrackKind {
            track: c.track.clone(),
        });
    }
    if track.locked {
        return Err(CommandError::TrackLocked {
            track: c.track.clone(),
        });
    }
    if let Some(detail) = c.highlight.as_ref().and_then(|h| h.problem()) {
        return Err(bad("highlight", detail));
    }
    let ids: Vec<ClipId> = track.clips.iter().map(|k| k.id.clone()).collect();
    for id in &ids {
        let mut result = Ok(());
        update_clip(seq, id, |clip| {
            if let ClipSource::Text(text) = &mut clip.source
                && let Some(caption) = &mut text.caption
            {
                c.style.apply_to(&mut text.style);
                caption.highlight = c.highlight.clone();
                if let Some(position) = c.position {
                    clip.props.transform.position = Animatable::Static(position);
                }
                result = validate_text_style(&text.style).map_err(|detail| bad("style", detail));
            }
        })?;
        result?;
    }
    Ok(())
}

pub(crate) fn shift_captions(project: &mut Project, c: &ShiftCaptions) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let index = track_index(seq, &c.track)?;
    let fps = seq.fps;
    let track = &seq.tracks[index];
    if track.role != TrackRole::Captions {
        return Err(CommandError::WrongTrackKind {
            track: c.track.clone(),
        });
    }
    if track.locked {
        return Err(CommandError::TrackLocked {
            track: c.track.clone(),
        });
    }
    let delta = snap(c.delta, fps);
    if track
        .clips
        .iter()
        .any(|k| k.timeline_start + delta < Flicks::ZERO)
    {
        return Err(bad("delta", "the first subtitle would start before 0"));
    }
    let moved: Vec<_> = track
        .clips
        .iter()
        .map(|k| {
            let mut k = k.clone();
            k.timeline_start = k.timeline_start + delta;
            k
        })
        .collect();
    if let Some(track) = seq.tracks.get_mut(index) {
        track.clips = moved.into_iter().collect();
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Suivi des coupes
// ---------------------------------------------------------------------------------------

/// Les médias vus dans `[start, end)` par les clips de ces pistes (avant la coupe).
pub(crate) fn media_in_range(
    seq: &Sequence,
    tracks: &[usize],
    start: Flicks,
    end: Flicks,
) -> Vec<MediaId> {
    let mut media: Vec<MediaId> = Vec::new();
    for &t in tracks {
        for clip in seq.tracks[t].clips.iter() {
            if clip.timeline_start < end
                && clip.end() > start
                && let Some(id) = clip.media()
                && !media.contains(id)
            {
                media.push(id.clone());
            }
        }
    }
    media
}

/// La piste de sous-titres du média coupé suit la coupe : même plage retirée (et refermée si
/// `ripple`). Les pistes déjà coupées (`skip`) et les pistes verrouillées sont laissées.
#[allow(clippy::too_many_arguments)] // les mêmes paramètres que `remove_range`
pub(crate) fn follow_cut(
    seq: &mut Sequence,
    media: &[MediaId],
    skip: &[usize],
    start: Flicks,
    end: Flicks,
    prefix: &str,
    created: &mut u32,
    ripple: bool,
) -> Result<(), CommandError> {
    if media.is_empty() {
        return Ok(());
    }
    for index in 0..seq.tracks.len() {
        let track = &seq.tracks[index];
        let captions_of_media = track.role == TrackRole::Captions
            && track.clips.iter().any(|k| match &k.source {
                ClipSource::Text(t) => t
                    .caption
                    .as_ref()
                    .and_then(|c| c.media.as_ref())
                    .is_some_and(|m| media.contains(m)),
                _ => false,
            });
        if captions_of_media && !track.locked && !skip.contains(&index) {
            remove_range(seq, index, start, end, prefix, created, ripple)?;
        }
    }
    Ok(())
}
