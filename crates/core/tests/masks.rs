//! Masques (0.6) : commandes, invariants, keyframes et ce que la lecture donne au rendu.
//! L'image elle-même : `crates/graphics/src/masks.rs` (rastérisation) et la référence
//! `17-masks` de l'app (lecteur et export comparés).
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::masks::{MaskMode, MaskParam};
use editor_core::model::*;
use editor_core::path::{BezierPath, BezierPoint};
use editor_core::playback::video_layers_at;

fn square(side: f32) -> BezierPath {
    let h = side / 2.0;
    BezierPath {
        points: vec![
            BezierPoint::corner(-h, -h),
            BezierPoint::corner(h, -h),
            BezierPoint::corner(h, h),
            BezierPoint::corner(-h, h),
        ],
        closed: true,
    }
}

fn add_mask(clip: &str, mask: &str, path: BezierPath) -> Command {
    Command::AddMask(AddMask {
        clip: ClipId::new(clip),
        mask: MaskId::new(mask),
        path,
        mode: None,
    })
}

fn mask_prop(mask: &str, param: MaskParam) -> PropPath {
    PropPath::Mask {
        mask: MaskId::new(mask),
        param,
    }
}

fn set_path(clip: &str, mask: &str, path: BezierPath, time: Option<Flicks>) -> Command {
    Command::SetMaskPath(SetMaskPath {
        clip: ClipId::new(clip),
        mask: MaskId::new(mask),
        path,
        time,
        easing: Some(Easing::Linear),
    })
}

use editor_core::Flicks;

#[test]
fn a_mask_is_added_to_a_video_clip_and_undone_in_one_step() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add_mask("c1", "m1", square(200.0))]))
        .unwrap();
    assert_eq!(clip(&e, "c1").props.masks.len(), 1);
    e.undo().unwrap();
    assert!(clip(&e, "c1").props.masks.is_empty());
}

#[test]
fn a_mask_on_an_audio_clip_or_with_an_open_path_is_refused() {
    let mut e = editor_with_interview();
    assert!(
        e.dispatch(&tx(vec![add_mask("c1.a1", "m1", square(200.0))]))
            .is_err()
    );
    let open = BezierPath {
        closed: false,
        ..square(100.0)
    };
    assert!(e.dispatch(&tx(vec![add_mask("c1", "m1", open)])).is_err());
}

#[test]
fn the_layer_carries_its_masks_evaluated_at_the_frame() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add_mask("c1", "m1", square(100.0)),
        set_path("c1", "m1", square(100.0), Some(s(0))),
        set_path("c1", "m1", square(300.0), Some(s(2))),
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c1"),
            prop: mask_prop("m1", MaskParam::Feather),
            time: s(0),
            value: PropValue::Number(10.0),
            easing: Some(Easing::Linear),
        }),
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c1"),
            prop: mask_prop("m1", MaskParam::Feather),
            time: s(2),
            value: PropValue::Number(30.0),
            easing: None,
        }),
        Command::SetMask(SetMask {
            clip: ClipId::new("c1"),
            mask: MaskId::new("m1"),
            mode: Some(MaskMode::Subtract),
            inverted: Some(true),
            enabled: None,
            locked: None,
            index: None,
        }),
    ]))
    .unwrap();
    let layers = video_layers_at(e.project().active().unwrap(), s(1));
    let mask = &layers[0].masks[0];
    assert_eq!(mask.path, square(200.0));
    assert_eq!(mask.feather, 20.0);
    assert_eq!(mask.mode, MaskMode::Subtract);
    assert!(mask.inverted);
}

#[test]
fn a_mask_path_keyframe_with_another_point_count_is_refused_explicitly() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add_mask("c1", "m1", square(100.0)),
        set_path("c1", "m1", square(100.0), Some(s(0))),
    ]))
    .unwrap();
    let mut triangle = square(100.0);
    triangle.points.pop();
    let err = e
        .dispatch(&tx(vec![set_path("c1", "m1", triangle, Some(s(1)))]))
        .unwrap_err();
    assert!(err.to_string().contains("same number of points"), "{err}");
}

#[test]
fn a_mask_setting_out_of_its_bounds_is_refused() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add_mask("c1", "m1", square(100.0))]))
        .unwrap();
    let set = |param, value| {
        tx(vec![Command::SetClipProp(SetClipProp {
            clip: ClipId::new("c1"),
            prop: mask_prop("m1", param),
            value: PropValue::Number(value),
        })])
    };
    assert!(e.dispatch(&set(MaskParam::Opacity, 1.5)).is_err());
    assert!(e.dispatch(&set(MaskParam::Feather, -2.0)).is_err());
    assert!(e.dispatch(&set(MaskParam::Path, 1.0)).is_err());
    e.dispatch(&set(MaskParam::Expansion, -12.0)).unwrap();
    assert_eq!(
        clip(&e, "c1").props.masks[0].expansion,
        Animatable::Static(-12.0)
    );
}

