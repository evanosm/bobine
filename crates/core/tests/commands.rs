//! Une série de tests par commande : cas nominal, puis chaque règle qu'elle doit faire
//! respecter (knowledge/02, critères d'acceptation). Les noms décrivent le comportement.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::{CommandError, Flicks};
use pretty_assertions::assert_eq;

fn err(editor: &mut editor_core::Editor, commands: Vec<Command>) -> CommandError {
    let before = editor.project().clone();
    let error = editor
        .dispatch(&tx(commands))
        .expect_err("la transaction aurait dû échouer");
    assert_eq!(editor.project(), &before, "un échec ne doit rien modifier");
    error
}

// --- Transactions -------------------------------------------------------------------------

#[test]
fn an_empty_transaction_is_rejected() {
    let mut e = editor();
    assert_eq!(err(&mut e, vec![]), CommandError::EmptyTransaction);
}

#[test]
fn a_transaction_is_all_or_nothing() {
    let mut e = editor();
    let error = err(
        &mut e,
        vec![
            add_clip("ok", INTERVIEW, VIDEO_TRACK, s(0)),
            add_clip("bad", "missing", VIDEO_TRACK, s(20)),
        ],
    );
    assert!(matches!(error, CommandError::MediaNotFound { .. }));
    assert!(!has_clip(&e, "ok"));
}

#[test]
fn a_transaction_creates_exactly_one_undo_step() {
    let mut e = editor();
    let steps = e.history().len();
    e.dispatch(&tx(vec![
        add_clip("a", INTERVIEW, VIDEO_TRACK, s(0)),
        add_clip("b", LOGO, VIDEO_TRACK, s(20)),
    ]))
    .unwrap();
    assert_eq!(e.history().len(), steps + 1);
    e.undo().unwrap();
    assert!(!has_clip(&e, "a") && !has_clip(&e, "b"));
}

#[test]
fn intermediate_states_may_be_invalid_if_the_final_state_is_valid() {
    // On pose b sur a (chevauchement), puis on déplace a : l'état final est valide.
    let mut e = editor();
    e.dispatch(&tx(vec![
        add_clip("a", LOGO, VIDEO_TRACK, s(0)),
        add_clip("b", LOGO, VIDEO_TRACK, s(10)),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![
        Command::MoveClip(MoveClip {
            clip: ClipId::new("b"),
            track: None,
            at: s(0),
        }),
        Command::MoveClip(MoveClip {
            clip: ClipId::new("a"),
            track: None,
            at: s(30),
        }),
    ]))
    .unwrap();
    assert_eq!(track_clips(&e, VIDEO_TRACK), vec!["b", "a"]);
}

// --- ImportMedia / SetMediaInfo -----------------------------------------------------------

#[test]
fn import_returns_a_probe_effect_and_leaves_info_empty() {
    let mut e = editor();
    let effects = e
        .dispatch(&tx(vec![Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: MediaId::new("new"),
                path: "/x.mp4".into(),
                fingerprint: "f".into(),
            }],
        })]))
        .unwrap();
    assert_eq!(
        effects,
        vec![SideEffect::ProbeMedia {
            media: MediaId::new("new"),
            path: "/x.mp4".into()
        }]
    );
    assert_eq!(e.project().asset(&MediaId::new("new")).unwrap().info, None);
}

fn import_raw(e: &mut editor_core::Editor, id: &str) {
    e.dispatch(&tx(vec![Command::ImportMedia(ImportMedia {
        assets: vec![ImportedAsset {
            id: MediaId::new(id),
            path: format!("/{id}"),
            fingerprint: "f".into(),
        }],
    })]))
    .unwrap();
}

fn probe_result(id: &str) -> Command {
    Command::SetMediaInfo(SetMediaInfo {
        media: MediaId::new(id),
        info: MediaInfo {
            kind: MediaKind::Video,
            duration: s(3),
            width: 1280,
            height: 720,
            fps: editor_core::Rational::new_unchecked(30, 1),
            audio_streams: 0,
        },
    })
}

#[test]
fn an_import_whose_fingerprint_is_a_path_is_refused() {
    let mut e = editor();
    for fingerprint in ["../../x", "/abs/path", "C:\\x"] {
        let result = e.dispatch(&tx(vec![Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: MediaId::new("evil"),
                path: "/x.mp4".into(),
                fingerprint: fingerprint.into(),
            }],
        })]));
        assert!(result.is_err(), "{fingerprint}");
    }
}

#[test]
fn a_probe_result_with_a_zero_frame_rate_is_refused() {
    let mut e = editor();
    import_raw(&mut e, "raw");
    let mut command = probe_result("raw");
    if let Command::SetMediaInfo(c) = &mut command {
        c.info.fps = editor_core::Rational { num: 0, den: 1 };
    }
    assert!(matches!(
        e.dispatch(&tx(vec![command])),
        Err(CommandError::OutOfRange { .. })
    ));
}

#[test]
fn a_sequence_larger_than_16k_is_refused() {
    let mut e = editor();
    let error = err(
        &mut e,
        vec![Command::SetSequenceSettings(SetSequenceSettings {
            width: Some(100_000),
            height: None,
            fps: None,
            auto_settings: None,
            conform: None,
            micro_fades: None,
        })],
    );
    assert!(matches!(error, CommandError::OutOfRange { .. }));
}

#[test]
fn a_probe_result_does_not_create_an_undo_step() {
    let mut e = editor();
    import_raw(&mut e, "raw");
    let steps = e.history().len();
    e.dispatch(&tx(vec![probe_result("raw")])).unwrap();
    assert_eq!(e.history().len(), steps);
    assert!(
        e.project()
            .asset(&MediaId::new("raw"))
            .unwrap()
            .info
            .is_some()
    );
    // Le premier Ctrl+Z annule l'import lui-même.
    e.undo().unwrap();
    assert!(e.project().asset(&MediaId::new("raw")).is_none());
}

