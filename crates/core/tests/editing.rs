//! Montage classique (M3) : insertion, écrasement, lift, roll, slip, slide, duplication.
//! Mêmes conventions que `commands.rs` : un test = un comportement attendu.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::{CommandError, Flicks};
use pretty_assertions::assert_eq;

fn place(id: &str, media: &str, track: &str, at: Flicks, mode: EditMode) -> Command {
    Command::AddClip(AddClip {
        id: ClipId::new(id),
        media: MediaId::new(media),
        track: TrackId::new(track),
        at,
        source_in: None,
        duration: Some(s(2)),
        mode: Some(mode),
    })
}

fn ok(e: &mut editor_core::Editor, commands: Vec<Command>) {
    e.dispatch(&tx(commands)).unwrap();
}

/// (début, durée) en secondes entières, pour des assertions lisibles.
fn span(e: &editor_core::Editor, id: &str) -> (i64, i64) {
    let c = clip(e, id);
    (
        c.timeline_start.0 / Flicks::from_seconds(1).0,
        c.duration.0 / Flicks::from_seconds(1).0,
    )
}

// --- Insertion --------------------------------------------------------------------------

#[test]
fn inserting_splits_the_clip_under_the_playhead_and_pushes_everything_right() {
    let mut e = editor_with_interview(); // c1 : 0-10 s, vidéo + audio lié
    ok(
        &mut e,
        vec![place("still", LOGO, VIDEO_TRACK, s(4), EditMode::Insert)],
    );
    assert_eq!(span(&e, "c1"), (0, 4));
    assert_eq!(span(&e, "still"), (4, 2));
    // La fin de l'interview reprend après le logo, sur la vidéo ET sur l'audio.
    assert_eq!(
        track_clips(&e, VIDEO_TRACK),
        vec!["c1", "still", "still.e.1"]
    );
    assert_eq!(span(&e, "still.e.1"), (6, 6));
    assert_eq!(span(&e, "still.e.2"), (6, 6));
    assert_eq!(clip(&e, "still.e.1").source_in, s(4));
}

#[test]
fn the_two_halves_split_by_an_insert_stay_linked_together() {
    let mut e = editor_with_interview();
    ok(
        &mut e,
        vec![place("still", LOGO, VIDEO_TRACK, s(4), EditMode::Insert)],
    );
    assert!(clip(&e, "still.e.1").link.is_some());
    assert_eq!(clip(&e, "still.e.1").link, clip(&e, "still.e.2").link);
    assert_ne!(clip(&e, "still.e.1").link, clip(&e, "c1").link);
}

#[test]
fn inserting_leaves_locked_tracks_alone_and_fails_if_that_breaks_a_link() {
    let mut e = editor_with_interview();
    ok(
        &mut e,
        vec![Command::SetTrackState(SetTrackState {
            track: TrackId::new(AUDIO_TRACK),
            muted: None,
            solo: None,
            locked: Some(true),
            name: None,
            volume_db: None,
            pan: None,
            role: None,
            ducking: None,
        })],
    );
    let error = e
        .dispatch(&tx(vec![place(
            "still",
            LOGO,
            VIDEO_TRACK,
            s(4),
            EditMode::Insert,
        )]))
        .unwrap_err();
    assert!(matches!(error, CommandError::LinkDesync { .. }));
}

// --- Écrasement -------------------------------------------------------------------------

#[test]
fn overwriting_replaces_the_content_without_moving_anything() {
    let mut e = editor_with_interview();
    ok(
        &mut e,
        vec![place("still", LOGO, VIDEO_TRACK, s(4), EditMode::Overwrite)],
    );
    assert_eq!(span(&e, "c1"), (0, 4));
    assert_eq!(span(&e, "still"), (4, 2));
    assert_eq!(span(&e, "still.e.1"), (6, 4));
    // La durée de la séquence ne change pas.
    assert_eq!(e.project().active().unwrap().duration(), s(10));
}

#[test]
fn overwriting_a_video_also_cuts_its_linked_audio() {
    let mut e = editor_with_interview();
    ok(
        &mut e,
        vec![place("still", LOGO, VIDEO_TRACK, s(4), EditMode::Overwrite)],
    );
    // Le son de l'interview a le même trou que l'image : la synchro est gardée.
    assert_eq!(span(&e, "c1.a1"), (0, 4));
    assert_eq!(span(&e, "still.e.2"), (6, 4));
}

#[test]
fn overwriting_with_a_video_puts_its_audio_on_the_first_audio_track() {
    let mut e = editor_with_interview();
    ok(
        &mut e,
        vec![place(
            "c2",
            INTERVIEW,
            VIDEO_TRACK,
            s(2),
            EditMode::Overwrite,
        )],
    );
    assert_eq!(
        track_clips(&e, AUDIO_TRACK),
        vec!["c1.a1", "c2.a1", "c2.e.1"]
    );
}

