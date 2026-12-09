//! V1 : réglages de composition modifiables à tout moment, plusieurs séquences, plages
//! marquées sur les médias (dérush). Critère de knowledge/12 : « projet 16:9 de 50 clips →
//! 9:16 en Remplir, puis 30 → 25 i/s : une transaction chacun, invariants verts, Ctrl+Z
//! revient à l'identique ».
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::sequences::moved_cuts;
use editor_core::{CommandError, Editor, Flicks, Rational};

fn fps25() -> Rational {
    Rational::new_unchecked(25, 1)
}

fn settings(
    width: Option<u32>,
    height: Option<u32>,
    fps: Option<Rational>,
    conform: Option<ConformStrategy>,
) -> Command {
    Command::SetSequenceSettings(SetSequenceSettings {
        width,
        height,
        fps,
        auto_settings: None,
        conform,
        micro_fades: None,
    })
}

fn static_value<T: Copy>(a: &Animatable<T>) -> T {
    match a {
        Animatable::Static(v) => *v,
        Animatable::Keyframed(keys) => keys[0].value,
    }
}

/// 50 clips de l'interview (vidéo + son lié) bout à bout, de 31 à 80 images à 30 i/s : des
/// longueurs qui ne tombent pas toutes sur la grille de 25 i/s.
fn fifty_clips() -> Editor {
    let mut e = editor();
    let mut at = Flicks::ZERO;
    let mut list = Vec::new();
    for n in 0..50 {
        let duration = frames(31 + n);
        list.push(Command::AddClip(AddClip {
            id: ClipId::new(format!("c{n}")),
            media: MediaId::new(INTERVIEW),
            track: TrackId::new(VIDEO_TRACK),
            at,
            source_in: Some(frames(n % 7)),
            duration: Some(duration),
            mode: None,
        }));
        at = at + duration;
    }
    e.dispatch(&tx(list)).expect("50 clips");
    e
}

/// Invariants vérifiables de l'extérieur : clips sur la grille, liens synchrones, pas de
/// chevauchement (les autres sont revérifiés par `dispatch` à chaque transaction).
fn assert_clean(e: &Editor) {
    let seq = e.project().active().expect("séquence active");
    for track in seq.tracks.iter() {
        for pair in track.clips.iter().collect::<Vec<_>>().windows(2) {
            assert!(pair[0].end() <= pair[1].timeline_start, "chevauchement");
        }
        for clip in track.clips.iter() {
            let on_grid = |t: Flicks| Flicks::from_frame(t.to_frame_nearest(seq.fps), seq.fps) == t;
            assert!(
                on_grid(clip.timeline_start) && on_grid(clip.duration),
                "hors grille"
            );
            assert!(clip.duration > Flicks::ZERO);
        }
    }
}

#[test]
fn going_vertical_with_fill_then_25_fps_is_one_undoable_step_each() {
    let mut e = fifty_clips();
    let start = e.project().clone();

    e.dispatch(&tx(vec![settings(
        Some(1080),
        Some(1920),
        None,
        Some(ConformStrategy::Fill),
    )]))
    .expect("9:16 en Remplir");
    let vertical = e.project().clone();
    let seq = vertical.active().unwrap();
    assert_eq!((seq.width, seq.height), (1080, 1920));
    // Remplir : une source 16:9 couvre toute la hauteur du cadre vertical.
    let scale = static_value(&common::clip(&e, "c0").props.transform.scale);
    let fit = 1080.0 / 1920.0; // échelle « ajustée » d'une source 1920×1080 dans 1080×1920
    assert!(
        (1080.0 * fit * scale - 1920.0).abs() < 0.5,
        "hauteur couverte"
    );
    assert_clean(&e);

    e.dispatch(&tx(vec![settings(None, None, Some(fps25()), None)]))
        .expect("30 → 25 i/s");
    assert_eq!(e.project().active().unwrap().fps, fps25());
    assert_clean(&e);
    // Les clips liés restent ensemble, et la séquence garde à peu près sa durée.
    let before = vertical.active().unwrap().duration();
    let after = e.project().active().unwrap().duration();
    assert!((after - before).0.abs() <= Flicks::from_frame(1, fps25()).0);

    e.undo().unwrap();
    assert_eq!(e.project(), &vertical, "un Ctrl+Z annule la cadence");
    e.undo().unwrap();
    assert_eq!(e.project(), &start, "un Ctrl+Z annule le format");
}

