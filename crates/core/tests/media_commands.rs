//! Retirer et relier un média (audit UX du 2026-11-24, panneau Médias).

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::CommandError;
use editor_core::command::*;
use editor_core::ids::*;

#[test]
fn a_media_still_used_by_a_clip_cannot_be_removed() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_clip("c1", INTERVIEW, VIDEO_TRACK, s(0))]))
        .unwrap();
    let error = e
        .dispatch(&tx(vec![Command::RemoveMedia(RemoveMedia {
            media: MediaId::new(INTERVIEW),
        })]))
        .unwrap_err();
    assert!(matches!(error, CommandError::OutOfRange { .. }));
    assert!(e.project().asset(&MediaId::new(INTERVIEW)).is_some());
}

#[test]
fn an_unused_media_is_removed_and_the_removal_can_be_undone() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::RemoveMedia(RemoveMedia {
        media: MediaId::new(LOGO),
    })]))
    .unwrap();
    assert!(e.project().asset(&MediaId::new(LOGO)).is_none());
    e.undo().unwrap();
    assert!(e.project().asset(&MediaId::new(LOGO)).is_some());
}

#[test]
fn relinking_a_media_changes_its_file_and_asks_for_a_new_probe() {
    let mut e = editor();
    let effects = e
        .dispatch(&tx(vec![Command::RelinkMedia(RelinkMedia {
            media: MediaId::new(INTERVIEW),
            path: "/nouveau/interview.mp4".into(),
            fingerprint: "fp2".into(),
        })]))
        .unwrap();
    let asset = e.project().asset(&MediaId::new(INTERVIEW)).unwrap();
    assert_eq!(asset.path, "/nouveau/interview.mp4");
    assert!(asset.info.is_none());
    assert_eq!(effects.len(), 1);
}
