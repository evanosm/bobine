//! Ce que le lecteur doit afficher et faire entendre à un instant donné (knowledge/03,
//! « Lecture et rendu » et « Audio »).

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::playback::*;
use editor_core::{Editor, Flicks};
use pretty_assertions::assert_eq;

fn seq(e: &Editor) -> &Sequence {
    e.project().active().unwrap()
}

fn layer_ids(e: &Editor, t: Flicks) -> Vec<String> {
    video_layers_at(seq(e), t)
        .into_iter()
        .map(|l| l.clip.0)
        .collect()
}

fn source_ids(e: &Editor, t: Flicks) -> Vec<String> {
    audio_sources_at(seq(e), t)
        .into_iter()
        .map(|s| s.clip.0)
        .collect()
}

fn add_track(e: &mut Editor, id: &str, kind: TrackKind, index: Option<u32>) {
    e.dispatch(&tx(vec![Command::AddTrack(AddTrack {
        id: TrackId::new(id),
        kind,
        index,
        name: None,
    })]))
    .unwrap();
}

fn track_state(e: &mut Editor, track: &str, muted: Option<bool>, solo: Option<bool>) {
    e.dispatch(&tx(vec![Command::SetTrackState(SetTrackState {
        track: TrackId::new(track),
        muted,
        solo,
        locked: None,
        name: None,
        volume_db: None,
        pan: None,
        role: None,
        ducking: None,
    })]))
    .unwrap();
}

#[test]
fn a_clip_shows_the_matching_source_time() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::AddClip(AddClip {
        id: ClipId::new("c"),
        media: MediaId::new(INTERVIEW),
        track: TrackId::new(VIDEO_TRACK),
        at: s(2),
        source_in: Some(s(3)),
        duration: Some(s(4)),
        mode: None,
    })]))
    .unwrap();
    let layers = video_layers_at(seq(&e), s(5));
    assert_eq!(layers.len(), 1);
    assert!(
        matches!(layers[0].content, LayerContent::Media { source_time, .. } if source_time == s(6))
    );
}

#[test]
fn nothing_is_shown_before_a_clip_or_at_its_end() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_clip("c", INTERVIEW, VIDEO_TRACK, s(2))]))
        .unwrap();
    assert!(layer_ids(&e, s(1)).is_empty());
    assert_eq!(layer_ids(&e, s(2)), vec!["c"]);
    // L'intervalle est [début, fin[ : à la fin exacte, le clip n'est plus visible.
    assert!(layer_ids(&e, s(12)).is_empty());
}

#[test]
fn the_track_displayed_highest_is_drawn_last() {
    let mut e = editor();
    // « top » est insérée en première position : elle est affichée au-dessus de V1.
    add_track(&mut e, "top", TrackKind::Video, Some(0));
    e.dispatch(&tx(vec![
        add_clip("under", LOGO, VIDEO_TRACK, s(0)),
        add_clip("over", LOGO, "top", s(0)),
    ]))
    .unwrap();
    assert_eq!(layer_ids(&e, s(1)), vec!["under", "over"]);
}

#[test]
fn a_hidden_track_and_a_disabled_clip_are_not_drawn() {
    let mut e = editor();
    add_track(&mut e, "v2", TrackKind::Video, None);
    e.dispatch(&tx(vec![
        add_clip("a", LOGO, VIDEO_TRACK, s(0)),
        add_clip("b", LOGO, "v2", s(0)),
        Command::SetClipEnabled(SetClipEnabled {
            clips: vec![ClipId::new("b")],
            enabled: false,
        }),
    ]))
    .unwrap();
    track_state(&mut e, VIDEO_TRACK, Some(true), None);
    assert!(layer_ids(&e, s(1)).is_empty());
}

#[test]
fn keyframed_properties_are_evaluated_at_the_playhead() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_clip("c", LOGO, VIDEO_TRACK, s(1))]))
        .unwrap();
    for (time, value) in [(s(0), 1.0), (s(2), 2.0)] {
        e.dispatch(&tx(vec![Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c"),
            prop: PropPath::Scale,
            time,
            value: PropValue::Number(value),
            easing: Some(Easing::Linear),
        })]))
        .unwrap();
    }
    // Timeline 2 s = 1 s dans le clip : à mi-chemin entre 1.0 et 2.0.
    let layer = &video_layers_at(seq(&e), s(2))[0];
    assert!((layer.scale - 1.5).abs() < 1e-4);
}