#[test]
fn fit_keeps_the_whole_old_frame_visible() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::SetClipProp(SetClipProp {
        clip: ClipId::new("c1"),
        prop: PropPath::Position,
        value: PropValue::Vec2(Vec2 { x: 100.0, y: 0.0 }),
    })]))
    .unwrap();
    e.dispatch(&tx(vec![settings(
        Some(1080),
        Some(1920),
        None,
        Some(ConformStrategy::Fit),
    )]))
    .unwrap();
    let t = &common::clip(&e, "c1").props.transform;
    // Ajuster : l'échelle relative au cadre ne change pas, la position suit le cadre.
    assert!((static_value(&t.scale) - 1.0).abs() < 1e-5);
    assert!((static_value(&t.position).x - 100.0 * 1080.0 / 1920.0).abs() < 1e-3);
}

#[test]
fn keep_pixel_size_leaves_clips_at_their_pixel_size_and_centered() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![settings(
        Some(3840),
        Some(2160),
        None,
        Some(ConformStrategy::KeepPixelSize),
    )]))
    .unwrap();
    let t = &common::clip(&e, "c1").props.transform;
    // Source 1080p dans un cadre 4K : ajustée = ×2 ; taille en pixels gardée = échelle 0,5.
    assert!((static_value(&t.scale) - 0.5).abs() < 1e-5);
    assert_eq!(static_value(&t.position), Vec2::ZERO);
}

#[test]
fn keyframed_scale_is_conformed_on_every_keyframe() {
    let mut e = editor_with_interview();
    for (time, value) in [(s(0), 1.0), (s(2), 2.0)] {
        e.dispatch(&tx(vec![Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c1"),
            prop: PropPath::Scale,
            time,
            value: PropValue::Number(value),
            easing: None,
        })]))
        .unwrap();
    }
    e.dispatch(&tx(vec![settings(
        Some(1080),
        Some(1920),
        None,
        Some(ConformStrategy::Fill),
    )]))
    .unwrap();
    let Animatable::Keyframed(keys) = &common::clip(&e, "c1").props.transform.scale else {
        panic!("l'échelle doit rester animée");
    };
    assert!((keys[1].value / keys[0].value - 2.0).abs() < 1e-4);
}

#[test]
fn the_dialog_can_count_the_cuts_that_will_move() {
    let e = fifty_clips();
    let seq = e.project().active().unwrap();
    assert_eq!(moved_cuts(seq, fps30()), 0, "même cadence : rien ne bouge");
    let moving = moved_cuts(seq, fps25());
    assert!(moving > 0 && moving <= 51, "{moving} coupes");
}

#[test]
fn a_frame_rate_change_keeps_clip_content_in_place() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::AddClip(AddClip {
        id: ClipId::new("c1"),
        media: MediaId::new(INTERVIEW),
        track: TrackId::new(VIDEO_TRACK),
        at: frames(1), // 1/30 s
        source_in: Some(frames(10)),
        duration: Some(frames(31)),
        mode: None,
    })]))
    .unwrap();
    e.dispatch(&tx(vec![settings(None, None, Some(fps25()), None)]))
        .unwrap();
    let c = common::clip(&e, "c1");
    // 1/30 s → image 1 à 25 i/s (1/25 s) ; le point d'entrée avance d'autant.
    assert_eq!(c.timeline_start, Flicks::from_frame(1, fps25()));
    assert_eq!(c.source_in, frames(10) + (c.timeline_start - frames(1)));
    // Le son lié a suivi exactement.
    let audio = common::clip(&e, "c1.a1");
    assert_eq!(
        (audio.timeline_start, audio.duration),
        (c.timeline_start, c.duration)
    );
}

#[test]
fn a_format_change_touching_a_locked_track_is_refused() {
    let mut e = editor_with_interview();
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
    let error = e
        .dispatch(&tx(vec![settings(
            Some(1080),
            Some(1920),
            None,
            Some(ConformStrategy::Fill),
        )]))
        .unwrap_err();
    assert!(matches!(error, CommandError::TrackLocked { .. }));
}

// --- Plusieurs compositions --------------------------------------------------------------

