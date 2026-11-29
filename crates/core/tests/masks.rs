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
