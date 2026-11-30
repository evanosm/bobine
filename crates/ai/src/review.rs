//! Autocritique (décision de l'utilisateur du 2026-11-27) : avant que l'utilisateur voie une
//! proposition, Bob relit ce qu'elle produit. Ce module calcule en local, sans appel au modèle,
//! un rapport du résultat : durée, chaque raccord de coupe avec les mots de part et d'autre
//! (coupe dans un mot, au milieu d'une phrase) et les textes ajoutés. Bob le compare à la
//! demande, puis confirme avec un message pour l'utilisateur ou corrige une fois.

use crate::transcript::{Transcript, Word};
use editor_core::Flicks;
use editor_core::graphics::TextSource;
use editor_core::keyframes;
use editor_core::model::{Clip, ClipSource, Project, PropPath, TrackKind};
use editor_core::time::FLICKS_PER_SECOND;

/// Raccords listés au plus (les suspects d'abord).
const MAX_JOINS: usize = 15;
/// Mots montés de part et d'autre d'un raccord.
const CONTEXT_WORDS: usize = 6;
/// Tolérance d'un bord de coupe dans un mot, en secondes (imprécision de Whisper).
const WORD_MARGIN: f64 = 0.04;

fn seconds(t: Flicks) -> f64 {
    t.0 as f64 / FLICKS_PER_SECOND as f64
}

/// `m:ss` (ou `h:mm:ss`) : ce que lit un humain.
pub fn clock(t: Flicks) -> String {
    let total = seconds(t).max(0.0).round() as i64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn ends_sentence(word: &str) -> bool {
    word.trim_end().ends_with(['.', '!', '?', '…', '»', '"'])
}

fn joined(words: &[&Word]) -> String {
    words
        .iter()
        .map(|w| w.text.trim())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Un bord de clip à `at` (secondes dans le média) : mot coupé, phrase interrompue.
struct Edge<'a> {
    before: Vec<&'a Word>,
    after: Vec<&'a Word>,
    inside: Option<&'a Word>,
}

fn edge(words: &[Word], at: f64) -> Edge<'_> {
    let inside = words
        .iter()
        .find(|w| w.start + WORD_MARGIN < at && at < w.end - WORD_MARGIN);
    let split = words.partition_point(|w| w.start < at);
    let from = split.saturating_sub(CONTEXT_WORDS);
    Edge {
        before: words[from..split].iter().collect(),
        after: words[split..].iter().take(CONTEXT_WORDS).collect(),
        inside,
    }
}

/// Une ligne du rapport : position sur la timeline, ce qu'on entend, ce qui cloche.
struct Line {
    at: Flicks,
    text: String,
    flags: Vec<String>,
}

/// Clips média de la séquence active, un par groupe lié, dans l'ordre de la timeline.
fn media_clips(project: &Project) -> Vec<&Clip> {
    let mut clips: Vec<&Clip> = Vec::new();
    if let Some(sequence) = project.active() {
        for track in &sequence.tracks {
            for clip in &track.clips {
                let linked_known = clip.link.is_some() && clips.iter().any(|c| c.link == clip.link);
                if clip.media().is_some() && clip.enabled && !linked_known {
                    clips.push(clip);
                }
            }
        }
    }
    clips.sort_by_key(|c| c.timeline_start);
    clips
}

