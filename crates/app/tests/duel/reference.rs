//! Montage de référence fait à la main dans Bobine : la seule mesure que le juge Gemini ne peut
//! pas biaiser. On compare ce que l'agent a gardé des rushes (recouvrement des sélections) et où
//! il a coupé (écart aux coupes de la référence, en images).

use editor_core::model::{Project, Sequence, TrackKind};
use serde::{Deserialize, Serialize};

/// Un passage d'un média gardé dans le montage (secondes du média).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Passage {
    pub media: String,
    pub from_s: f64,
    pub to_s: f64,
}

/// Proximité d'un montage avec la référence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Closeness {
    /// Intersection sur union des sélections, 0 à 1.
    pub overlap: f64,
    /// Écart médian (images) entre chaque coupe de la référence et la coupe la plus proche de
    /// l'agent sur le même média ; `None` si l'agent n'a rien gardé de ce média.
    pub cut_frames: Option<f64>,
}

fn seconds(f: editor_core::Flicks) -> f64 {
    f.0 as f64 / editor_core::time::FLICKS_PER_SECOND as f64
}

/// Les passages de médias d'une séquence : pistes vidéo, sinon audio (un montage sans image).
pub fn passages(sequence: &Sequence) -> Vec<Passage> {
    let of = |kind: TrackKind| -> Vec<Passage> {
        sequence
            .tracks
            .iter()
            .filter(|t| t.kind == kind)
            .flat_map(|t| t.clips.iter())
            .filter_map(|c| {
                let media = c.media()?.0.clone();
                Some(Passage {
                    media,
                    from_s: seconds(c.source_time_at(editor_core::Flicks::ZERO)),
                    to_s: seconds(c.source_time_at(c.duration)),
                })
            })
            .collect()
    };
    let video = of(TrackKind::Video);
    if video.is_empty() {
        of(TrackKind::Audio)
    } else {
        video
    }
}

/// Union des intervalles d'un média, triés et fusionnés.
fn merged(list: &[Passage], media: &str) -> Vec<(f64, f64)> {
    let mut spans: Vec<(f64, f64)> = list
        .iter()
        .filter(|p| p.media == media)
        .map(|p| (p.from_s.min(p.to_s), p.from_s.max(p.to_s)))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in spans {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

fn length(spans: &[(f64, f64)]) -> f64 {
    spans.iter().map(|(a, b)| b - a).sum()
}

fn intersection(x: &[(f64, f64)], y: &[(f64, f64)]) -> f64 {
    let mut total = 0.0;
    for (a, b) in x {
        for (c, d) in y {
            total += (b.min(*d) - a.max(*c)).max(0.0);
        }
    }
    total
}

/// Compare les passages d'un agent à la référence ; `fps` convertit les écarts en images.
pub fn compare(agent: &[Passage], reference: &[Passage], fps: f64) -> Closeness {
    let mut media: Vec<&str> = agent
        .iter()
        .chain(reference)
        .map(|p| p.media.as_str())
        .collect();
    media.sort_unstable();
    media.dedup();
    let (mut inter, mut union) = (0.0, 0.0);
    let mut gaps: Vec<f64> = Vec::new();
    for m in media {
        let (a, r) = (merged(agent, m), merged(reference, m));
        let i = intersection(&a, &r);
        inter += i;
        union += length(&a) + length(&r) - i;
        let cuts: Vec<f64> = a.iter().flat_map(|(x, y)| [*x, *y]).collect();
        if cuts.is_empty() {
            continue;
        }
        for t in r.iter().flat_map(|(x, y)| [*x, *y]) {
            let nearest = cuts.iter().map(|c| (c - t).abs()).fold(f64::MAX, f64::min);
            gaps.push(nearest * fps);
        }
    }
    gaps.sort_by(f64::total_cmp);
    Closeness {
        overlap: if union > 0.0 { inter / union } else { 0.0 },
        cut_frames: gaps.get(gaps.len() / 2).copied(),
    }
}

/// Les passages de la séquence active d'un projet Bobine, médias renommés par `rename` (id du
/// projet vers id du banc) ; un média inconnu du banc est ignoré.
pub fn from_project(project: &Project, rename: &dyn Fn(&str) -> Option<String>) -> Vec<Passage> {
    project.active().map_or_else(Vec::new, |s| {
        passages(s)
            .into_iter()
            .filter_map(|mut p| {
                p.media = rename(&p.media)?;
                Some(p)
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(media: &str, from_s: f64, to_s: f64) -> Passage {
        Passage {
            media: media.into(),
            from_s,
            to_s,
        }
    }

    #[test]
    fn the_same_selection_overlaps_fully_with_no_cut_gap() {
        let r = [p("a", 2.0, 6.0), p("a", 10.0, 12.0)];
        let c = compare(&r, &r, 25.0);
        assert!((c.overlap - 1.0).abs() < 1e-9);
        assert_eq!(c.cut_frames, Some(0.0));
    }

    #[test]
    fn a_shifted_cut_counts_its_gap_in_frames_and_lowers_the_overlap() {
        let reference = [p("a", 2.0, 6.0)];
        let agent = [p("a", 2.0, 5.0)];
        let c = compare(&agent, &reference, 25.0);
        assert!((c.overlap - 0.75).abs() < 1e-9);
        // Coupes de la référence : 2 s (écart 0) et 6 s (écart 1 s = 25 images) ; médiane haute.
        assert_eq!(c.cut_frames, Some(25.0));
    }

    #[test]
    fn a_media_the_agent_never_used_gives_no_overlap_and_no_cut_gap() {
        let c = compare(&[p("b", 0.0, 3.0)], &[p("a", 0.0, 3.0)], 25.0);
        assert_eq!(c.overlap, 0.0);
        assert_eq!(c.cut_frames, None);
    }
}
