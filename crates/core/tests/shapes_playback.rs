//! Lot 0.6-B : ce que le rendu reçoit d'une forme et des comportements (`video_layers_at`).
//! Le dessin lui-même est testé dans `editor-graphics` et l'image de référence
//! `13-shapes-and-behaviors` de `editor-app`.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::behaviors::BehaviorKind;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::playback::{LayerContent, video_layers_at};
use editor_core::shapes::{ShapeGeometry, ShapePaint, ShapeSource, TrimPath};
use editor_core::{Editor, Flicks};

fn scene() -> Editor {
    let mut e = editor();
    e.dispatch(&tx(vec![
        Command::AddTrack(AddTrack {
            id: TrackId::new("v2"),
            kind: TrackKind::Video,
            index: Some(0),
            name: None,
        }),
        Command::AddShape(AddShape {
            id: ClipId::new("disc"),
            track: TrackId::new("v2"),
            at: s(1),
            duration: Some(s(4)),
            shape: ShapeSource {
                geometry: ShapeGeometry::Ellipse {
                    size: Animatable::Static(Vec2 { x: 200.0, y: 100.0 }),
                },
                fill: Some(ShapePaint::Solid {
                    color: "#E5484D".into(),
                }),
                stroke: None,
                trim: TrimPath::default(),
            },
            position: Some(Vec2 { x: 50.0, y: 0.0 }),
            mode: None,
        }),
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("disc"),
            prop: PropPath::TrimEnd,
            time: s(0),
            value: PropValue::Number(0.0),
            easing: Some(Easing::Linear),
        }),
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("disc"),
            prop: PropPath::TrimEnd,
            time: s(2),
            value: PropValue::Number(1.0),
            easing: Some(Easing::Linear),
        }),
    ]))
    .unwrap();
    e
}

fn spin(clip: &str, id: &str, speed: f32) -> Command {
    Command::AddBehavior(AddBehavior {
        clips: vec![ClipId::new(clip)],
        behavior: BehaviorId::new(id),
        kind: BehaviorKind::Spin,
        params: [("speed".to_owned(), speed)].into_iter().collect(),
    })
}

#[test]
fn a_shape_clip_gives_a_layer_with_its_shape_evaluated_at_the_time_of_the_clip() {
    let e = scene();
    let seq = e.project().active().unwrap();
    let layers = video_layers_at(seq, s(2));
    let layer = layers.iter().find(|l| l.clip.0 == "disc").unwrap();
    let LayerContent::Shape(frame) = &layer.content else {
        panic!("not a shape layer: {:?}", layer.content);
    };
    // Une seconde dans le clip : la moitié du trim.
    assert!((frame.trim_end - 0.5).abs() < 1e-6, "{}", frame.trim_end);
    assert_eq!(frame.path.points.len(), 4);
    assert_eq!(layer.position, Vec2 { x: 50.0, y: 0.0 });
    assert!(video_layers_at(seq, Flicks::ZERO).is_empty(), "not started");
}

#[test]
fn behaviors_add_to_the_transform_of_the_layer_and_of_its_children() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        Command::AddTrack(AddTrack {
            id: TrackId::new("v3"),
            kind: TrackKind::Video,
            index: Some(0),
            name: None,
        }),
        Command::AddNull(AddNull {
            id: ClipId::new("pivot"),
            track: TrackId::new("v3"),
            at: s(0),
            duration: Some(s(10)),
        }),
        Command::SetParent(SetParent {
            clips: vec![ClipId::new("disc")],
            parent: ClipId::new("pivot"),
            at: None,
        }),
        spin("disc", "b1", 45.0),
        spin("pivot", "b2", 90.0),
    ]))
    .unwrap();
    let seq = e.project().active().unwrap();
    let layer = video_layers_at(seq, s(3))
        .into_iter()
        .find(|l| l.clip.0 == "disc")
        .unwrap();
    // Le disque tourne de 45 °/s depuis son début (2 s), le nul de 90 °/s depuis 0 (3 s).
    assert!((layer.rotation - 90.0).abs() < 1e-3, "{}", layer.rotation);
    assert!(
        (layer.parent.rotation - 270.0).abs() < 1e-3,
        "{}",
        layer.parent.rotation
    );
}

#[test]
fn a_disabled_behavior_leaves_the_layer_where_its_keyframes_put_it() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        spin("disc", "b1", 45.0),
        Command::SetBehavior(SetBehavior {
            clips: vec![ClipId::new("disc")],
            behavior: BehaviorId::new("b1"),
            params: Default::default(),
            enabled: Some(false),
            seed: None,
        }),
    ]))
    .unwrap();
    let seq = e.project().active().unwrap();
    let layer = video_layers_at(seq, s(3)).into_iter().next().unwrap();
    assert_eq!(layer.rotation, 0.0);
}