fn joins(project: &Project, transcript: &dyn Fn(&str) -> Option<Transcript>) -> Vec<Line> {
    let clips = media_clips(project);
    let mut lines = Vec::new();
    for (i, clip) in clips.iter().enumerate() {
        let Some(media) = clip.media() else { continue };
        let Some(text) = transcript(&media.0) else {
            continue;
        };
        let words = text.words();
        let (from, to) = clip.material_range();
        let previous = i.checked_sub(1).map(|p| clips[p]);
        // Raccord : ce clip suit directement le précédent sur la timeline.
        let follows = previous.is_some_and(|p| p.end() == clip.timeline_start);
        let start = edge(&words, seconds(from));
        let mut flags = Vec::new();
        if let Some(w) = start.inside {
            flags.push(format!("starts inside the word «{}»", w.text.trim()));
        }
        if start.before.last().is_some_and(|w| !ends_sentence(&w.text)) {
            flags.push("starts mid-sentence".into());
        }
        if follows && let Some(p) = previous {
            let (_, p_to) = p.material_range();
            let p_words = p.media().and_then(|m| transcript(&m.0)).map(|t| t.words());
            if let Some(p_words) = &p_words {
                let end = edge(p_words, seconds(p_to));
                if let Some(w) = end.inside {
                    flags.push(format!(
                        "previous clip ends inside the word «{}»",
                        w.text.trim()
                    ));
                }
                if end.before.last().is_some_and(|w| !ends_sentence(&w.text)) {
                    flags.push("previous clip ends mid-sentence".into());
                }
                lines.push(Line {
                    at: clip.timeline_start,
                    text: format!("«…{}» | «{}…»", joined(&end.before), joined(&start.after)),
                    flags,
                });
                continue;
            }
        }
        lines.push(Line {
            at: clip.timeline_start,
            text: format!("opens on «{}…»", joined(&start.after)),
            flags,
        });
        // Fin du dernier clip, ou avant un trou : ce qu'on entend en dernier.
        let next_follows = clips
            .get(i + 1)
            .is_some_and(|n| n.timeline_start == clip.end());
        if !next_follows {
            let end = edge(&words, seconds(to));
            let mut flags = Vec::new();
            if let Some(w) = end.inside {
                flags.push(format!("ends inside the word «{}»", w.text.trim()));
            }
            if end.before.last().is_some_and(|w| !ends_sentence(&w.text)) {
                flags.push("ends mid-sentence".into());
            }
            lines.push(Line {
                at: clip.end(),
                text: format!("ends on «…{}»", joined(&end.before)),
                flags,
            });
        }
    }
    lines
}

/// Textes ajoutés ou changés par la proposition.
fn texts(before: &Project, after: &Project) -> Vec<String> {
    let Some(sequence) = after.active() else {
        return Vec::new();
    };
    let old = before.active();
    sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter_map(|clip| {
            let ClipSource::Text(text) = &clip.source else {
                return None;
            };
            let TextSource { text, .. } = text.as_ref();
            let unchanged = old.is_some_and(|s| {
                s.tracks
                    .iter()
                    .flat_map(|t| t.clips.iter())
                    .any(|c| c == clip)
            });
            (!unchanged).then(|| {
                format!(
                    "- text «{}» from {} to {} ({:.1} s)",
                    text.replace('\n', " / "),
                    clock(clip.timeline_start),
                    clock(clip.end()),
                    seconds(clip.duration)
                )
            })
        })
        .collect()
}

/// Lignes d'animation listées au plus.
const MAX_MOTION: usize = 12;

/// Nom court d'une propriété (`"position"`, `{"effect": …}` → `effect`).
fn prop_name(prop: &PropPath) -> String {
    match serde_json::to_value(prop) {
        Ok(serde_json::Value::String(name)) => name,
        Ok(serde_json::Value::Object(map)) => map.keys().next().cloned().unwrap_or_default(),
        _ => String::new(),
    }
}

/// Le genre d'un calque ajouté (les médias et les textes sont décrits ailleurs).
fn layer_kind(clip: &Clip) -> Option<&'static str> {
    match clip.source {
        ClipSource::Camera => Some("camera"),
        ClipSource::Null => Some("null"),
        ClipSource::Shape(_) => Some("shape"),
        ClipSource::Adjustment => Some("effect layer"),
        ClipSource::Group(_) => Some("group"),
        _ => None,
    }
}