#[test]
fn a_fully_transparent_clip_is_skipped() {
    let mut e = editor();
    e.dispatch(&tx(vec![
        add_clip("c", LOGO, VIDEO_TRACK, s(0)),
        Command::SetClipProp(SetClipProp {
            clip: ClipId::new("c"),
            prop: PropPath::Opacity,
            value: PropValue::Number(0.0),
        }),
    ]))
    .unwrap();
    assert!(layer_ids(&e, s(1)).is_empty());
}

#[test]
fn a_linked_audio_clip_plays_its_own_source_stream() {
    let e = editor_with_interview();
    let sources = audio_sources_at(seq(&e), s(1));
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].clip.0, "c1.a1");
    assert_eq!(sources[0].audio_stream, 0);
    assert_eq!(sources[0].gain, 1.0);
}

#[test]
fn volume_in_db_becomes_a_linear_gain() {
    assert_eq!(db_to_gain(0.0), 1.0);
    assert!((db_to_gain(-6.0) - 0.501).abs() < 1e-3);
    assert!((db_to_gain(-20.0) - 0.1).abs() < 1e-6);
    assert_eq!(db_to_gain(-120.0), 0.0);
}

#[test]
fn a_muted_audio_track_is_silent() {
    let mut e = editor_with_interview();
    track_state(&mut e, AUDIO_TRACK, Some(true), None);
    assert!(source_ids(&e, s(1)).is_empty());
}

#[test]
fn a_solo_track_silences_the_others() {
    let mut e = editor_with_interview();
    add_track(&mut e, "a2", TrackKind::Audio, None);
    e.dispatch(&tx(vec![add_clip("m", MUSIC, "a2", s(0))]))
        .unwrap();
    assert_eq!(source_ids(&e, s(1)), vec!["c1.a1", "m"]);
    track_state(&mut e, "a2", None, Some(true));
    assert_eq!(source_ids(&e, s(1)), vec!["m"]);
}

#[test]
fn clips_about_to_start_are_listed_for_preopening() {
    let mut e = editor();
    e.dispatch(&tx(vec![
        add_clip("now", LOGO, VIDEO_TRACK, s(0)),
        add_clip("soon", LOGO, VIDEO_TRACK, s(5)),
        add_clip("later", LOGO, VIDEO_TRACK, s(20)),
    ]))
    .unwrap();
    // Fenêtre [4 s, 6 s[ : « now » (0-5 s) est en cours, « soon » (5-10 s) va commencer.
    let ids: Vec<String> = video_clips_in_range(seq(&e), s(4), s(6))
        .into_iter()
        .map(|c| c.clip.id.0.clone())
        .collect();
    assert_eq!(ids, vec!["now", "soon"]);
}

#[test]
fn a_split_audio_clip_keeps_its_source_stream() {
    let mut e = editor();
    // Une source avec deux pistes audio : deux clips liés, flux 0 et 1.
    e.dispatch(&tx(vec![Command::SetMediaInfo(SetMediaInfo {
        media: MediaId::new(INTERVIEW),
        info: MediaInfo {
            kind: MediaKind::Video,
            duration: s(10),
            width: 1920,
            height: 1080,
            fps: fps30(),
            audio_streams: 2,
        },
    })]))
    .unwrap();
    add_track(&mut e, "a2", TrackKind::Audio, None);
    e.dispatch(&tx(vec![add_clip("c", INTERVIEW, VIDEO_TRACK, s(0))]))
        .unwrap();
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("c"),
        at: s(5),
        new_id: ClipId::new("r"),
    })]))
    .unwrap();
    let streams: Vec<u32> = audio_sources_at(seq(&e), s(7))
        .into_iter()
        .map(|s| s.audio_stream)
        .collect();
    assert_eq!(streams, vec![0, 1]);
}