#[test]
fn a_probe_result_survives_undo_and_redo_of_later_edits() {
    let mut e = editor();
    import_raw(&mut e, "raw");
    e.dispatch(&tx(vec![add_clip("m", MUSIC, AUDIO_TRACK, s(0))]))
        .unwrap();
    e.dispatch(&tx(vec![probe_result("raw")])).unwrap();
    e.undo().unwrap();
    assert!(
        e.project()
            .asset(&MediaId::new("raw"))
            .unwrap()
            .info
            .is_some()
    );
    e.redo().unwrap();
    assert!(
        e.project()
            .asset(&MediaId::new("raw"))
            .unwrap()
            .info
            .is_some()
    );
}

#[test]
fn a_probe_result_keeps_the_redo_stack() {
    let mut e = editor();
    import_raw(&mut e, "raw");
    e.dispatch(&tx(vec![add_clip("m", MUSIC, AUDIO_TRACK, s(0))]))
        .unwrap();
    e.undo().unwrap();
    e.dispatch(&tx(vec![probe_result("raw")])).unwrap();
    assert!(e.can_redo());
}

#[test]
fn a_probe_result_for_an_unknown_media_fails() {
    let mut e = editor();
    assert!(matches!(
        e.dispatch(&tx(vec![probe_result("ghost")])),
        Err(CommandError::MediaNotFound { .. })
    ));
}

#[test]
fn importing_an_existing_media_id_fails() {
    let mut e = editor();
    let error = err(
        &mut e,
        vec![Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: MediaId::new(INTERVIEW),
                path: "/x".into(),
                fingerprint: "f".into(),
            }],
        })],
    );
    assert!(matches!(error, CommandError::DuplicateId { .. }));
}

#[test]
fn a_media_cannot_go_on_the_timeline_before_its_probe() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::ImportMedia(ImportMedia {
        assets: vec![ImportedAsset {
            id: MediaId::new("raw"),
            path: "/raw".into(),
            fingerprint: "f".into(),
        }],
    })]))
    .unwrap();
    assert!(matches!(
        err(&mut e, vec![add_clip("c", "raw", VIDEO_TRACK, s(0))]),
        CommandError::MediaNotReady { .. }
    ));
}

// --- AddClip ------------------------------------------------------------------------------

#[test]
fn adding_a_video_creates_a_linked_audio_clip() {
    let e = editor_with_interview();
    let (video, audio) = (clip(&e, "c1"), clip(&e, "c1.a1"));
    assert_eq!(video.duration, s(10));
    assert_eq!(video.link, Some(LinkId::new("c1")));
    assert_eq!(audio.link, video.link);
    assert_eq!(track_clips(&e, AUDIO_TRACK), vec!["c1.a1"]);
}

#[test]
fn an_audio_only_media_creates_a_single_unlinked_clip() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_clip("m", MUSIC, AUDIO_TRACK, s(0))]))
        .unwrap();
    assert_eq!(clip(&e, "m").link, None);
    assert_eq!(track_clips(&e, VIDEO_TRACK), Vec::<String>::new());
}

#[test]
fn a_still_image_gets_the_default_duration() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_clip("lg", LOGO, VIDEO_TRACK, s(0))]))
        .unwrap();
    assert_eq!(clip(&e, "lg").duration, s(5));
}

#[test]
fn the_first_video_clip_sets_the_sequence_settings() {
    let mut e = editor();
    let fps25 = editor_core::Rational::new_unchecked(25, 1);
    e.dispatch(&tx(vec![Command::SetMediaInfo(SetMediaInfo {
        media: MediaId::new(INTERVIEW),
        info: MediaInfo {
            kind: MediaKind::Video,
            duration: s(10),
            width: 3840,
            height: 2160,
            fps: fps25,
            audio_streams: 1,
        },
    })]))
    .unwrap();
    e.dispatch(&tx(vec![Command::SetSequenceSettings(
        SetSequenceSettings {
            width: None,
            height: None,
            fps: None,
            auto_settings: Some(true),
            conform: None,
            micro_fades: None,
        },
    )]))
    .unwrap();
    e.dispatch(&tx(vec![add_clip("c1", INTERVIEW, VIDEO_TRACK, s(0))]))
        .unwrap();
    let seq = e.project().active().unwrap();
    assert_eq!((seq.width, seq.height, seq.fps), (3840, 2160, fps25));
}

#[test]
fn an_imported_clip_keeps_its_pixel_size_in_a_frame_of_another_size() {
    let mut e = editor();
    let fps25 = editor_core::Rational::new_unchecked(25, 1);
    let info = |width, height| MediaInfo {
        kind: MediaKind::Video,
        duration: s(10),
        width,
        height,
        fps: fps25,
        audio_streams: 0,
    };
    e.dispatch(&tx(vec![
        Command::SetSequenceSettings(SetSequenceSettings {
            width: Some(1920),
            height: Some(1080),
            fps: None,
            auto_settings: None,
            conform: None,
            micro_fades: None,
        }),
        Command::SetMediaInfo(SetMediaInfo {
            media: MediaId::new(INTERVIEW),
            info: info(3840, 2160),
        }),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![add_clip("big", INTERVIEW, VIDEO_TRACK, s(0))]))
        .unwrap();
    // Rendu ajusté au cadre à l'échelle 1 (×0,5 pour du 4K en 1080p) : 2 = taille d'origine.
    assert_eq!(
        clip(&e, "big").props.transform.scale,
        Animatable::Static(2.0)
    );

    e.dispatch(&tx(vec![Command::SetMediaInfo(SetMediaInfo {
        media: MediaId::new(INTERVIEW),
        info: info(1280, 720),
    })]))
    .unwrap();
    e.dispatch(&tx(vec![add_clip("small", INTERVIEW, VIDEO_TRACK, s(20))]))
        .unwrap();
    // Pas agrandi : 720p reste 720p dans le cadre 1080p.
    assert_eq!(
        clip(&e, "small").props.transform.scale,
        Animatable::Static(1280.0 / 1920.0)
    );
}

#[test]
fn manual_sequence_settings_disable_the_automatic_ones() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::SetSequenceSettings(
        SetSequenceSettings {
            width: Some(1080),
            height: Some(1920),
            fps: None,
            auto_settings: None,
            conform: None,
            micro_fades: None,
        },
    )]))
    .unwrap();
    e.dispatch(&tx(vec![add_clip("c1", INTERVIEW, VIDEO_TRACK, s(0))]))
        .unwrap();
    let seq = e.project().active().unwrap();
    assert_eq!((seq.width, seq.height), (1080, 1920));
}

