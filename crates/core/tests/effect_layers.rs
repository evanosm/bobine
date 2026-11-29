//! Calques d'effets et effets de piste à la lecture (0.6-F) : ce que `video_layers_at` donne au
//! rendu. L'image elle-même est vérifiée par `crates/render/tests/effect_layers_render.rs` et la
//! référence `12-effect-layers` de l'app.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::clip_effects::{EffectKind, ImageEffect};
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::playback::{LayerContent, VideoLayer, video_layers_at};
use editor_core::{Editor, Flicks};

fn add_track(id: &str, index: u32) -> Command {
    Command::AddTrack(AddTrack {
        id: TrackId::new(id),
        kind: TrackKind::Video,
        index: Some(index),
        name: None,
    })
}

fn effect_layer(id: &str, track: &str, at: Flicks, duration: Flicks) -> Command {
    Command::AddAdjustmentLayer(AddAdjustmentLayer {
        id: ClipId::new(id),
        track: TrackId::new(track),
        at,
        duration: Some(duration),
        mode: None,
    })
}

fn clip_effect(clip: &str, id: &str, kind: EffectKind) -> Command {
    Command::AddEffect(AddEffect {
        clips: vec![ClipId::new(clip)],
        effect: EffectId::new(id),
        kind,
        preset: None,
        index: None,
    })
}

fn track_effect(track: &str, id: &str, kind: EffectKind) -> Command {
    Command::AddTrackEffect(AddTrackEffect {
        track: TrackId::new(track),
        effect: EffectId::new(id),
        kind,
        preset: None,
        index: None,
    })
}

fn layers(e: &Editor, t: Flicks) -> Vec<VideoLayer> {
    video_layers_at(e.project().active().unwrap(), t)
}

fn kinds(layer: &VideoLayer) -> Vec<&'static str> {
    layer
        .effects
        .iter()
        .map(|e| match e {
            ImageEffect::Blur { .. } => "blur",
            ImageEffect::MotionBlur { .. } => "motion blur",
            ImageEffect::Color(_) => "color",
            ImageEffect::Vignette { .. } => "vignette",
            ImageEffect::Flash { .. } => "flash",
            ImageEffect::CornerPin { .. } => "corner_pin",
            _ => "other",
        })
        .collect()
}

/// Interview sur `s.v1` (le bas), piste `fx` au-dessus.
fn scene() -> Editor {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add_track("fx", 0)])).unwrap();
    e
}

#[test]
fn track_effects_come_after_the_clip_effects() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        clip_effect("c1", "own", EffectKind::Vignette),
        track_effect(VIDEO_TRACK, "track", EffectKind::GaussianBlur),
    ]))
    .unwrap();
    let all = layers(&e, s(1));
    assert_eq!(kinds(&all[0]), ["vignette", "blur"]);
}

#[test]
fn a_track_effect_reaches_every_clip_of_the_track() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        add_clip("c2", LOGO, VIDEO_TRACK, s(12)),
        track_effect(VIDEO_TRACK, "track", EffectKind::Vignette),
    ]))
    .unwrap();
    assert_eq!(kinds(&layers(&e, s(1))[0]), ["vignette"]);
    assert_eq!(kinds(&layers(&e, s(13))[0]), ["vignette"]);
}

#[test]
fn a_disabled_track_effect_costs_nothing() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        track_effect(VIDEO_TRACK, "track", EffectKind::Vignette),
        Command::SetTrackEffect(SetTrackEffect {
            track: TrackId::new(VIDEO_TRACK),
            effect: EffectId::new("track"),
            preset: None,
            params: Default::default(),
            options: Default::default(),
            enabled: Some(false),
            seed: None,
        }),
    ]))
    .unwrap();
    assert!(layers(&e, s(1))[0].effects.is_empty());
}

#[test]
fn an_effect_layer_is_drawn_above_the_tracks_below_it_during_its_span_only() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        effect_layer("fx1", "fx", s(2), s(3)),
        clip_effect("fx1", "mono", EffectKind::Filter),
    ]))
    .unwrap();
    let during = layers(&e, s(3));
    let ids: Vec<&str> = during.iter().map(|l| l.clip.0.as_str()).collect();
    assert_eq!(ids, ["c1", "fx1"], "du dessous vers le dessus");
    assert!(during[1].is_adjustment());
    assert!(matches!(during[1].content, LayerContent::Adjustment));
    assert_eq!(kinds(&during[1]), ["color"]);
    assert_eq!(layers(&e, s(6)).len(), 1, "après sa fin, plus rien");
}

#[test]
fn effect_layers_are_applied_from_the_lowest_to_the_highest() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        add_track("top", 0),
        effect_layer("low", "fx", s(0), s(5)),
        effect_layer("high", "top", s(0), s(5)),
    ]))
    .unwrap();
    let ids: Vec<String> = layers(&e, s(1)).into_iter().map(|l| l.clip.0).collect();
    assert_eq!(ids, ["c1", "low", "high"]);
}

#[test]
fn the_effects_of_its_own_track_do_not_touch_an_effect_layer() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        effect_layer("fx1", "fx", s(0), s(5)),
        track_effect("fx", "track", EffectKind::Vignette),
    ]))
    .unwrap();
    let all = layers(&e, s(1));
    assert!(all[1].is_adjustment());
    assert!(all[1].effects.is_empty());
}

#[test]
fn a_shake_on_an_effect_layer_moves_it_and_a_fade_doses_it() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        effect_layer("fx1", "fx", s(0), s(5)),
        Command::AddEffect(AddEffect {
            clips: vec![ClipId::new("fx1")],
            effect: EffectId::new("shake"),
            kind: EffectKind::Shake,
            preset: Some("impact".into()),
            index: None,
        }),
        Command::SetClipProp(SetClipProp {
            clip: ClipId::new("fx1"),
            prop: PropPath::Opacity,
            value: PropValue::Number(0.5),
        }),
    ]))
    .unwrap();
    let moved = (0..30).any(|f| {
        let layer = &layers(&e, frames(f))[1];
        layer.position.x != 0.0 || layer.position.y != 0.0
    });
    assert!(moved, "le tremblement bouge le calque d'effets");
    assert_eq!(layers(&e, s(1))[1].opacity, 0.5);
}