#[test]
fn a_new_sequence_becomes_active_with_its_own_tracks() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::CreateSequence(CreateSequence {
        id: SequenceId::new("vertical"),
        name: "Vertical".into(),
        width: Some(1080),
        height: Some(1920),
        fps: None,
    })]))
    .unwrap();
    let seq = e.project().active().unwrap();
    assert_eq!(seq.id.0, "vertical");
    assert_eq!((seq.width, seq.height), (1080, 1920));
    assert!(!seq.auto_settings);
    let tracks: Vec<&str> = seq.tracks.iter().map(|t| t.id.0.as_str()).collect();
    assert_eq!(tracks, ["vertical.v1", "vertical.a1"]);
    assert_eq!(e.project().sequences.len(), 2);
}

#[test]
fn duplicating_a_sequence_copies_the_edit_with_derived_ids() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::DuplicateSequence(DuplicateSequence {
        sequence: SequenceId::new("s"),
        new_id: SequenceId::new("copy"),
        name: Some("Version verticale".into()),
    })]))
    .unwrap();
    let copy = e.project().active().unwrap();
    assert_eq!(copy.name, "Version verticale");
    let ids: Vec<&str> = copy
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .map(|c| c.id.0.as_str())
        .collect();
    assert_eq!(ids, ["copy.c1", "copy.c1.a1"]);
    // Puis la copie passe en vertical sans toucher l'original.
    e.dispatch(&tx(vec![settings(
        Some(1080),
        Some(1920),
        None,
        Some(ConformStrategy::Fill),
    )]))
    .unwrap();
    let original = e
        .project()
        .sequences
        .iter()
        .find(|s| s.id.0 == "s")
        .unwrap();
    assert_eq!((original.width, original.height), (1920, 1080));
}

#[test]
fn sequences_can_be_renamed_and_switched() {
    let mut e = editor();
    e.dispatch(&tx(vec![
        Command::CreateSequence(CreateSequence {
            id: SequenceId::new("b"),
            name: "B".into(),
            width: None,
            height: None,
            fps: None,
        }),
        Command::RenameSequence(RenameSequence {
            sequence: SequenceId::new("s"),
            name: "  Interview  ".into(),
        }),
        Command::SetActiveSequence(SetActiveSequence {
            sequence: SequenceId::new("s"),
        }),
    ]))
    .unwrap();
    let active = e.project().active().unwrap();
    assert_eq!(
        (active.id.0.as_str(), active.name.as_str()),
        ("s", "Interview")
    );
}

#[test]
fn a_sequence_id_must_be_unique_among_all_ids() {
    let mut e = editor_with_interview();
    let error = e
        .dispatch(&tx(vec![Command::CreateSequence(CreateSequence {
            id: SequenceId::new("c1"), // déjà l'id d'un clip
            name: "X".into(),
            width: None,
            height: None,
            fps: None,
        })]))
        .unwrap_err();
    assert!(matches!(error, CommandError::DuplicateId { .. }));
}

#[test]
fn switching_to_an_unknown_sequence_is_refused() {
    let mut e = editor();
    let error = e
        .dispatch(&tx(vec![Command::SetActiveSequence(SetActiveSequence {
            sequence: SequenceId::new("nope"),
        })]))
        .unwrap_err();
    assert!(matches!(error, CommandError::SequenceNotFound { .. }));
}

fn delete(sequence: &str) -> Command {
    Command::DeleteSequence(DeleteSequence {
        sequence: SequenceId::new(sequence),
    })
}

/// Trois compositions `s`, `b`, `c` dans cet ordre ; `c` (la dernière créée) est active.
fn three_sequences() -> Editor {
    let mut e = editor_with_interview();
    let create = |id: &str| {
        Command::CreateSequence(CreateSequence {
            id: SequenceId::new(id),
            name: id.to_uppercase(),
            width: None,
            height: None,
            fps: None,
        })
    };
    e.dispatch(&tx(vec![create("b"), create("c")])).unwrap();
    e
}

fn sequence_ids(e: &Editor) -> Vec<&str> {
    e.project()
        .sequences
        .iter()
        .map(|s| s.id.0.as_str())
        .collect()
}