#[test]
fn positions_are_snapped_to_the_nearest_frame() {
    let mut e = editor();
    // 1 s + 0,4 frame → 1 s ; la position tombe toujours sur une frame entière.
    let almost = s(1) + Flicks(frames(1).0 * 4 / 10);
    e.dispatch(&tx(vec![add_clip("lg", LOGO, VIDEO_TRACK, almost)]))
        .unwrap();
    assert_eq!(clip(&e, "lg").timeline_start, s(1));
}

#[test]
fn a_clip_cannot_overlap_another_one() {
    let mut e = editor_with_interview();
    assert!(matches!(
        err(&mut e, vec![add_clip("c2", LOGO, VIDEO_TRACK, s(5))]),
        CommandError::Overlap { .. }
    ));
}

#[test]
fn a_video_cannot_go_on_an_audio_track() {
    let mut e = editor();
    assert!(matches!(
        err(&mut e, vec![add_clip("c", INTERVIEW, AUDIO_TRACK, s(0))]),
        CommandError::WrongTrackKind { .. }
    ));
}

#[test]
fn adding_fails_when_no_audio_track_is_free_for_the_linked_audio() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_clip("m", MUSIC, AUDIO_TRACK, s(0))]))
        .unwrap();
    assert!(matches!(
        err(&mut e, vec![add_clip("c", INTERVIEW, VIDEO_TRACK, s(0))]),
        CommandError::NoFreeAudioTrack { .. }
    ));
}

#[test]
fn a_clip_cannot_extend_past_the_end_of_its_media() {
    let mut e = editor();
    let mut add = add_clip("c", INTERVIEW, VIDEO_TRACK, s(0));
    if let Command::AddClip(c) = &mut add {
        c.source_in = Some(s(8));
        c.duration = Some(s(5));
    }
    assert!(matches!(
        err(&mut e, vec![add]),
        CommandError::BeyondMediaEnd { .. }
    ));
}

#[test]
fn clip_ids_must_be_unique() {
    let mut e = editor_with_interview();
    assert!(matches!(
        err(&mut e, vec![add_clip("c1", LOGO, VIDEO_TRACK, s(20))]),
        CommandError::DuplicateId { .. }
    ));
}

#[test]
fn a_negative_position_is_rejected() {
    let mut e = editor();
    assert!(matches!(
        err(&mut e, vec![add_clip("c", LOGO, VIDEO_TRACK, s(-1))]),
        CommandError::OutOfRange { .. }
    ));
}

// --- MoveClip -----------------------------------------------------------------------------

#[test]
fn moving_a_clip_moves_its_linked_clips() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::MoveClip(MoveClip {
        clip: ClipId::new("c1"),
        track: None,
        at: s(3),
    })]))
    .unwrap();
    assert_eq!(clip(&e, "c1").timeline_start, s(3));
    assert_eq!(clip(&e, "c1.a1").timeline_start, s(3));
}

#[test]
fn moving_to_another_track_keeps_linked_clips_on_their_track() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        Command::AddTrack(AddTrack {
            id: TrackId::new("v2"),
            kind: TrackKind::Video,
            index: None,
            name: None,
        }),
        Command::MoveClip(MoveClip {
            clip: ClipId::new("c1"),
            track: Some(TrackId::new("v2")),
            at: s(1),
        }),
    ]))
    .unwrap();
    assert_eq!(track_clips(&e, "v2"), vec!["c1"]);
    assert_eq!(track_clips(&e, AUDIO_TRACK), vec!["c1.a1"]);
    assert_eq!(clip(&e, "c1.a1").timeline_start, s(1));
}

#[test]
fn moving_onto_a_track_of_the_other_kind_fails() {
    let mut e = editor_with_interview();
    let error = err(
        &mut e,
        vec![Command::MoveClip(MoveClip {
            clip: ClipId::new("c1"),
            track: Some(TrackId::new(AUDIO_TRACK)),
            at: s(20),
        })],
    );
    assert!(matches!(error, CommandError::WrongTrackKind { .. }));
}

#[test]
fn moving_a_missing_clip_fails() {
    let mut e = editor();
    let error = err(
        &mut e,
        vec![Command::MoveClip(MoveClip {
            clip: ClipId::new("nope"),
            track: None,
            at: s(0),
        })],
    );
    assert!(matches!(error, CommandError::ClipNotFound { .. }));
}

// --- TrimClip -----------------------------------------------------------------------------

fn trim(clip: &str, edge: Edge, delta: Flicks, ripple: bool) -> Command {
    Command::TrimClip(TrimClip {
        clip: ClipId::new(clip),
        edge,
        delta,
        ripple,
    })
}

