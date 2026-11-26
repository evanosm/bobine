//! Son : volume et panoramique des pistes, rôles, ducking, nettoyage de la voix. Les tests
//! décrivent le comportement attendu.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::persist::{load_project, save_project};
use editor_core::{CommandError, Editor, Flicks};

#[test]
fn track_volume_and_pan_are_set_on_the_mixing_desk() {
    let mut e = editor_with_interview();
    let mix = |volume_db, pan| {
        Command::SetTrackState(SetTrackState {
            track: TrackId::new(AUDIO_TRACK),
            muted: None,
            solo: None,
            locked: None,
            name: None,
            volume_db,
            pan,
            role: None,
            ducking: None,
        })
    };
    e.dispatch(&tx(vec![mix(Some(-6.0), Some(-0.5))])).unwrap();
    let track = &e.project().active().unwrap().tracks[1];
    assert_eq!((track.volume_db, track.pan), (-6.0, -0.5));
    assert!(e.dispatch(&tx(vec![mix(None, Some(2.0))])).is_err());
    assert!(e.dispatch(&tx(vec![mix(Some(30.0), None)])).is_err());
}

#[test]
fn a_track_role_is_kept_changed_and_undone() {
    let mut e = editor_with_interview();
    let set_role = |role| {
        Command::SetTrackState(SetTrackState {
            track: TrackId::new(AUDIO_TRACK),
            muted: None,
            solo: None,
            locked: None,
            name: None,
            volume_db: None,
            pan: None,
            role,
            ducking: None,
        })
    };
    let role = |e: &Editor| e.project().active().unwrap().tracks[1].role;
    assert_eq!(role(&e), TrackRole::Unset);
    e.dispatch(&tx(vec![set_role(Some(TrackRole::Voice))]))
        .unwrap();
    assert_eq!(role(&e), TrackRole::Voice);
    // Sans rôle dans la commande, le rôle ne change pas.
    e.dispatch(&tx(vec![set_role(None)])).unwrap();
    assert_eq!(role(&e), TrackRole::Voice);
    e.undo().unwrap();
    e.undo().unwrap();
    assert_eq!(role(&e), TrackRole::Unset);
}

fn duck(change: DuckingChange) -> Command {
    Command::SetTrackState(SetTrackState {
        track: TrackId::new(AUDIO_TRACK),
        muted: None,
        solo: None,
        locked: None,
        name: None,
        volume_db: None,
        pan: None,
        role: None,
        ducking: Some(change),
    })
}

#[test]
fn ducking_is_a_track_setting_changed_in_one_undo_step_without_keyframes() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_clip("m", MUSIC, AUDIO_TRACK, s(0))]))
        .unwrap();
    let ducking = |e: &Editor| e.project().active().unwrap().tracks[1].ducking;
    assert!(!ducking(&e).enabled, "coupé par défaut");
    e.dispatch(&tx(vec![duck(DuckingChange {
        enabled: Some(true),
        ..DuckingChange::default()
    })]))
    .unwrap();
    e.dispatch(&tx(vec![duck(DuckingChange {
        amount_db: Some(-18.0),
        ..DuckingChange::default()
    })]))
    .unwrap();
    assert!(ducking(&e).enabled);
    assert_eq!(ducking(&e).amount_db, -18.0);
    // Aucun keyframe : le mixeur calcule la baisse en direct.
    assert!(matches!(
        clip(&e, "m").props.volume_db,
        Animatable::Static(_)
    ));
    // Un réglage = une étape d'annulation.
    e.undo().unwrap();
    assert_eq!(ducking(&e).amount_db, -12.0);
    assert!(ducking(&e).enabled);
    e.undo().unwrap();
    assert_eq!(ducking(&e), TrackDucking::default());
}

#[test]
fn an_out_of_range_ducking_is_refused_and_changes_nothing() {
    let mut e = editor_with_interview();
    let refused = e.dispatch(&tx(vec![duck(DuckingChange {
        enabled: Some(true),
        amount_db: Some(-80.0),
        ..DuckingChange::default()
    })]));
    assert!(refused.is_err());
    assert!(!e.project().active().unwrap().tracks[1].ducking.enabled);
}

#[test]
fn a_ducked_track_is_saved_and_reopened_identically() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![duck(DuckingChange {
        enabled: Some(true),
        amount_db: Some(-20.0),
        attack: Some(Flicks::ZERO),
        release: Some(Flicks::from_seconds(1)),
    })]))
    .unwrap();
    let dir = std::env::temp_dir().join(format!("bobine-ducking-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("project.json");
    save_project(&path, e.project()).unwrap();
    let loaded = load_project(&path).unwrap();
    assert_eq!(&loaded, e.project());
    std::fs::remove_dir_all(&dir).ok();
}

fn clean(clip: &str, amount: f32) -> Command {
    Command::SetCleanVoice(SetCleanVoice {
        clips: vec![ClipId::new(clip)],
        amount,
    })
}

#[test]
fn cleaning_the_voice_is_set_on_an_audio_clip_and_undone() {
    let mut e = editor_with_interview();
    assert_eq!(clip(&e, "c1.a1").props.clean_voice, 0.0);
    e.dispatch(&tx(vec![clean("c1.a1", 0.8)])).unwrap();
    assert_eq!(clip(&e, "c1.a1").props.clean_voice, 0.8);
    e.undo().unwrap();
    assert_eq!(clip(&e, "c1.a1").props.clean_voice, 0.0);
}

#[test]
fn cleaning_the_voice_is_refused_on_a_picture_or_out_of_bounds() {
    let mut e = editor_with_interview();
    assert!(matches!(
        e.dispatch(&tx(vec![clean("c1", 0.5)])),
        Err(CommandError::WrongClipKind { .. })
    ));
    assert!(e.dispatch(&tx(vec![clean("c1.a1", 1.5)])).is_err());
    assert!(e.dispatch(&tx(vec![clean("c1.a1", -0.1)])).is_err());
}

#[test]
fn a_cleaned_voice_is_saved_and_reopened_identically() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![clean("c1.a1", 1.0)])).unwrap();
    let dir = std::env::temp_dir().join(format!("bobine-audio-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("project.json");
    save_project(&path, e.project()).unwrap();
    let loaded = load_project(&path).unwrap();
    assert_eq!(&loaded, e.project());
    assert_eq!(loaded.format_version, FORMAT_VERSION);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_track_volume_set_from_the_track_header_can_be_undone_in_one_step() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::SetTrackState(SetTrackState {
        track: TrackId::new(AUDIO_TRACK),
        muted: None,
        solo: None,
        locked: None,
        name: None,
        volume_db: Some(-9.0),
        pan: None,
        role: None,
        ducking: None,
    })]))
    .unwrap();
    assert_eq!(e.project().active().unwrap().tracks[1].volume_db, -9.0);
    e.undo().unwrap();
    assert_eq!(e.project().active().unwrap().tracks[1].volume_db, 0.0);
}