#[test]
fn masks_move_in_the_list_and_are_removed() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add_mask("c1", "a", square(100.0)),
        add_mask("c1", "b", square(50.0)),
        Command::SetMask(SetMask {
            clip: ClipId::new("c1"),
            mask: MaskId::new("b"),
            mode: None,
            inverted: None,
            enabled: None,
            locked: None,
            index: Some(0),
        }),
    ]))
    .unwrap();
    let ids = |e: &editor_core::Editor| -> Vec<String> {
        clip(e, "c1")
            .props
            .masks
            .iter()
            .map(|m| m.id.0.clone())
            .collect()
    };
    assert_eq!(ids(&e), ["b", "a"]);
    e.dispatch(&tx(vec![Command::RemoveMask(RemoveMask {
        clip: ClipId::new("c1"),
        mask: MaskId::new("b"),
    })]))
    .unwrap();
    assert_eq!(ids(&e), ["a"]);
}

#[test]
fn cutting_a_clip_keeps_the_same_animated_mask_on_both_halves() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add_mask("c1", "m1", square(100.0)),
        set_path("c1", "m1", square(100.0), Some(s(0))),
        set_path("c1", "m1", square(300.0), Some(s(2))),
    ]))
    .unwrap();
    let before = video_layers_at(e.project().active().unwrap(), s(1))[0].masks[0].clone();
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("c1"),
        at: s(1),
        new_id: ClipId::new("c2"),
    })]))
    .unwrap();
    let after = video_layers_at(e.project().active().unwrap(), s(1))[0].masks[0].clone();
    assert_eq!(after.path, before.path);
    assert_eq!(clip(&e, "c2").props.masks.len(), 1);
}

#[test]
fn an_effect_layer_takes_masks() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        Command::AddTrack(AddTrack {
            id: TrackId::new("fx"),
            kind: TrackKind::Video,
            index: Some(0),
            name: None,
        }),
        Command::AddAdjustmentLayer(AddAdjustmentLayer {
            id: ClipId::new("adj"),
            track: TrackId::new("fx"),
            at: s(0),
            duration: Some(s(2)),
            mode: None,
        }),
        add_mask("adj", "m1", square(400.0)),
    ]))
    .unwrap();
    let layers = video_layers_at(e.project().active().unwrap(), s(1));
    let adj = layers.iter().find(|l| l.is_adjustment()).unwrap();
    assert_eq!(adj.masks.len(), 1);
}

// --- Masque qui suit un clip (2026-11-30, suivi d'une zone) ---------------------------------

fn command(json: serde_json::Value) -> Command {
    serde_json::from_value(json).unwrap()
}

/// `c1` agrandi deux fois, un masque carré de 100 px, et un nul de 4 s qui avance de 200 px
/// vers la droite (linéaire) sur une piste au-dessus.
fn editor_with_null() -> editor_core::editor::Editor {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        command(
            serde_json::json!({"type": "SetClipProp", "clip": "c1", "prop": "scale", "value": 2.0}),
        ),
        add_mask("c1", "m1", square(100.0)),
        command(serde_json::json!({"type": "AddTrack", "id": "top", "kind": "video", "index": 0})),
        command(
            serde_json::json!({"type": "AddNull", "id": "n1", "track": "top", "at": 0,
            "duration": s(4).0}),
        ),
        command(
            serde_json::json!({"type": "SetKeyframe", "clip": "n1", "prop": "position",
            "time": 0, "value": {"x": 0, "y": 0}, "easing": {"type": "linear"}}),
        ),
        command(
            serde_json::json!({"type": "SetKeyframe", "clip": "n1", "prop": "position",
            "time": s(4).0, "value": {"x": 200, "y": 0}, "easing": {"type": "linear"}}),
        ),
    ]))
    .unwrap();
    e
}

fn link(parent: Option<&str>, at: Flicks) -> Command {
    command(
        serde_json::json!({"type": "SetMaskParent", "clip": "c1", "mask": "m1",
        "parent": parent, "at": at.0}),
    )
}

/// Le tracé du masque tel que le rendu le dessine (repère du calque), à l'instant `t`.
fn drawn(e: &editor_core::editor::Editor, t: Flicks) -> BezierPath {
    let sequence = e.project().active().unwrap();
    let layer = video_layers_at(sequence, t)
        .into_iter()
        .find(|l| l.clip.0 == "c1")
        .unwrap();
    editor_core::masks::place_followed(&layer, 1.0, false)[0]
        .path
        .clone()
}

fn close(a: &BezierPath, b: &BezierPath) -> bool {
    a.points.iter().zip(&b.points).all(|(p, q)| {
        (p.position.x - q.position.x).abs() < 1e-2 && (p.position.y - q.position.y).abs() < 1e-2
    })
}