#[test]
fn trimming_the_start_moves_the_start_and_the_source_in() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![trim("c1", Edge::Start, s(2), false)]))
        .unwrap();
    let c = clip(&e, "c1");
    assert_eq!(
        (c.timeline_start, c.source_in, c.duration),
        (s(2), s(2), s(8))
    );
    assert_eq!(clip(&e, "c1.a1").duration, s(8));
}

#[test]
fn ripple_trimming_the_end_pulls_the_following_clips() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add_clip("lg", LOGO, VIDEO_TRACK, s(10))]))
        .unwrap();
    e.dispatch(&tx(vec![trim("c1", Edge::End, s(-4), true)]))
        .unwrap();
    assert_eq!(clip(&e, "c1").duration, s(6));
    assert_eq!(clip(&e, "lg").timeline_start, s(6));
}

#[test]
fn ripple_trimming_the_start_keeps_the_clip_in_place() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add_clip("lg", LOGO, VIDEO_TRACK, s(10))]))
        .unwrap();
    e.dispatch(&tx(vec![trim("c1", Edge::Start, s(3), true)]))
        .unwrap();
    let c = clip(&e, "c1");
    assert_eq!(
        (c.timeline_start, c.source_in, c.duration),
        (s(0), s(3), s(7))
    );
    assert_eq!(clip(&e, "lg").timeline_start, s(7));
}

#[test]
fn trimming_past_the_media_end_stops_at_the_media_end() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![trim("c1", Edge::End, s(-4), false)]))
        .unwrap();
    // 6 s d'un média de 10 s : on tire de 9 s, le clip s'arrête à la fin du média.
    e.dispatch(&tx(vec![trim("c1", Edge::End, s(9), false)]))
        .unwrap();
    assert_eq!(clip(&e, "c1").duration, s(10));
    assert_eq!(clip(&e, "c1.a1").duration, s(10));
}

#[test]
fn trimming_before_the_media_start_stops_at_the_media_start() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![trim("c1", Edge::Start, s(3), false)]))
        .unwrap();
    e.dispatch(&tx(vec![trim("c1", Edge::Start, s(-5), false)]))
        .unwrap();
    let c = clip(&e, "c1");
    assert_eq!(
        (c.timeline_start, c.source_in, c.duration),
        (s(0), s(0), s(10))
    );
}

#[test]
fn trimming_a_clip_to_nothing_fails() {
    let mut e = editor_with_interview();
    assert!(matches!(
        err(&mut e, vec![trim("c1", Edge::End, s(-10), false)]),
        CommandError::OutOfRange { .. }
    ));
}

// --- SplitClip ----------------------------------------------------------------------------

fn split(clip: &str, at: Flicks, new_id: &str) -> Command {
    Command::SplitClip(SplitClip {
        clip: ClipId::new(clip),
        at,
        new_id: ClipId::new(new_id),
    })
}

#[test]
fn splitting_cuts_the_clip_and_its_linked_clips() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![split("c1", s(4), "r")])).unwrap();
    assert_eq!(track_clips(&e, VIDEO_TRACK), vec!["c1", "r"]);
    assert_eq!(track_clips(&e, AUDIO_TRACK), vec!["c1.a1", "r.2"]);
    let right = clip(&e, "r");
    assert_eq!(
        (right.timeline_start, right.source_in, right.duration),
        (s(4), s(4), s(6))
    );
    assert_eq!(clip(&e, "c1").duration, s(4));
    // Les deux moitiés droites sont liées entre elles, pas aux moitiés gauches.
    assert_eq!(clip(&e, "r.2").link, right.link);
    assert_ne!(clip(&e, "c1").link, right.link);
}

#[test]
fn splitting_keeps_the_animation_continuous() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c1"),
            prop: PropPath::Scale,
            time: s(0),
            value: PropValue::Number(1.0),
            easing: None,
        }),
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c1"),
            prop: PropPath::Scale,
            time: s(10),
            value: PropValue::Number(2.0),
            easing: None,
        }),
        split("c1", s(5), "r"),
    ]))
    .unwrap();
    assert_eq!(clip(&e, "c1").props.transform.scale.value_at(s(5)), 1.5);
    assert_eq!(clip(&e, "r").props.transform.scale.value_at(s(0)), 1.5);
    assert_eq!(clip(&e, "r").props.transform.scale.value_at(s(5)), 2.0);
}

#[test]
fn splitting_at_the_clip_edge_fails() {
    let mut e = editor_with_interview();
    assert!(matches!(
        err(&mut e, vec![split("c1", s(0), "r")]),
        CommandError::NotInsideClip { .. }
    ));
    assert!(matches!(
        err(&mut e, vec![split("c1", s(10), "r")]),
        CommandError::NotInsideClip { .. }
    ));
}

// --- DeleteClips / RippleDeleteRange ------------------------------------------------------

#[test]
fn deleting_a_clip_deletes_its_linked_clips() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::DeleteClips(DeleteClips {
        clips: vec![ClipId::new("c1")],
        ripple: false,
    })]))
    .unwrap();
    assert!(!has_clip(&e, "c1") && !has_clip(&e, "c1.a1"));
}

#[test]
fn ripple_delete_closes_the_gap_on_the_same_tracks() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add_clip("lg", LOGO, VIDEO_TRACK, s(10))]))
        .unwrap();
    e.dispatch(&tx(vec![Command::DeleteClips(DeleteClips {
        clips: vec![ClipId::new("c1")],
        ripple: true,
    })]))
    .unwrap();
    assert_eq!(clip(&e, "lg").timeline_start, s(0));
}

fn ripple_range(tracks: &[&str], start: Flicks, end: Flicks) -> Command {
    Command::RippleDeleteRange(RippleDeleteRange {
        tracks: tracks.iter().map(|t| TrackId::new(*t)).collect(),
        start,
        end,
        id_prefix: "rd".into(),
    })
}