/// Motion design (0.6-E) : calques ajoutés, et pour chaque clip dont l'animation change, les
/// propriétés animées, le nombre de keyframes et leur étendue en temps de la séquence (ce que
/// Bob ne voit pas sans `look_sequence` : un mouvement trop court, trop long ou décalé).
fn motion(before: &Project, after: &Project) -> Vec<String> {
    let Some(sequence) = after.active() else {
        return Vec::new();
    };
    let old: Vec<&Clip> = before
        .active()
        .map(|s| s.tracks.iter().flat_map(|t| t.clips.iter()).collect())
        .unwrap_or_default();
    let mut lines = Vec::new();
    for clip in sequence.tracks.iter().flat_map(|t| t.clips.iter()) {
        let previous = old.iter().find(|c| c.id == clip.id);
        if previous.is_none()
            && let Some(kind) = layer_kind(clip)
        {
            lines.push(format!(
                "- new {kind} «{}» from {} to {}",
                clip.id,
                clock(clip.timeline_start),
                clock(clip.end())
            ));
        }
        let mut props = Vec::new();
        let mut times: Vec<Flicks> = Vec::new();
        for prop in keyframes::animatable_props(clip) {
            let now = keyframes::anim_json(clip, &prop);
            if previous.is_some_and(|p| keyframes::anim_json(p, &prop) == now) {
                continue;
            }
            let keys = now
                .as_ref()
                .filter(|a| a["type"] == "keyframed")
                .and_then(|a| a["value"].as_array().cloned())
                .unwrap_or_default();
            if keys.is_empty() {
                continue;
            }
            props.push(prop_name(&prop));
            times.extend(
                keys.iter()
                    .filter_map(|k| k["time"].as_i64())
                    .map(|t| Flicks(clip.timeline_start.0 + t)),
            );
        }
        if let (Some(first), Some(last)) = (times.iter().min(), times.iter().max()) {
            props.dedup();
            lines.push(format!(
                "- «{}» {}: {} keyframes, {:.2} s to {:.2} s ({:.2} s)",
                clip.id,
                props.join(", "),
                times.len(),
                seconds(*first),
                seconds(*last),
                seconds(*last) - seconds(*first)
            ));
        }
    }
    if lines.len() > MAX_MOTION {
        let more = lines.len() - MAX_MOTION;
        lines.truncate(MAX_MOTION);
        lines.push(format!("- … {more} more"));
    }
    lines
}
/// Images regardées au plus pendant l'autocritique : assez pour juger, peu de tokens.
pub const MAX_LOOKS: usize = 4;

/// Les clips visibles que la proposition ajoute ou dont l'apparence change (source, effets,
/// transformation, keyframes). Une coupe ou un déplacement ne change pas `props` : il n'est pas
/// regardé, le rapport textuel suffit.
fn visual_changes<'a>(before: &Project, after: &'a Project) -> Vec<&'a Clip> {
    let Some(sequence) = after.active() else {
        return Vec::new();
    };
    let old: Vec<&Clip> = before
        .active()
        .map(|s| s.tracks.iter().flat_map(|t| t.clips.iter()).collect())
        .unwrap_or_default();
    let mut clips: Vec<&Clip> = sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| t.clips.iter())
        .filter(|clip| clip.enabled)
        .filter(|clip| match old.iter().find(|c| c.id == clip.id) {
            None => true,
            Some(previous) => previous.props != clip.props || previous.source != clip.source,
        })
        .collect();
    clips.sort_by_key(|c| c.timeline_start);
    clips
}