#[test]
fn deleting_the_active_sequence_shows_the_next_tab_and_one_undo_brings_it_back() {
    let mut e = three_sequences();
    e.dispatch(&tx(vec![
        Command::SetActiveSequence(SetActiveSequence {
            sequence: SequenceId::new("s"),
        }),
        delete("s"),
    ]))
    .unwrap();
    assert_eq!(sequence_ids(&e), ["b", "c"]);
    assert_eq!(e.project().active_sequence.0, "b");
    // Les médias restent dans le projet.
    assert!(e.project().asset(&MediaId::new(INTERVIEW)).is_some());
    e.undo().unwrap();
    assert_eq!(sequence_ids(&e), ["s", "b", "c"]);
    assert_eq!(e.project().active_sequence.0, "c");
    let restored = &e.project().sequences[0];
    assert!(
        restored
            .tracks
            .iter()
            .any(|t| t.clips.iter().any(|c| c.id.0 == "c1"))
    );
}

#[test]
fn deleting_the_last_tab_while_it_is_active_shows_the_previous_one() {
    let mut e = three_sequences();
    e.dispatch(&tx(vec![delete("c")])).unwrap();
    assert_eq!(e.project().active_sequence.0, "b");
}

#[test]
fn deleting_another_sequence_keeps_the_active_one() {
    let mut e = three_sequences();
    e.dispatch(&tx(vec![delete("s")])).unwrap();
    assert_eq!(e.project().active_sequence.0, "c");
}

#[test]
fn the_last_sequence_of_a_project_cannot_be_deleted() {
    let mut e = editor_with_interview();
    let error = e.dispatch(&tx(vec![delete("s")])).unwrap_err();
    assert!(matches!(error, CommandError::LastSequence { .. }));
    assert_eq!(sequence_ids(&e), ["s"]);
}

#[test]
fn deleting_an_unknown_sequence_is_refused() {
    let mut e = three_sequences();
    let error = e.dispatch(&tx(vec![delete("nope")])).unwrap_err();
    assert!(matches!(error, CommandError::SequenceNotFound { .. }));
}

// --- Plages des médias (dérush) ------------------------------------------------------------

fn range(id: &str, kind: MediaRangeKind, start: Flicks, end: Flicks) -> Command {
    Command::SetMediaRange(SetMediaRange {
        media: MediaId::new(INTERVIEW),
        id: RangeId::new(id),
        kind,
        start,
        end,
        label: None,
        group: None,
        by_ai: false,
    })
}

fn ranges(e: &Editor) -> Vec<MediaRange> {
    e.project()
        .asset(&MediaId::new(INTERVIEW))
        .unwrap()
        .ranges
        .clone()
}

#[test]
fn favorites_and_rejects_are_project_data_and_undoable() {
    let mut e = editor();
    e.dispatch(&tx(vec![
        range("f1", MediaRangeKind::Favorite, s(5), s(8)),
        range("r1", MediaRangeKind::Rejected, s(0), s(2)),
    ]))
    .unwrap();
    let list = ranges(&e);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id.0, "r1", "triées par début");
    e.undo().unwrap();
    assert!(ranges(&e).is_empty());
}

#[test]
fn an_ai_range_keeps_its_group_and_origin() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::SetMediaRange(SetMediaRange {
        media: MediaId::new(INTERVIEW),
        id: RangeId::new("d1"),
        kind: MediaRangeKind::Maybe,
        start: s(1),
        end: s(3),
        label: Some("prise hésitante".into()),
        group: Some("g1".into()),
        by_ai: true,
    })]))
    .unwrap();
    let list = ranges(&e);
    assert_eq!(list[0].kind, MediaRangeKind::Maybe);
    assert_eq!(list[0].group.as_deref(), Some("g1"));
    assert!(list[0].by_ai);
}