#[test]
fn ripple_delete_range_removes_the_middle_of_a_clip() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![ripple_range(
        &[VIDEO_TRACK, AUDIO_TRACK],
        s(2),
        s(5),
    )]))
    .unwrap();
    let left = clip(&e, "c1");
    assert_eq!((left.timeline_start, left.duration), (s(0), s(2)));
    let right_id = &track_clips(&e, VIDEO_TRACK)[1];
    let right = clip(&e, right_id);
    assert_eq!(
        (right.timeline_start, right.source_in, right.duration),
        (s(2), s(5), s(5))
    );
    let seq = e.project().active().unwrap();
    assert_eq!(seq.duration(), s(7));
}

#[test]
fn ripple_delete_range_keeps_linked_clips_in_sync() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![ripple_range(
        &[VIDEO_TRACK, AUDIO_TRACK],
        s(2),
        s(5),
    )]))
    .unwrap();
    let video_right = clip(&e, &track_clips(&e, VIDEO_TRACK)[1]).clone();
    let audio_right = clip(&e, &track_clips(&e, AUDIO_TRACK)[1]).clone();
    assert_eq!(video_right.link, audio_right.link);
    assert_eq!(
        (video_right.timeline_start, video_right.duration),
        (audio_right.timeline_start, audio_right.duration)
    );
}

#[test]
fn ripple_delete_range_on_only_one_side_of_a_link_fails() {
    let mut e = editor_with_interview();
    assert!(matches!(
        err(&mut e, vec![ripple_range(&[VIDEO_TRACK], s(2), s(5))]),
        CommandError::LinkDesync { .. }
    ));
}

#[test]
fn ripple_delete_range_trims_clips_crossing_the_edges() {
    let mut e = editor();
    e.dispatch(&tx(vec![
        add_clip("a", LOGO, VIDEO_TRACK, s(0)),
        add_clip("b", LOGO, VIDEO_TRACK, s(5)),
    ]))
    .unwrap();
    // [3, 7) mord sur la fin de a et le début de b.
    e.dispatch(&tx(vec![ripple_range(&[VIDEO_TRACK], s(3), s(7))]))
        .unwrap();
    assert_eq!(
        (clip(&e, "a").timeline_start, clip(&e, "a").duration),
        (s(0), s(3))
    );
    assert_eq!(
        (clip(&e, "b").timeline_start, clip(&e, "b").duration),
        (s(3), s(3))
    );
}

#[test]
fn ripple_delete_range_needs_end_after_start() {
    let mut e = editor_with_interview();
    assert!(matches!(
        err(&mut e, vec![ripple_range(&[VIDEO_TRACK], s(5), s(5))]),
        CommandError::OutOfRange { .. }
    ));
}

// --- SetClipEnabled -----------------------------------------------------------------------

#[test]
fn disabling_a_clip_disables_its_linked_clips() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::SetClipEnabled(SetClipEnabled {
        clips: vec![ClipId::new("c1")],
        enabled: false,
    })]))
    .unwrap();
    assert!(!clip(&e, "c1").enabled && !clip(&e, "c1.a1").enabled);
}

// --- SetBlendMode -------------------------------------------------------------------------

#[test]
fn a_blend_mode_goes_on_the_video_clip_only_and_undoes() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::SetBlendMode(SetBlendMode {
        clips: vec![ClipId::new("c1")],
        mode: BlendMode::Screen,
    })]))
    .unwrap();
    assert_eq!(clip(&e, "c1").props.blend_mode, BlendMode::Screen);
    assert_eq!(clip(&e, "c1.a1").props.blend_mode, BlendMode::Normal);
    e.undo().unwrap();
    assert_eq!(clip(&e, "c1").props.blend_mode, BlendMode::Normal);
}

#[test]
fn a_blend_mode_on_an_audio_clip_is_refused() {
    let mut e = editor_with_interview();
    let error = err(
        &mut e,
        vec![Command::SetBlendMode(SetBlendMode {
            clips: vec![ClipId::new("c1.a1")],
            mode: BlendMode::Add,
        })],
    );
    assert!(matches!(error, CommandError::WrongTrackKind { .. }));
}

#[test]
fn the_normal_blend_mode_is_not_written_in_the_project_file() {
    let json = serde_json::to_value(ClipProps::default()).unwrap();
    assert!(json.get("blend_mode").is_none());
    let props = ClipProps {
        blend_mode: BlendMode::Multiply,
        ..ClipProps::default()
    };
    let json = serde_json::to_value(&props).unwrap();
    assert_eq!(json["blend_mode"], "multiply");
}

// --- SetClipProp / keyframes --------------------------------------------------------------

fn set_prop(clip: &str, prop: PropPath, value: PropValue) -> Command {
    Command::SetClipProp(SetClipProp {
        clip: ClipId::new(clip),
        prop,
        value,
    })
}

#[test]
fn setting_the_volume_makes_it_constant() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![set_prop(
        "c1.a1",
        PropPath::VolumeDb,
        PropValue::Number(-18.0),
    )]))
    .unwrap();
    assert_eq!(clip(&e, "c1.a1").props.volume_db, Animatable::Static(-18.0));
}

#[test]
fn setting_the_position_takes_a_vector() {
    let mut e = editor_with_interview();
    let v = Vec2 { x: 100.0, y: -40.0 };
    e.dispatch(&tx(vec![set_prop(
        "c1",
        PropPath::Position,
        PropValue::Vec2(v),
    )]))
    .unwrap();
    assert_eq!(
        clip(&e, "c1").props.transform.position,
        Animatable::Static(v)
    );
}