/// Instants à regarder pour juger le rendu d'une proposition visuelle (titres, effets,
/// animations), au plus `MAX_LOOKS`, alignés sur les images de la séquence. Un seul clip :
/// pendant l'entrée, au milieu, avant la sortie. Deux : l'entrée et le milieu de chacun.
/// Davantage : le milieu des premiers. Vide si la proposition ne change rien à l'image.
pub fn look_times(before: &Project, after: &Project) -> Vec<Flicks> {
    let Some(sequence) = after.active() else {
        return Vec::new();
    };
    let clips = visual_changes(before, after);
    let fps = sequence.fps;
    // Un quart de seconde : le milieu d'une entrée typique (0,3 à 0,8 s).
    let entry = Flicks(FLICKS_PER_SECOND / 4);
    let mut times = Vec::new();
    for clip in clips.iter().take(MAX_LOOKS) {
        let (start, end) = (clip.timeline_start, clip.end());
        let middle = Flicks(start.0 + clip.duration.0 / 2);
        let early = Flicks(start.0 + entry.0.min(clip.duration.0 / 4));
        let late = Flicks(end.0 - entry.0.min(clip.duration.0 / 4));
        match clips.len() {
            1 => times.extend([early, middle, late]),
            2 => times.extend([early, middle]),
            _ => times.push(middle),
        }
    }
    let last = sequence.duration() - Flicks(1);
    let mut frames: Vec<i64> = times
        .into_iter()
        .filter(|t| *t <= last)
        .map(|t| t.to_frame_floor(fps))
        .collect();
    frames.dedup();
    frames.truncate(MAX_LOOKS);
    frames
        .into_iter()
        .map(|f| Flicks::from_frame(f, fps))
        .collect()
}

/// Ce que Bob vérifie sur les images de sa proposition (en anglais, comme le prompt).
pub const VISUAL_CHECK: &str = "Look at these images of YOUR proposal as it renders. Check: \
    every text is fully readable (contrast with the image under it, size, not cut by the frame \
    edge, inside the safe area: about 5 % from each edge, more at the bottom of a 9:16 for the \
    app interface); one clear hierarchy (the main element reads first); nothing covers a face or \
    the subject; effects serve the shot and stay subtle unless asked otherwise; the style fits \
    the video (colors, mood, format). If something fails, fix it in your corrected proposal.";