/// Un projet 10 (plages faites à la main, sans `group` ni `by_ai`) s'ouvre au format courant sans perte.
#[test]
fn a_format_10_project_with_hand_ranges_opens_at_the_current_format() {
    let mut e = editor();
    e.dispatch(&tx(vec![range("f1", MediaRangeKind::Favorite, s(1), s(3))]))
        .unwrap();
    let mut value = serde_json::to_value(e.project()).unwrap();
    value["format_version"] = 10.into();
    let range_json = &value["media"][0]["ranges"][0];
    assert!(range_json.get("group").is_none() && range_json.get("by_ai").is_none());
    let dir = std::env::temp_dir()
        .join("editor-core-tests")
        .join("compositions-v10-ranges");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p.json");
    std::fs::write(&path, value.to_string()).unwrap();
    let loaded = editor_core::persist::load_project(&path).unwrap();
    assert_eq!(loaded.format_version, editor_core::model::FORMAT_VERSION);
    assert_eq!(&loaded, e.project());
    let range = &loaded.asset(&MediaId::new(INTERVIEW)).unwrap().ranges[0];
    assert_eq!((range.group.clone(), range.by_ai), (None, false));
}

#[test]
fn a_media_has_at_most_one_marked_range() {
    let mut e = editor();
    e.dispatch(&tx(vec![range("m1", MediaRangeKind::Marked, s(1), s(3))]))
        .unwrap();
    e.dispatch(&tx(vec![range("m2", MediaRangeKind::Marked, s(4), s(6))]))
        .unwrap();
    let list = ranges(&e);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id.0, "m2");
}

#[test]
fn setting_an_existing_range_id_changes_it() {
    let mut e = editor();
    e.dispatch(&tx(vec![range("f1", MediaRangeKind::Favorite, s(1), s(3))]))
        .unwrap();
    e.dispatch(&tx(vec![range("f1", MediaRangeKind::Rejected, s(1), s(4))]))
        .unwrap();
    let list = ranges(&e);
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].kind, list[0].end),
        (MediaRangeKind::Rejected, s(4))
    );
}

#[test]
fn a_range_beyond_the_media_end_or_empty_is_refused() {
    let mut e = editor();
    for (start, end) in [(s(5), s(11)), (s(3), s(3)), (Flicks(-1), s(1))] {
        let error = e
            .dispatch(&tx(vec![range("f", MediaRangeKind::Favorite, start, end)]))
            .unwrap_err();
        assert!(matches!(error, CommandError::OutOfRange { .. }));
    }
}

#[test]
fn removing_a_range_needs_an_existing_id() {
    let mut e = editor();
    e.dispatch(&tx(vec![range("f1", MediaRangeKind::Favorite, s(1), s(3))]))
        .unwrap();
    e.dispatch(&tx(vec![Command::RemoveMediaRange(RemoveMediaRange {
        media: MediaId::new(INTERVIEW),
        id: RangeId::new("f1"),
    })]))
    .unwrap();
    assert!(ranges(&e).is_empty());
    let error = e
        .dispatch(&tx(vec![Command::RemoveMediaRange(RemoveMediaRange {
            media: MediaId::new(INTERVIEW),
            id: RangeId::new("f1"),
        })]))
        .unwrap_err();
    assert!(matches!(error, CommandError::RangeNotFound { .. }));
}

#[test]
fn a_range_id_cannot_reuse_another_object_id() {
    let mut e = editor_with_interview();
    let error = e
        .dispatch(&tx(vec![range("c1", MediaRangeKind::Favorite, s(1), s(3))]))
        .unwrap_err();
    assert!(matches!(error, CommandError::DuplicateId { .. }));
}

#[test]
fn the_preview_counts_changed_ranges_and_settings() {
    let e = editor_with_interview();
    let diff = e
        .preview(&tx(vec![range("f1", MediaRangeKind::Favorite, s(1), s(3))]))
        .unwrap();
    assert_eq!(diff.ranges_changed, 1);
    assert!(!diff.settings_changed);
    let diff = e
        .preview(&tx(vec![settings(
            Some(1080),
            Some(1920),
            None,
            Some(ConformStrategy::Fill),
        )]))
        .unwrap();
    assert!(diff.settings_changed);
    assert_eq!(
        diff.modified.len(),
        1,
        "seul le clip vidéo change d'échelle"
    );
}

#[test]
fn a_project_saved_before_v1_loads_without_ranges() {
    let json = r#"{"id":"m","path":"/a.mp4","fingerprint":"f","info":null}"#;
    let asset: MediaAsset = serde_json::from_str(json).unwrap();
    assert!(asset.ranges.is_empty());
    let json = r#"{"width":1080,"height":null,"fps":null,"auto_settings":null}"#;
    let command: SetSequenceSettings = serde_json::from_str(json).unwrap();
    assert_eq!(command.conform, None);
}