#[test]
fn a_property_rejects_a_value_of_the_wrong_type() {
    let mut e = editor_with_interview();
    let error = err(
        &mut e,
        vec![set_prop("c1", PropPath::Position, PropValue::Number(1.0))],
    );
    assert!(matches!(error, CommandError::WrongValueType { .. }));
}

#[test]
fn opacity_must_stay_between_0_and_1() {
    let mut e = editor_with_interview();
    let error = err(
        &mut e,
        vec![set_prop("c1", PropPath::Opacity, PropValue::Number(1.5))],
    );
    assert!(matches!(error, CommandError::OutOfRange { .. }));
}

#[test]
fn non_finite_values_are_rejected() {
    let mut e = editor_with_interview();
    let error = err(
        &mut e,
        vec![set_prop("c1", PropPath::Scale, PropValue::Number(f32::NAN))],
    );
    assert!(matches!(error, CommandError::OutOfRange { .. }));
}

fn key(clip: &str, prop: PropPath, time: Flicks, value: f32) -> Command {
    Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new(clip),
        prop,
        time,
        value: PropValue::Number(value),
        easing: None,
    })
}

#[test]
fn setting_a_keyframe_animates_the_property() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        key("c1", PropPath::Scale, s(0), 1.0),
        key("c1", PropPath::Scale, s(10), 1.1),
    ]))
    .unwrap();
    let scale = &clip(&e, "c1").props.transform.scale;
    assert!(matches!(scale, Animatable::Keyframed(k) if k.len() == 2));
    assert!((scale.value_at(s(5)) - 1.05).abs() < 1e-6);
}

#[test]
fn setting_a_keyframe_twice_at_the_same_time_replaces_it() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        key("c1", PropPath::Opacity, s(1), 0.2),
        key("c1", PropPath::Opacity, s(1), 0.8),
    ]))
    .unwrap();
    assert!(
        matches!(&clip(&e, "c1").props.opacity, Animatable::Keyframed(k) if k.len() == 1 && k[0].value == 0.8)
    );
}

#[test]
fn a_keyframe_outside_the_clip_is_rejected() {
    let mut e = editor_with_interview();
    assert!(matches!(
        err(&mut e, vec![key("c1", PropPath::Scale, s(11), 1.0)]),
        CommandError::OutOfRange { .. }
    ));
}

#[test]
fn removing_the_last_keyframe_makes_the_property_constant() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![key("c1", PropPath::Rotation, s(2), 45.0)]))
        .unwrap();
    e.dispatch(&tx(vec![Command::RemoveKeyframe(RemoveKeyframe {
        clip: ClipId::new("c1"),
        prop: PropPath::Rotation,
        time: s(2),
    })]))
    .unwrap();
    assert_eq!(
        clip(&e, "c1").props.transform.rotation,
        Animatable::Static(45.0)
    );
}

#[test]
fn removing_a_missing_keyframe_fails() {
    let mut e = editor_with_interview();
    let error = err(
        &mut e,
        vec![Command::RemoveKeyframe(RemoveKeyframe {
            clip: ClipId::new("c1"),
            prop: PropPath::Scale,
            time: s(1),
        })],
    );
    assert!(matches!(error, CommandError::KeyframeNotFound { .. }));
}

#[test]
fn trimming_the_start_keeps_keyframes_on_the_same_content() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![key("c1", PropPath::Scale, s(5), 2.0)]))
        .unwrap();
    e.dispatch(&tx(vec![trim("c1", Edge::Start, s(2), false)]))
        .unwrap();
    assert!(
        matches!(&clip(&e, "c1").props.transform.scale, Animatable::Keyframed(k) if k[0].time == s(3))
    );
}

// --- Pistes --------------------------------------------------------------------------------

#[test]
fn a_new_track_goes_after_the_tracks_of_the_same_kind() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::AddTrack(AddTrack {
        id: TrackId::new("v2"),
        kind: TrackKind::Video,
        index: None,
        name: None,
    })]))
    .unwrap();
    let seq = e.project().active().unwrap();
    let names: Vec<_> = seq.tracks.iter().map(|t| t.name.clone()).collect();
    assert_eq!(names, vec!["V1", "V2", "A1"]);
}

#[test]
fn a_locked_track_cannot_be_modified() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::SetTrackState(SetTrackState {
        track: TrackId::new(AUDIO_TRACK),
        muted: None,
        solo: None,
        locked: Some(true),
        name: None,
        volume_db: None,
        pan: None,
        role: None,
        ducking: None,
    })]))
    .unwrap();
    // Déplacer la vidéo déplacerait aussi son audio lié, sur la piste verrouillée.
    let error = err(
        &mut e,
        vec![Command::MoveClip(MoveClip {
            clip: ClipId::new("c1"),
            track: None,
            at: s(2),
        })],
    );
    assert!(matches!(error, CommandError::TrackLocked { .. }));
}

#[test]
fn a_locked_track_cannot_be_removed() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::SetTrackState(SetTrackState {
        track: TrackId::new(VIDEO_TRACK),
        muted: None,
        solo: None,
        locked: Some(true),
        name: None,
        volume_db: None,
        pan: None,
        role: None,
        ducking: None,
    })]))
    .unwrap();
    let error = err(
        &mut e,
        vec![Command::RemoveTrack(RemoveTrack {
            track: TrackId::new(VIDEO_TRACK),
        })],
    );
    assert!(matches!(error, CommandError::TrackLocked { .. }));
}

#[test]
fn muting_a_track_is_recorded() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::SetTrackState(SetTrackState {
        track: TrackId::new(AUDIO_TRACK),
        muted: Some(true),
        solo: None,
        locked: None,
        name: Some("Voix".into()),
        volume_db: None,
        pan: None,
        role: None,
        ducking: None,
    })]))
    .unwrap();
    let track = e
        .project()
        .active()
        .unwrap()
        .tracks
        .iter()
        .find(|t| t.id.0 == AUDIO_TRACK)
        .unwrap()
        .clone();
    assert!(track.muted);
    assert_eq!(track.name, "Voix");
}

