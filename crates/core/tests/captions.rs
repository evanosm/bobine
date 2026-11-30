//! Sous-titres (0.6.3) : une piste de textes qui gardent leurs mots, suivent les coupes du média
//! et s'éditent (scinder, fusionner, décaler, corriger un mot).

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::captions::{
    CaptionHighlight, CaptionSource, CaptionWord, HighlightMode, highlight_frames,
};
use editor_core::command::*;
use editor_core::graphics::TextSource;
use editor_core::graphics::TextStylePatch;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::text_animators::selection;
use editor_core::{CommandError, Editor, Flicks};
use pretty_assertions::assert_eq;

const CAPS: &str = "caps";

/// « un deux trois quatre » de 1 s à 5 s, un mot par seconde, sur l'interview.
fn four_words() -> CaptionItem {
    item(
        "un deux trois quatre",
        1,
        4,
        &[(0, 1), (1, 2), (2, 3), (3, 4)],
    )
}

fn item(text: &str, at: i64, duration: i64, words: &[(i64, i64)]) -> CaptionItem {
    CaptionItem {
        text: text.into(),
        at: s(at),
        duration: s(duration),
        caption: CaptionSource {
            media: Some(MediaId::new(INTERVIEW)),
            source_start: s(at + words[0].0),
            source_end: s(at + words[words.len() - 1].1),
            words: words
                .iter()
                .map(|&(a, b)| CaptionWord {
                    start: s(a),
                    end: s(b),
                })
                .collect(),
            highlight: None,
        },
    }
}

fn add(items: Vec<CaptionItem>) -> Command {
    Command::AddCaptions(AddCaptions {
        track: TrackId::new(CAPS),
        name: Some("Sous-titres".into()),
        id_prefix: "cap".into(),
        items,
        style: None,
        position: None,
    })
}

fn editor_with_captions(items: Vec<CaptionItem>) -> Editor {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add(items)])).unwrap();
    e
}

/// (id, début en s, durée en s, texte) des sous-titres, dans l'ordre.
fn captions(e: &Editor) -> Vec<(String, f64, f64, String)> {
    let seq = e.project().active().unwrap();
    let Some(track) = seq.tracks.iter().find(|t| t.id.0 == CAPS) else {
        return Vec::new();
    };
    track
        .clips
        .iter()
        .map(|c| {
            let ClipSource::Text(t) = &c.source else {
                panic!("pas un texte");
            };
            (
                c.id.0.clone(),
                c.timeline_start.as_seconds_f64(),
                c.duration.as_seconds_f64(),
                t.text.clone(),
            )
        })
        .collect()
}

fn text_of(e: &Editor, id: &str) -> TextSource {
    match &clip(e, id).source {
        ClipSource::Text(t) => (**t).clone(),
        _ => panic!("pas un texte"),
    }
}

fn ripple(start: i64, end: i64) -> Command {
    Command::RippleDeleteRange(RippleDeleteRange {
        tracks: vec![TrackId::new(VIDEO_TRACK), TrackId::new(AUDIO_TRACK)],
        start: s(start),
        end: s(end),
        id_prefix: "rd".into(),
    })
}

#[test]
fn generated_captions_make_a_captions_track_that_keeps_the_words_and_undoes_in_one_step() {
    let mut e = editor_with_captions(vec![
        four_words(),
        item("cinq six", 6, 2, &[(0, 1), (1, 2)]),
    ]);
    let seq = e.project().active().unwrap();
    let track = seq.tracks.iter().find(|t| t.id.0 == CAPS).unwrap();
    assert_eq!(track.role, TrackRole::Captions);
    assert_eq!(track.kind, TrackKind::Video);
    // Tout en haut : sous la vidéo, les sous-titres seraient cachés.
    assert_eq!(seq.tracks[0].id.0, CAPS);
    assert_eq!(text_of(&e, "cap.0").caption.unwrap().words.len(), 4);
    assert_eq!(captions(&e).len(), 2);
    e.undo().unwrap();
    assert!(captions(&e).is_empty());
}

#[test]
fn a_caption_with_a_wrong_number_of_words_is_refused() {
    let mut e = editor_with_interview();
    let bad = item("un deux", 1, 2, &[(0, 1)]);
    let error = e.dispatch(&tx(vec![add(vec![bad])])).unwrap_err();
    assert!(matches!(error, CommandError::OutOfRange { .. }));
}

