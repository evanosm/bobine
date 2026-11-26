//! V7 : mouvement 2D (échelle X/Y). Les tests décrivent le comportement attendu.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::Flicks;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::playback::{VideoLayer, video_layers_at};

fn layer(e: &editor_core::Editor, clip: &str, time: Flicks) -> VideoLayer {
    video_layers_at(e.project().active().unwrap(), time)
        .into_iter()
        .find(|l| l.clip.0 == clip)
        .unwrap_or_else(|| panic!("pas de calque {clip}"))
}

fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

fn set(clip: &str, prop: PropPath, value: PropValue) -> Command {
    Command::SetClipProp(SetClipProp {
        clip: ClipId::new(clip),
        prop,
        value,
    })
}

#[test]
fn width_and_height_can_be_scaled_separately_and_animated() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new("c1"),
        prop: PropPath::ScaleXy,
        time: s(2),
        value: PropValue::Vec2(vec2(2.0, 0.5)),
        easing: None,
    })]))
    .unwrap();
    let l = layer(&e, "c1", s(2));
    assert_eq!(l.scale_xy, vec2(2.0, 0.5));
    // Une valeur négative est refusée.
    let refused = e.dispatch(&tx(vec![set(
        "c1",
        PropPath::ScaleXy,
        PropValue::Vec2(vec2(-1.0, 1.0)),
    )]));
    assert!(refused.is_err());
}

#[test]
fn a_project_saved_before_v7_opens_with_an_unstretched_scale() {
    let e = editor_with_interview();
    let json = serde_json::to_string(e.project()).unwrap();
    // Un ancien fichier n'a pas `scale_xy`.
    let old = json.replace(
        "\"scale_xy\":{\"type\":\"static\",\"value\":{\"x\":1.0,\"y\":1.0}},",
        "",
    );
    assert!(!old.contains("scale_xy"));
    let loaded: Project = serde_json::from_str(&old).unwrap();
    assert_eq!(&loaded, e.project());
}

#[test]
fn the_anchor_is_set_by_a_command_reaches_the_layer_and_can_be_undone() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![set(
        "c1",
        PropPath::Anchor,
        PropValue::Vec2(vec2(40.0, -20.0)),
    )]))
    .unwrap();
    assert_eq!(layer(&e, "c1", s(1)).anchor, vec2(40.0, -20.0));
    e.undo().unwrap();
    assert_eq!(layer(&e, "c1", s(1)).anchor, vec2(0.0, 0.0));
}

#[test]
fn the_anchor_cannot_be_animated() {
    let mut e = editor_with_interview();
    let refused = e.dispatch(&tx(vec![Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new("c1"),
        prop: PropPath::Anchor,
        time: s(1),
        value: PropValue::Vec2(vec2(1.0, 1.0)),
        easing: None,
    })]));
    assert!(refused.is_err());
}