#[test]
fn an_invalid_frame_rate_is_rejected() {
    let mut e = editor();
    let error = err(
        &mut e,
        vec![Command::SetSequenceSettings(SetSequenceSettings {
            width: None,
            height: None,
            fps: Some(editor_core::Rational { num: 0, den: 1 }),
            auto_settings: None,
            conform: None,
            micro_fades: None,
        })],
    );
    assert!(matches!(error, CommandError::OutOfRange { .. }));
}

// --- Liens ---------------------------------------------------------------------------------

#[test]
fn unlinked_clips_move_independently() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        Command::UnlinkClips(UnlinkClips {
            clips: vec![ClipId::new("c1"), ClipId::new("c1.a1")],
        }),
        Command::MoveClip(MoveClip {
            clip: ClipId::new("c1"),
            track: None,
            at: s(2),
        }),
    ]))
    .unwrap();
    assert_eq!(clip(&e, "c1.a1").timeline_start, s(0));
}

#[test]
fn only_clips_with_the_same_span_can_be_linked() {
    let mut e = editor();
    e.dispatch(&tx(vec![
        add_clip("lg", LOGO, VIDEO_TRACK, s(0)),
        add_clip("m", MUSIC, AUDIO_TRACK, s(0)),
    ]))
    .unwrap();
    let error = err(
        &mut e,
        vec![Command::LinkClips(LinkClips {
            clips: vec![ClipId::new("lg"), ClipId::new("m")],
            link: LinkId::new("l"),
        })],
    );
    assert_eq!(error, CommandError::CannotLink);
}

// --- Marqueurs -----------------------------------------------------------------------------

fn marker(id: &str, seconds: i64) -> Marker {
    Marker {
        id: MarkerId::new(id),
        time: s(seconds),
        duration: Flicks::ZERO,
        label: id.into(),
        color: MarkerColor::Blue,
        author: None,
        resolved: false,
        anchor: Default::default(),
    }
}

#[test]
fn markers_stay_sorted_by_time() {
    let mut e = editor();
    e.dispatch(&tx(vec![
        Command::AddMarker(AddMarker {
            marker: marker("late", 9),
        }),
        Command::AddMarker(AddMarker {
            marker: marker("early", 1),
        }),
    ]))
    .unwrap();
    let ids: Vec<_> = e
        .project()
        .active()
        .unwrap()
        .markers
        .iter()
        .map(|m| m.id.0.clone())
        .collect();
    assert_eq!(ids, vec!["early", "late"]);
}

#[test]
fn a_marker_can_be_resolved_then_removed() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::AddMarker(AddMarker {
        marker: marker("m", 1),
    })]))
    .unwrap();
    e.dispatch(&tx(vec![Command::UpdateMarker(UpdateMarker {
        id: MarkerId::new("m"),
        time: None,
        duration: None,
        label: None,
        color: None,
        resolved: Some(true),
    })]))
    .unwrap();
    assert!(e.project().active().unwrap().markers[0].resolved);
    e.dispatch(&tx(vec![Command::RemoveMarker(RemoveMarker {
        id: MarkerId::new("m"),
    })]))
    .unwrap();
    assert!(e.project().active().unwrap().markers.is_empty());
}

fn clip_marker(id: &str, seconds: i64, clip: &str) -> Marker {
    Marker {
        anchor: MarkerAnchor::Clip {
            clip: ClipId::new(clip),
            source_time: Flicks::ZERO,
        },
        ..marker(id, seconds)
    }
}

fn marker_at(e: &editor_core::Editor, id: &str) -> Marker {
    e.project()
        .active()
        .unwrap()
        .markers
        .iter()
        .find(|m| m.id.0 == id)
        .cloned()
        .unwrap_or_else(|| panic!("marqueur {id} introuvable"))
}

fn add(marker: Marker) -> Command {
    Command::AddMarker(AddMarker { marker })
}

#[test]
fn a_clip_marker_follows_its_clip_when_the_clip_moves() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add(clip_marker("m", 4, "c1"))]))
        .unwrap();
    e.dispatch(&tx(vec![Command::MoveClip(MoveClip {
        clip: ClipId::new("c1"),
        track: None,
        at: s(3),
    })]))
    .unwrap();
    assert_eq!(marker_at(&e, "m").time, s(7));
}

#[test]
fn a_clip_marker_stays_on_its_media_frame_when_the_head_is_trimmed() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add(clip_marker("m", 4, "c1"))]))
        .unwrap();
    // Début rogné d'1 s sans ripple : le clip commence à 1 s, l'image du marqueur aussi.
    e.dispatch(&tx(vec![trim("c1", Edge::Start, s(1), false)]))
        .unwrap();
    assert_eq!(marker_at(&e, "m").time, s(4));
    // Avec ripple, le clip recule à 0 : l'image (4 s du média) est maintenant à 3 s.
    e.dispatch(&tx(vec![trim("c1", Edge::Start, s(1), true)]))
        .unwrap();
    assert_eq!(marker_at(&e, "m").time, s(3));
}

#[test]
fn a_clip_marker_moves_to_the_right_half_when_its_clip_is_split_before_it() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add(clip_marker("before", 2, "c1")),
        add(clip_marker("after", 7, "c1")),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![split("c1", s(5), "c2")])).unwrap();
    let anchor_of = |id: &str| match marker_at(&e, id).anchor {
        MarkerAnchor::Clip { clip, .. } => clip.0,
        other => panic!("ancrage inattendu : {other:?}"),
    };
    assert_eq!(anchor_of("before"), "c1");
    assert_eq!(anchor_of("after"), "c2");
    assert_eq!(marker_at(&e, "after").time, s(7));
}