#[test]
fn a_ripple_cut_of_the_media_cuts_and_shifts_the_captions_with_the_sound() {
    // On retire [2 s, 3 s) du média : « deux » disparaît, la fin recule d'une seconde.
    let mut e = editor_with_captions(vec![
        four_words(),
        item("cinq six", 6, 2, &[(0, 1), (1, 2)]),
    ]);
    e.dispatch(&tx(vec![ripple(2, 3)])).unwrap();
    assert_eq!(
        captions(&e),
        vec![
            ("cap.0".into(), 1.0, 1.0, "un".into()),
            ("rd.3".into(), 2.0, 2.0, "trois quatre".into()),
            ("cap.1".into(), 5.0, 2.0, "cinq six".into()),
        ]
    );
    // Les mots de la moitié droite sont recalés sur son début.
    let right = text_of(&e, "rd.3").caption.unwrap();
    assert_eq!(right.words[0].start, Flicks::ZERO);
    assert_eq!(right.words[1].end, s(2));
    e.undo().unwrap();
    assert_eq!(captions(&e).len(), 2);
}

#[test]
fn a_ripple_cut_that_removes_every_word_of_a_caption_removes_the_clip() {
    let mut e = editor_with_captions(vec![
        item("un deux", 1, 2, &[(0, 1), (1, 2)]),
        item("trois", 4, 1, &[(0, 1)]),
    ]);
    e.dispatch(&tx(vec![ripple(0, 3)])).unwrap();
    assert_eq!(
        captions(&e),
        vec![("cap.1".into(), 1.0, 1.0, "trois".into())]
    );
}

#[test]
fn a_cut_without_ripple_removes_the_words_but_leaves_the_gap() {
    let mut e = editor_with_captions(vec![four_words()]);
    e.dispatch(&tx(vec![Command::LiftRange(LiftRange {
        tracks: vec![TrackId::new(VIDEO_TRACK), TrackId::new(AUDIO_TRACK)],
        start: s(2),
        end: s(3),
        id_prefix: "li".into(),
    })]))
    .unwrap();
    assert_eq!(
        captions(&e),
        vec![
            ("cap.0".into(), 1.0, 1.0, "un".into()),
            ("li.3".into(), 3.0, 2.0, "trois quatre".into()),
        ]
    );
}

#[test]
fn deleting_the_media_clip_with_ripple_removes_and_closes_the_captions() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        Command::SplitClip(SplitClip {
            clip: ClipId::new("c1"),
            at: s(5),
            new_id: ClipId::new("c2"),
        }),
        add(vec![
            item("a b", 1, 2, &[(0, 1), (1, 2)]),
            item("c d", 6, 2, &[(0, 1), (1, 2)]),
        ]),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![Command::DeleteClips(DeleteClips {
        clips: vec![ClipId::new("c1")],
        ripple: true,
    })]))
    .unwrap();
    // Le sous-titre de la partie supprimée part, celui de la suite recule de 5 s.
    assert_eq!(captions(&e), vec![("cap.1".into(), 1.0, 2.0, "c d".into())]);
}

#[test]
fn a_locked_captions_track_does_not_follow_the_cut() {
    let mut e = editor_with_captions(vec![four_words()]);
    e.dispatch(&tx(vec![Command::SetTrackState(SetTrackState {
        track: TrackId::new(CAPS),
        locked: Some(true),
        muted: None,
        solo: None,
        name: None,
        volume_db: None,
        pan: None,
        role: None,
        ducking: None,
    })]))
    .unwrap();
    e.dispatch(&tx(vec![ripple(2, 3)])).unwrap();
    assert_eq!(
        captions(&e),
        vec![("cap.0".into(), 1.0, 4.0, "un deux trois quatre".into())]
    );
}

#[test]
fn a_caption_splits_before_a_word_and_the_words_go_to_their_side() {
    let mut e = editor_with_captions(vec![four_words()]);
    e.dispatch(&tx(vec![Command::SplitCaption(SplitCaption {
        clip: ClipId::new("cap.0"),
        before_word: 2,
        new_id: ClipId::new("cap.n"),
    })]))
    .unwrap();
    assert_eq!(
        captions(&e),
        vec![
            ("cap.0".into(), 1.0, 2.0, "un deux".into()),
            ("cap.n".into(), 3.0, 2.0, "trois quatre".into()),
        ]
    );
    e.undo().unwrap();
    assert_eq!(captions(&e).len(), 1);
}

#[test]
fn splitting_a_caption_at_its_edge_word_is_refused() {
    let mut e = editor_with_captions(vec![four_words()]);
    let error = e
        .dispatch(&tx(vec![Command::SplitCaption(SplitCaption {
            clip: ClipId::new("cap.0"),
            before_word: 0,
            new_id: ClipId::new("cap.n"),
        })]))
        .unwrap_err();
    assert!(matches!(error, CommandError::OutOfRange { .. }));
}

#[test]
fn a_plain_split_at_the_playhead_splits_the_words_by_time() {
    let mut e = editor_with_captions(vec![four_words()]);
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("cap.0"),
        at: s(2),
        new_id: ClipId::new("cap.n"),
    })]))
    .unwrap();
    assert_eq!(
        captions(&e),
        vec![
            ("cap.0".into(), 1.0, 1.0, "un".into()),
            ("cap.n".into(), 2.0, 3.0, "deux trois quatre".into()),
        ]
    );
}