#[test]
fn free_placement_still_refuses_to_overlap() {
    let mut e = editor_with_interview();
    let error = e
        .dispatch(&tx(vec![place(
            "still",
            LOGO,
            VIDEO_TRACK,
            s(4),
            EditMode::Free,
        )]))
        .unwrap_err();
    assert!(matches!(error, CommandError::Overlap { .. }));
}

// --- Lift / extract ---------------------------------------------------------------------

#[test]
fn lifting_a_range_leaves_a_gap() {
    let mut e = editor_with_interview();
    ok(
        &mut e,
        vec![Command::LiftRange(LiftRange {
            tracks: vec![TrackId::new(VIDEO_TRACK), TrackId::new(AUDIO_TRACK)],
            start: s(2),
            end: s(5),
            id_prefix: "lift".into(),
        })],
    );
    assert_eq!(span(&e, "c1"), (0, 2));
    assert_eq!(span(&e, "lift.1"), (5, 5));
    assert_eq!(e.project().active().unwrap().duration(), s(10));
}

// --- Roll, slip, slide ------------------------------------------------------------------

/// Trois plans de 2 s collés : a (0-2), b (2-4), c (4-6), sources prises au milieu de
/// l'interview pour avoir de la marge des deux côtés.
fn three_shots() -> editor_core::Editor {
    let mut e = editor();
    let shot = |id: &str, at: i64| {
        Command::AddClip(AddClip {
            id: ClipId::new(id),
            media: MediaId::new(INTERVIEW),
            track: TrackId::new(VIDEO_TRACK),
            at: s(at),
            source_in: Some(s(3)),
            duration: Some(s(2)),
            mode: None,
        })
    };
    ok(&mut e, vec![shot("a", 0), shot("b", 2), shot("c", 4)]);
    e
}

#[test]
fn rolling_moves_the_cut_without_changing_the_total_duration() {
    let mut e = three_shots();
    ok(
        &mut e,
        vec![Command::RollEdit(RollEdit {
            clip: ClipId::new("a"),
            delta: s(1),
        })],
    );
    assert_eq!(span(&e, "a"), (0, 3));
    assert_eq!(span(&e, "b"), (3, 1));
    assert_eq!(clip(&e, "b").source_in, s(4));
    // L'audio lié suit : a.a1 et b.a1 ont la même coupe.
    assert_eq!(span(&e, "a.a1"), (0, 3));
    assert_eq!(span(&e, "b.a1"), (3, 1));
    assert_eq!(e.project().active().unwrap().duration(), s(6));
}

#[test]
fn rolling_needs_a_clip_right_after() {
    let mut e = three_shots();
    let error = e
        .dispatch(&tx(vec![Command::RollEdit(RollEdit {
            clip: ClipId::new("c"),
            delta: s(1),
        })]))
        .unwrap_err();
    assert!(matches!(error, CommandError::NoNeighbor { .. }));
}

#[test]
fn slipping_shows_another_part_of_the_media_in_place() {
    let mut e = three_shots();
    ok(
        &mut e,
        vec![Command::SlipClip(SlipClip {
            clip: ClipId::new("b"),
            delta: s(2),
        })],
    );
    assert_eq!(span(&e, "b"), (2, 2));
    assert_eq!(clip(&e, "b").source_in, s(5));
    assert_eq!(clip(&e, "b.a1").source_in, s(5));
}

#[test]
fn slipping_past_the_media_fails() {
    let mut e = three_shots();
    let before = e
        .dispatch(&tx(vec![Command::SlipClip(SlipClip {
            clip: ClipId::new("b"),
            delta: s(-4),
        })]))
        .unwrap_err();
    assert!(matches!(before, CommandError::OutOfRange { .. }));
    let after = e
        .dispatch(&tx(vec![Command::SlipClip(SlipClip {
            clip: ClipId::new("b"),
            delta: s(6),
        })]))
        .unwrap_err();
    assert!(matches!(after, CommandError::BeyondMediaEnd { .. }));
}

#[test]
fn sliding_moves_the_clip_and_its_neighbours_follow() {
    let mut e = three_shots();
    ok(
        &mut e,
        vec![Command::SlideClip(SlideClip {
            clip: ClipId::new("b"),
            delta: s(1),
        })],
    );
    assert_eq!(span(&e, "a"), (0, 3));
    assert_eq!(span(&e, "b"), (3, 2));
    assert_eq!(span(&e, "c"), (5, 1));
    // Le contenu de b ne change pas, celui de c commence plus tard.
    assert_eq!(clip(&e, "b").source_in, s(3));
    assert_eq!(clip(&e, "c").source_in, s(4));
    assert_eq!(span(&e, "b.a1"), (3, 2));
}