fn shifted(path: &BezierPath, dx: f32) -> BezierPath {
    let mut out = path.clone();
    for p in out.points.iter_mut() {
        p.position.x += dx;
    }
    out
}

#[test]
fn a_mask_linked_to_a_null_keeps_its_picture_then_moves_with_the_null() {
    let mut e = editor_with_null();
    let before = drawn(&e, s(1));
    e.dispatch(&tx(vec![link(Some("n1"), s(1))])).unwrap();
    // Rien ne bouge à l'instant du lien.
    assert!(close(&drawn(&e, s(1)), &before), "{:?}", drawn(&e, s(1)));
    // 2 s plus tard le nul a avancé de 100 px à l'écran : 50 px dans le repère du calque (×2).
    assert!(
        close(&drawn(&e, s(3)), &shifted(&before, 50.0)),
        "{:?}",
        drawn(&e, s(3))
    );
}

#[test]
fn unlinking_a_mask_keeps_its_picture_at_that_instant() {
    let mut e = editor_with_null();
    e.dispatch(&tx(vec![link(Some("n1"), s(1))])).unwrap();
    let at3 = drawn(&e, s(3));
    e.dispatch(&tx(vec![link(None, s(3))])).unwrap();
    assert!(clip(&e, "c1").props.masks[0].parent.is_none());
    assert!(close(&drawn(&e, s(3)), &at3));
    // Plus lié : il ne bouge plus.
    assert!(close(&drawn(&e, s(1)), &at3));
}

#[test]
fn deleting_the_followed_null_keeps_the_mask_where_it_was_at_every_frame() {
    let mut e = editor_with_null();
    e.dispatch(&tx(vec![link(Some("n1"), s(0))])).unwrap();
    let (at1, at3) = (drawn(&e, s(1)), drawn(&e, s(3)));
    e.dispatch(&tx(vec![command(
        serde_json::json!({"type": "DeleteClips", "clips": ["n1"], "ripple": false}),
    )]))
    .unwrap();
    let mask = &clip(&e, "c1").props.masks[0];
    assert!(mask.parent.is_none());
    assert!(matches!(mask.path, Animatable::Keyframed(_)));
    assert!(close(&drawn(&e, s(1)), &at1));
    assert!(close(&drawn(&e, s(3)), &at3));
}

#[test]
fn a_mask_cannot_follow_its_own_clip_a_camera_or_a_missing_clip() {
    let mut e = editor_with_null();
    assert!(e.dispatch(&tx(vec![link(Some("c1"), s(0))])).is_err());
    assert!(e.dispatch(&tx(vec![link(Some("nope"), s(0))])).is_err());
    e.dispatch(&tx(vec![command(
        serde_json::json!({"type": "AddCamera", "id": "cam", "track": "top", "at": s(5).0}),
    )]))
    .unwrap();
    assert!(e.dispatch(&tx(vec![link(Some("cam"), s(0))])).is_err());
}

#[test]
fn the_followed_frame_matches_the_viewer_reference_values() {
    // Même scène que `ui/src/project/maskFollow.test.ts` : un nul en (100, 50), échelle 2,
    // tourné de 90°, enfant d'un nul en (10, 0).
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        command(serde_json::json!({"type": "AddTrack", "id": "top", "kind": "video", "index": 0})),
        command(
            serde_json::json!({"type": "AddNull", "id": "p", "track": "top", "at": 0,
            "duration": s(10).0}),
        ),
        command(serde_json::json!({"type": "AddTrack", "id": "top2", "kind": "video", "index": 0})),
        command(
            serde_json::json!({"type": "AddNull", "id": "n", "track": "top2", "at": 0,
            "duration": s(10).0}),
        ),
        command(
            serde_json::json!({"type": "SetClipProp", "clip": "p", "prop": "position",
            "value": {"x": 10, "y": 0}}),
        ),
        command(serde_json::json!({"type": "SetParent", "clips": ["n"], "parent": "p", "at": 0})),
        command(
            serde_json::json!({"type": "SetClipProp", "clip": "n", "prop": "position",
            "value": {"x": 100, "y": 50}}),
        ),
        command(
            serde_json::json!({"type": "SetClipProp", "clip": "n", "prop": "scale", "value": 2}),
        ),
        command(
            serde_json::json!({"type": "SetClipProp", "clip": "n", "prop": "rotation",
            "value": 90}),
        ),
    ]))
    .unwrap();
    let sequence = e.project().active().unwrap();
    let frame =
        editor_core::masks::follow_frame(sequence, &ClipId::new("n"), Flicks::ZERO).unwrap();
    let p = frame.apply(Vec2 { x: 10.0, y: 0.0 });
    assert!(
        (p.x - 110.0).abs() < 1e-3 && (p.y - 70.0).abs() < 1e-3,
        "{p:?}"
    );
}