/// Rapport envoyé à Bob avec le résultat de sa proposition (en anglais, comme le prompt).
pub fn report(
    before: &Project,
    after: &Project,
    transcript: &dyn Fn(&str) -> Option<Transcript>,
) -> String {
    let duration = |p: &Project| p.active().map_or(Flicks(0), |s| s.duration());
    let mut out = format!(
        "SELF-REVIEW. This proposal is valid but NOT shown to the user yet. Result: the active \
        sequence goes from {} to {}.\n",
        clock(duration(before)),
        clock(duration(after))
    );
    let mut lines = joins(after, transcript);
    if !lines.is_empty() {
        // Les raccords suspects d'abord, puis dans l'ordre de la timeline.
        lines.sort_by_key(|l| (l.flags.is_empty(), l.at));
        out += "What the viewer hears at each edit point (timeline time):\n";
        for line in lines.iter().take(MAX_JOINS) {
            let flags = if line.flags.is_empty() {
                String::new()
            } else {
                format!("  ⚠ {}", line.flags.join("; "))
            };
            out += &format!("- {} {}{}\n", clock(line.at), line.text, flags);
        }
        if lines.len() > MAX_JOINS {
            out += &format!("- … {} more edit points\n", lines.len() - MAX_JOINS);
        }
    }
    let texts = texts(before, after);
    if !texts.is_empty() {
        out += "Texts:\n";
        out += &texts.join("\n");
        out += "\n";
    }
    let covered = crate::layering::hidden_lines(before, after);
    if !covered.is_empty() {
        out += "Hidden layers (drawn under a video):\n";
        out += &covered.join("\n");
        out += "\n";
    }
    let motion = motion(before, after);
    if !motion.is_empty() {
        out += "Animation (sequence time; entries 0.3 to 0.8 s read well, emphases up to 1 s):\n";
        out += &motion.join("\n");
        out += "\n";
    }
    out += "Compare this result with the request: is every part done? Do cuts fall between \
        sentences or ideas (not inside a word or an answer)? Are durations and text lengths what \
        was asked? Then EITHER reply to the user without any tool call (1 to 3 sentences: what \
        you did, and anything you could not do, e.g. a missing feature; times as m:ss, never \
        frame numbers), OR call the proposal tool ONCE with a corrected proposal, which replaces \
        this one.";
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::Segment;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::{Origin, Transaction, apply_transaction};
    use serde_json::json;

    fn word(text: &str, start: f64, end: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end,
            probability: 0.9,
        }
    }

    /// « Bonjour à tous. On commence la vidéo. » : 0 à 1,5 s puis 2 à 4 s.
    fn transcript() -> Transcript {
        let words = vec![
            word("Bonjour", 0.0, 0.5),
            word("à", 0.6, 0.7),
            word("tous.", 0.8, 1.5),
            word("On", 2.0, 2.3),
            word("commence", 2.4, 3.0),
            word("la", 3.1, 3.2),
            word("vidéo.", 3.3, 4.0),
        ];
        Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![Segment {
                text: "…".into(),
                start: 0.0,
                end: 4.0,
                words,
            }],
        }
    }

    fn s(seconds: f64) -> i64 {
        (seconds * FLICKS_PER_SECOND as f64) as i64
    }

    /// Média de 10 s en un clip sur V1, puis `cuts` (début, fin en secondes) en ripple.
    fn projects(cuts: &[(f64, f64)]) -> (Project, Project) {
        let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
        let setup: Vec<serde_json::Value> = vec![
            json!({"type": "ImportMedia", "assets": [{"id": "m", "path": "/a.mp4", "fingerprint": "m"}]}),
            json!({"type": "SetMediaInfo", "media": "m", "info": {"kind": "video", "duration": s(10.0),
                "width": 1920, "height": 1080, "fps": {"num": 30, "den": 1}, "audio_streams": 0}}),
            json!({"type": "AddClip", "id": "c", "media": "m", "track": "s.v1", "at": 0}),
        ];
        let apply = |p: &Project, commands: Vec<serde_json::Value>| {
            let tx = Transaction {
                label: "t".into(),
                origin: Origin::User,
                commands: commands
                    .into_iter()
                    .map(|c| serde_json::from_value(c).unwrap())
                    .collect(),
            };
            apply_transaction(p, &tx).unwrap().project
        };
        let before = apply(&p, setup);
        let mut ordered = cuts.to_vec();
        ordered.sort_by(|a, b| b.0.total_cmp(&a.0));
        let after = apply(
            &before,
            ordered
                .iter()
                .map(|(a, b)| {
                    json!({"type": "RippleDeleteRange", "tracks": ["s.v1"], "start": s(*a),
                        "end": s(*b), "id_prefix": "cut"})
                })
                .collect(),
        );
        (before, after)
    }

    fn report_for(cuts: &[(f64, f64)]) -> String {
        let (before, after) = projects(cuts);
        report(&before, &after, &|m| (m == "m").then(transcript))
    }

    #[test]
    fn a_cut_between_two_sentences_raises_no_warning() {
        let text = report_for(&[(1.7, 1.9)]);
        assert!(
            text.contains("«…Bonjour à tous.» | «On commence la vidéo.…»"),
            "{text}"
        );
        assert!(!text.contains('⚠'), "{text}");
    }

    #[test]
    fn a_cut_inside_a_word_is_flagged() {
        let text = report_for(&[(2.6, 3.5)]);
        assert!(text.contains("ends inside the word «commence»"), "{text}");
        assert!(text.contains("starts inside the word «vidéo.»"), "{text}");
    }

    #[test]
    fn an_edit_that_stops_mid_sentence_is_flagged() {
        let text = report_for(&[(3.05, 10.0)]);
        assert!(text.contains("ends mid-sentence"), "{text}");
        assert!(text.contains("from 0:10 to 0:03"), "{text}");
    }

    #[test]
    fn the_report_asks_for_times_in_minutes_not_frames() {
        let text = report_for(&[(1.7, 1.9)]);
        assert!(text.contains("never frame numbers"));
        assert_eq!(clock(Flicks(s(3725.0))), "1:02:05");
    }
}