// --- Duplication ------------------------------------------------------------------------

#[test]
fn duplicating_copies_the_clip_its_audio_and_its_properties() {
    let mut e = editor_with_interview();
    ok(
        &mut e,
        vec![
            Command::SetClipProp(SetClipProp {
                clip: ClipId::new("c1"),
                prop: editor_core::model::PropPath::Opacity,
                value: editor_core::model::PropValue::Number(0.5),
            }),
            Command::DuplicateClip(DuplicateClip {
                clip: ClipId::new("c1"),
                new_id: ClipId::new("copy"),
                at: s(10),
                track: None,
                mode: None,
            }),
        ],
    );
    assert_eq!(span(&e, "copy"), (10, 10));
    assert_eq!(span(&e, "copy.2"), (10, 10));
    assert_eq!(clip(&e, "copy").props, clip(&e, "c1").props);
    assert_eq!(clip(&e, "copy").link, clip(&e, "copy.2").link);
    assert_ne!(clip(&e, "copy").link, clip(&e, "c1").link);
}

#[test]
fn cut_then_paste_brings_back_the_clip_its_audio_and_its_properties() {
    let mut e = editor_with_interview();
    ok(
        &mut e,
        vec![Command::SetClipProp(SetClipProp {
            clip: ClipId::new("c1"),
            prop: editor_core::model::PropPath::Opacity,
            value: editor_core::model::PropValue::Number(0.5),
        })],
    );
    // Instantané pris à la copie, puis les originaux sont supprimés (couper).
    let snapshot = vec![
        PastedClip {
            track: TrackId::new(VIDEO_TRACK),
            clip: clip(&e, "c1").clone(),
        },
        PastedClip {
            track: TrackId::new(AUDIO_TRACK),
            clip: clip(&e, "c1.a1").clone(),
        },
    ];
    let props = clip(&e, "c1").props.clone();
    ok(
        &mut e,
        vec![Command::DeleteClips(DeleteClips {
            clips: vec![ClipId::new("c1"), ClipId::new("c1.a1")],
            ripple: false,
        })],
    );
    ok(
        &mut e,
        vec![Command::PasteClips(PasteClips {
            clips: snapshot,
            new_id: ClipId::new("p"),
            at: s(20),
            mode: None,
        })],
    );
    assert_eq!(span(&e, "p"), (20, 10));
    assert_eq!(span(&e, "p.2"), (20, 10));
    assert_eq!(clip(&e, "p").props, props);
    assert_eq!(clip(&e, "p").link, clip(&e, "p.2").link);
    assert_eq!(track_clips(&e, AUDIO_TRACK), vec!["p.2"]);
}

#[test]
fn pasting_in_insert_mode_pushes_the_rest() {
    let mut e = three_shots();
    ok(
        &mut e,
        vec![Command::DuplicateClip(DuplicateClip {
            clip: ClipId::new("c"),
            new_id: ClipId::new("copy"),
            at: s(2),
            track: None,
            mode: Some(EditMode::Insert),
        })],
    );
    assert_eq!(track_clips(&e, VIDEO_TRACK), vec!["a", "copy", "b", "c"]);
    assert_eq!(span(&e, "b"), (4, 2));
    assert_eq!(span(&e, "c"), (6, 2));
}

/// US-1.4 : une proposition de Bob de 200 commandes est UNE transaction, donc un seul Cmd+Z.
#[test]
fn a_transaction_of_200_commands_is_undone_and_redone_in_one_step() {
    use editor_core::model::{Marker, MarkerColor};
    let mut editor = editor();
    let before = editor.project().clone();
    let commands = (0..200)
        .map(|i| {
            Command::AddMarker(AddMarker {
                marker: Marker {
                    id: MarkerId::new(format!("m{i}")),
                    time: Flicks::from_frame(i, fps30()),
                    duration: Flicks::ZERO,
                    label: String::new(),
                    color: MarkerColor::Blue,
                    author: None,
                    resolved: false,
                    anchor: Default::default(),
                },
            })
        })
        .collect();
    editor.dispatch(&tx(commands)).unwrap();
    let after = editor.project().clone();
    assert_eq!(after.active().unwrap().markers.len(), 200);

    editor.undo().unwrap();
    assert_eq!(editor.project(), &before);
    editor.redo().unwrap();
    assert_eq!(editor.project(), &after);
}