#[test]
fn a_clip_marker_is_kept_inside_its_clip_when_added_or_moved_outside() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add(clip_marker("m", 30, "c1"))]))
        .unwrap();
    assert_eq!(marker_at(&e, "m").time, s(10));
    e.dispatch(&tx(vec![Command::UpdateMarker(UpdateMarker {
        id: MarkerId::new("m"),
        time: Some(s(2)),
        duration: None,
        label: None,
        color: None,
        resolved: None,
    })]))
    .unwrap();
    assert_eq!(
        marker_at(&e, "m").anchor,
        MarkerAnchor::Clip {
            clip: ClipId::new("c1"),
            source_time: s(2),
        }
    );
}

#[test]
fn deleting_a_clip_removes_its_markers_but_not_the_others() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add(clip_marker("on-clip", 4, "c1")),
        add(marker("on-ruler", 4)),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![Command::DeleteClips(DeleteClips {
        clips: vec![ClipId::new("c1")],
        ripple: false,
    })]))
    .unwrap();
    let ids: Vec<_> = e
        .project()
        .active()
        .unwrap()
        .markers
        .iter()
        .map(|m| m.id.0.clone())
        .collect();
    assert_eq!(ids, vec!["on-ruler"]);
    // Annuler rend le clip ET son marqueur.
    e.undo().unwrap();
    assert_eq!(marker_at(&e, "on-clip").time, s(4));
}

#[test]
fn a_clip_marker_follows_its_clip_onto_another_track() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        Command::AddTrack(AddTrack {
            id: TrackId::new("v2"),
            kind: TrackKind::Video,
            index: None,
            name: None,
        }),
        add(clip_marker("m", 4, "c1")),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![Command::MoveClip(MoveClip {
        clip: ClipId::new("c1"),
        track: Some(TrackId::new("v2")),
        at: s(2),
    })]))
    .unwrap();
    let m = marker_at(&e, "m");
    assert_eq!(m.time, s(6));
    assert!(matches!(m.anchor, MarkerAnchor::Clip { clip, .. } if clip.0 == "c1"));
}

#[test]
fn a_marker_attached_to_an_unknown_clip_is_refused() {
    let mut e = editor_with_interview();
    let error = err(&mut e, vec![add(clip_marker("m", 1, "nope"))]);
    assert!(matches!(error, CommandError::ClipNotFound { .. }));
}

#[test]
fn updating_a_missing_marker_fails() {
    let mut e = editor();
    let error = err(
        &mut e,
        vec![Command::RemoveMarker(RemoveMarker {
            id: MarkerId::new("nope"),
        })],
    );
    assert!(matches!(error, CommandError::MarkerNotFound { .. }));
}

// --- Undo, redo, preview ----------------------------------------------------------------------

#[test]
fn undo_and_redo_switch_between_snapshots() {
    let mut e = editor_with_interview();
    let with_clip = e.project().clone();
    e.undo().unwrap();
    assert!(!has_clip(&e, "c1"));
    e.redo().unwrap();
    assert_eq!(e.project(), &with_clip);
}

#[test]
fn a_new_action_after_undo_drops_the_redo_branch() {
    let mut e = editor_with_interview();
    e.undo().unwrap();
    e.dispatch(&tx(vec![add_clip("lg", LOGO, VIDEO_TRACK, s(0))]))
        .unwrap();
    assert_eq!(e.redo(), Err(CommandError::NothingToRedo));
}

#[test]
fn the_history_is_bounded_by_its_limit() {
    let mut e = editor_core::Editor::with_limit(editor().project().clone(), 3);
    for i in 0..10 {
        e.dispatch(&tx(vec![add_clip(
            &format!("l{i}"),
            LOGO,
            VIDEO_TRACK,
            s(i * 5),
        )]))
        .unwrap();
    }
    assert_eq!(e.history().len(), 4); // état courant + 3 annulations
}

#[test]
fn going_back_in_history_keeps_later_states_for_redo() {
    let mut e = editor();
    let start = e.current_snapshot();
    e.dispatch(&tx(vec![add_clip("a", LOGO, VIDEO_TRACK, s(0))]))
        .unwrap();
    e.dispatch(&tx(vec![add_clip("b", LOGO, VIDEO_TRACK, s(5))]))
        .unwrap();
    e.go_to(start).unwrap();
    assert!(!has_clip(&e, "a"));
    e.redo().unwrap();
    e.redo().unwrap();
    assert!(has_clip(&e, "b"));
}

#[test]
fn preview_reports_the_changes_without_applying_them() {
    let e = {
        let mut e = editor_with_interview();
        e.dispatch(&tx(vec![add_clip("lg", LOGO, VIDEO_TRACK, s(10))]))
            .unwrap();
        e
    };
    let before = e.project().clone();
    let diff = e
        .preview(&tx(vec![ripple_range(
            &[VIDEO_TRACK, AUDIO_TRACK],
            s(2),
            s(5),
        )]))
        .unwrap();
    assert_eq!(e.project(), &before);
    assert_eq!(diff.duration_before, s(15));
    assert_eq!(diff.duration_after, s(12));
    assert_eq!(diff.added, vec![ClipId::new("rd.1"), ClipId::new("rd.2")]);
    assert_eq!(
        diff.modified,
        vec![ClipId::new("c1"), ClipId::new("c1.a1"), ClipId::new("lg")]
    );
    assert!(diff.removed.is_empty());
}

#[test]
fn an_invalid_preview_returns_the_error() {
    let e = editor_with_interview();
    assert!(matches!(
        e.preview(&tx(vec![split("c1", s(0), "r")])),
        Err(CommandError::NotInsideClip { .. })
    ));
}