#[test]
fn two_captions_merge_into_one_with_all_their_words() {
    let mut e = editor_with_captions(vec![
        item("un deux", 1, 2, &[(0, 1), (1, 2)]),
        item("trois", 3, 1, &[(0, 1)]),
    ]);
    e.dispatch(&tx(vec![Command::MergeCaptions(MergeCaptions {
        first: ClipId::new("cap.0"),
        second: ClipId::new("cap.1"),
    })]))
    .unwrap();
    assert_eq!(
        captions(&e),
        vec![("cap.0".into(), 1.0, 3.0, "un deux trois".into())]
    );
    let words = text_of(&e, "cap.0").caption.unwrap().words;
    assert_eq!(words.len(), 3);
    assert_eq!(words[2].start, s(2));
    e.undo().unwrap();
    assert_eq!(captions(&e).len(), 2);
}

#[test]
fn merging_two_captions_that_do_not_follow_each_other_is_refused() {
    let mut e = editor_with_captions(vec![
        item("a", 1, 1, &[(0, 1)]),
        item("b", 3, 1, &[(0, 1)]),
        item("c", 5, 1, &[(0, 1)]),
    ]);
    let error = e
        .dispatch(&tx(vec![Command::MergeCaptions(MergeCaptions {
            first: ClipId::new("cap.0"),
            second: ClipId::new("cap.2"),
        })]))
        .unwrap_err();
    assert!(matches!(error, CommandError::OutOfRange { .. }));
}

#[test]
fn shifting_the_track_moves_every_caption_and_never_before_zero() {
    let mut e = editor_with_captions(vec![item("a", 1, 1, &[(0, 1)]), item("b", 3, 1, &[(0, 1)])]);
    let shift = |delta: Flicks| {
        Command::ShiftCaptions(ShiftCaptions {
            track: TrackId::new(CAPS),
            delta,
        })
    };
    e.dispatch(&tx(vec![shift(frames(15))])).unwrap();
    let starts: Vec<f64> = captions(&e).iter().map(|c| c.1).collect();
    assert_eq!(starts, vec![1.5, 3.5]);
    assert!(e.dispatch(&tx(vec![shift(s(-2))])).is_err());
    e.undo().unwrap();
    assert_eq!(captions(&e)[0].1, 1.0);
}

#[test]
fn correcting_a_word_keeps_the_timing_and_a_different_count_spreads_the_words() {
    let mut e = editor_with_captions(vec![four_words()]);
    let set = |text: &str| {
        Command::SetTextContent(SetTextContent {
            clip: ClipId::new("cap.0"),
            text: text.into(),
        })
    };
    e.dispatch(&tx(vec![set("un deux TROIS quatre")])).unwrap();
    let words = text_of(&e, "cap.0").caption.unwrap().words;
    assert_eq!((words[2].start, words[2].end), (s(2), s(3)));
    e.dispatch(&tx(vec![set("un deux")])).unwrap();
    let words = text_of(&e, "cap.0").caption.unwrap().words;
    assert_eq!(words.len(), 2);
    assert_eq!(words[1].end, s(4));
}

#[test]
fn captions_survive_a_save_and_a_reload() {
    let e = editor_with_captions(vec![four_words()]);
    let json = serde_json::to_string(e.project()).unwrap();
    let back: Project = serde_json::from_str(&json).unwrap();
    assert_eq!(&back, e.project());
}

fn karaoke() -> CaptionHighlight {
    CaptionHighlight {
        mode: HighlightMode::Accent,
        color: "#FFE600".into(),
        scale: 1.15,
    }
}

fn set_style(highlight: Option<CaptionHighlight>) -> Command {
    Command::SetCaptionStyle(SetCaptionStyle {
        track: TrackId::new(CAPS),
        style: TextStylePatch {
            font_weight: Some(900),
            ..TextStylePatch::default()
        },
        highlight,
        position: None,
    })
}

/// Indices des mots touchés par un animateur au temps `local` (en secondes) du clip.
fn touched(e: &Editor, id: &str, local: f64) -> Vec<usize> {
    let caption = text_of(e, id).caption.unwrap();
    let frames = highlight_frames(&caption, at(local));
    frames
        .iter()
        .filter(|f| f.opacity > 0.0)
        .flat_map(|f| {
            selection(f, caption.words.len())
                .into_iter()
                .enumerate()
                .filter(|(_, share)| *share > 0.5)
                .map(|(i, _)| i)
        })
        .collect()
}

