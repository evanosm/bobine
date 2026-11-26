//! `ReplaceClipMedia` (lot P5 des plugins) : un clip lit le rendu de Scaline à la même place.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::CommandError;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;

const RENDER: &str = "render";

/// L'interview posée à 0 (vidéo + son lié), et un rendu de `seconds` s sans son importé.
fn editor_with_render(seconds: i64, kind: MediaKind) -> editor_core::Editor {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: MediaId::new(RENDER),
                path: "/rendus/render.mov".into(),
                fingerprint: "fp-render".into(),
            }],
        }),
        Command::SetMediaInfo(SetMediaInfo {
            media: MediaId::new(RENDER),
            info: MediaInfo {
                kind,
                duration: s(seconds),
                width: 3840,
                height: 2160,
                fps: fps30(),
                audio_streams: 0,
            },
        }),
    ]))
    .unwrap();
    e
}

fn replace(clip: &str, media: &str, source_in: editor_core::Flicks) -> Command {
    Command::ReplaceClipMedia(ReplaceClipMedia {
        clip: ClipId::new(clip),
        media: MediaId::new(media),
        source_in,
    })
}

#[test]
fn the_clip_shows_the_new_media_at_the_same_place_and_keeps_its_settings() {
    let mut e = editor_with_render(10, MediaKind::Video);
    e.dispatch(&tx(vec![Command::SetClipProp(SetClipProp {
        clip: ClipId::new("c1"),
        prop: PropPath::Opacity,
        value: PropValue::Number(0.5),
    })]))
    .unwrap();
    let before = clip(&e, "c1").clone();
    e.dispatch(&tx(vec![replace("c1", RENDER, s(0))])).unwrap();
    let after = clip(&e, "c1");
    assert_eq!(after.media(), Some(&MediaId::new(RENDER)));
    assert_eq!(after.timeline_start, before.timeline_start);
    assert_eq!(after.duration, before.duration);
    assert_eq!(after.link, before.link);
    assert_eq!(after.props, before.props);
}

#[test]
fn the_linked_audio_keeps_playing_the_original() {
    let mut e = editor_with_render(10, MediaKind::Video);
    e.dispatch(&tx(vec![replace("c1", RENDER, s(0))])).unwrap();
    let audio = track_clips(&e, AUDIO_TRACK);
    assert_eq!(audio.len(), 1);
    let audio = clip(&e, &audio[0]);
    assert_eq!(audio.media(), Some(&MediaId::new(INTERVIEW)));
    assert_eq!(audio.link, clip(&e, "c1").link);
}

#[test]
fn replacing_the_media_is_one_undo_step() {
    let mut e = editor_with_render(10, MediaKind::Video);
    let before = clip(&e, "c1").clone();
    e.dispatch(&tx(vec![replace("c1", RENDER, s(0))])).unwrap();
    e.undo().unwrap();
    assert_eq!(clip(&e, "c1"), &before);
    e.redo().unwrap();
    assert_eq!(clip(&e, "c1").media(), Some(&MediaId::new(RENDER)));
}

#[test]
fn the_new_media_must_be_long_enough_for_what_the_clip_plays() {
    // Le clip lit 10 s : un rendu de 10 s suffit depuis 0, pas depuis 1 s.
    let mut e = editor_with_render(10, MediaKind::Video);
    let error = e
        .dispatch(&tx(vec![replace("c1", RENDER, s(1))]))
        .unwrap_err();
    assert!(matches!(error, CommandError::BeyondMediaEnd { .. }));
    let short = editor_with_render(5, MediaKind::Video)
        .dispatch(&tx(vec![replace("c1", RENDER, s(0))]))
        .unwrap_err();
    assert!(matches!(short, CommandError::BeyondMediaEnd { .. }));
}

#[test]
fn a_negative_source_in_is_refused() {
    let mut e = editor_with_render(10, MediaKind::Video);
    let error = e
        .dispatch(&tx(vec![replace("c1", RENDER, s(-1))]))
        .unwrap_err();
    assert!(matches!(error, CommandError::OutOfRange { .. }));
}

#[test]
fn a_media_without_image_is_refused() {
    let mut e = editor_with_interview();
    let error = e
        .dispatch(&tx(vec![replace("c1", MUSIC, s(0))]))
        .unwrap_err();
    assert!(matches!(error, CommandError::OutOfRange { .. }));
}

#[test]
fn a_media_not_analysed_yet_is_refused() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::ImportMedia(ImportMedia {
        assets: vec![ImportedAsset {
            id: MediaId::new(RENDER),
            path: "/rendus/render.mov".into(),
            fingerprint: "fp-render".into(),
        }],
    })]))
    .unwrap();
    let error = e
        .dispatch(&tx(vec![replace("c1", RENDER, s(0))]))
        .unwrap_err();
    assert!(matches!(error, CommandError::MediaNotReady { .. }));
}

#[test]
fn only_a_media_clip_on_a_video_track_can_change_its_media() {
    let mut e = editor_with_render(10, MediaKind::Video);
    let audio = track_clips(&e, AUDIO_TRACK)[0].clone();
    let error = e
        .dispatch(&tx(vec![replace(&audio, RENDER, s(0))]))
        .unwrap_err();
    assert!(matches!(error, CommandError::WrongClipKind { .. }));

    e.dispatch(&tx(vec![Command::AddTextClip(AddTextClip {
        id: ClipId::new("t1"),
        track: TrackId::new(VIDEO_TRACK),
        at: s(20),
        duration: Some(s(2)),
        text: "Titre".into(),
        style: None,
        position: None,
        mode: None,
    })]))
    .unwrap();
    let error = e
        .dispatch(&tx(vec![replace("t1", RENDER, s(0))]))
        .unwrap_err();
    assert!(matches!(error, CommandError::WrongClipKind { .. }));
}

#[test]
fn a_still_image_can_replace_the_media_whatever_its_length() {
    let mut e = editor_with_render(0, MediaKind::Image);
    e.dispatch(&tx(vec![replace("c1", RENDER, s(0))])).unwrap();
    assert_eq!(clip(&e, "c1").media(), Some(&MediaId::new(RENDER)));
}

#[test]
fn a_slowed_down_clip_needs_only_the_media_it_plays() {
    // À 50 %, le clip de 10 s lit toujours 10 s de média (il dure 20 s).
    let mut e = editor_with_render(10, MediaKind::Video);
    e.dispatch(&tx(vec![Command::SetClipSpeed(SetClipSpeed {
        clips: vec![ClipId::new("c1")],
        rate: 0.5,
        ripple: true,
    })]))
    .unwrap();
    e.dispatch(&tx(vec![replace("c1", RENDER, s(0))])).unwrap();
    assert_eq!(clip(&e, "c1").duration, s(20));
}