#[test]
fn the_active_word_changes_exactly_when_the_next_word_starts() {
    let mut e = editor_with_captions(vec![four_words()]);
    e.dispatch(&tx(vec![set_style(Some(karaoke()))])).unwrap();
    // Mots à 0, 1, 2 et 3 s du clip.
    assert_eq!(touched(&e, "cap.0", 0.5), vec![0]);
    assert_eq!(touched(&e, "cap.0", 0.999), vec![0]);
    assert_eq!(touched(&e, "cap.0", 1.0), vec![1]);
    assert_eq!(touched(&e, "cap.0", 3.9), vec![3]);
}

#[test]
fn a_subtitle_without_highlight_adds_no_animator() {
    let e = editor_with_captions(vec![four_words()]);
    let caption = text_of(&e, "cap.0").caption.unwrap();
    assert!(highlight_frames(&caption, s(1)).is_empty());
}

#[test]
fn single_word_mode_hides_every_other_word() {
    let mut e = editor_with_captions(vec![four_words()]);
    let single = CaptionHighlight {
        mode: HighlightMode::Single,
        ..karaoke()
    };
    e.dispatch(&tx(vec![set_style(Some(single))])).unwrap();
    let caption = text_of(&e, "cap.0").caption.unwrap();
    let frames = highlight_frames(&caption, at(2.5));
    let hidden: Vec<usize> = frames
        .iter()
        .filter(|f| f.opacity == 0.0)
        .flat_map(|f| {
            selection(f, 4)
                .into_iter()
                .enumerate()
                .filter(|(_, share)| *share > 0.5)
                .map(|(i, _)| i)
        })
        .collect();
    assert_eq!(hidden, vec![0, 1, 3]);
    assert_eq!(touched(&e, "cap.0", 2.5), vec![2]);
}

#[test]
fn dim_mode_greys_only_the_words_not_yet_said() {
    let mut e = editor_with_captions(vec![four_words()]);
    let dim = CaptionHighlight {
        mode: HighlightMode::Dim,
        color: "#8A8A8A".into(),
        scale: 1.0,
    };
    e.dispatch(&tx(vec![set_style(Some(dim))])).unwrap();
    let caption = text_of(&e, "cap.0").caption.unwrap();
    let greyed = |local: f64| -> Vec<usize> {
        highlight_frames(&caption, at(local))
            .iter()
            .filter(|f| f.fill.is_some())
            .flat_map(|f| {
                selection(f, 4)
                    .into_iter()
                    .enumerate()
                    .filter(|(_, share)| *share > 0.5)
                    .map(|(i, _)| i)
            })
            .collect()
    };
    // Mots à 0, 1, 2 et 3 s : à 1,5 s, les deux derniers ne sont pas encore dits.
    assert_eq!(greyed(1.5), vec![2, 3]);
    assert_eq!(greyed(3.5), Vec::<usize>::new());
}

#[test]
fn applying_a_style_to_the_track_is_one_undo_step_for_all_its_subtitles() {
    let mut e = editor_with_captions(vec![
        four_words(),
        item("cinq six", 6, 2, &[(0, 1), (1, 2)]),
    ]);
    e.dispatch(&tx(vec![set_style(Some(karaoke()))])).unwrap();
    for id in ["cap.0", "cap.1"] {
        let t = text_of(&e, id);
        assert_eq!(t.style.font_weight, 900);
        assert_eq!(t.caption.unwrap().highlight, Some(karaoke()));
    }
    e.undo().unwrap();
    for id in ["cap.0", "cap.1"] {
        let t = text_of(&e, id);
        assert_eq!(t.style.font_weight, 800);
        assert_eq!(t.caption.unwrap().highlight, None);
    }
}

#[test]
fn a_highlight_scale_out_of_range_is_refused() {
    let mut e = editor_with_captions(vec![four_words()]);
    let bad = CaptionHighlight {
        scale: 3.0,
        ..karaoke()
    };
    let error = e.dispatch(&tx(vec![set_style(Some(bad))])).unwrap_err();
    assert!(matches!(error, CommandError::OutOfRange { .. }));
}

#[test]
fn the_highlight_follows_a_split_of_its_subtitle() {
    let mut e = editor_with_captions(vec![four_words()]);
    e.dispatch(&tx(vec![set_style(Some(karaoke()))])).unwrap();
    e.dispatch(&tx(vec![Command::SplitCaption(SplitCaption {
        clip: ClipId::new("cap.0"),
        before_word: 2,
        new_id: ClipId::new("cap.0b"),
    })]))
    .unwrap();
    assert_eq!(
        text_of(&e, "cap.0b").caption.unwrap().highlight,
        Some(karaoke())
    );
}

/// Un instant du clip, en secondes.
fn at(seconds: f64) -> Flicks {
    Flicks((seconds * s(1).0 as f64) as i64)
}
