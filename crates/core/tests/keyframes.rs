//! V5 : keyframes et easing. Les tests décrivent le comportement attendu.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::CommandError;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::persist::{load_project, save_project};
use editor_core::playback::video_layers_at;
use editor_core::{Editor, Flicks};

fn key(clip: &str, prop: PropPath, time: Flicks) -> KeyframeRef {
    KeyframeRef {
        clip: ClipId::new(clip),
        prop,
        time,
    }
}

fn set_key(
    clip: &str,
    prop: PropPath,
    time: Flicks,
    value: f32,
    easing: Option<Easing>,
) -> Command {
    Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new(clip),
        prop,
        time,
        value: PropValue::Number(value),
        easing,
    })
}

fn keys_of(e: &Editor, clip_id: &str) -> Vec<Keyframe<f32>> {
    match &clip(e, clip_id).props.transform.scale {
        Animatable::Keyframed(keys) => keys.clone(),
        Animatable::Static(_) => vec![],
    }
}

/// L'interview (10 s) avec un zoom de 1 à 2 entre 1 s et 3 s.
fn zoomed() -> Editor {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        set_key("c1", PropPath::Scale, s(1), 1.0, Some(Easing::EaseIn)),
        set_key("c1", PropPath::Scale, s(3), 2.0, Some(Easing::Linear)),
    ]))
    .unwrap();
    e
}

#[test]
fn a_new_visual_keyframe_is_eased_and_a_volume_keyframe_is_linear() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        set_key("c1", PropPath::Opacity, s(1), 0.5, None),
        set_key("c1.a1", PropPath::VolumeDb, s(1), -6.0, None),
    ]))
    .unwrap();
    let Animatable::Keyframed(opacity) = &clip(&e, "c1").props.opacity else {
        panic!()
    };
    assert_eq!(opacity[0].easing, Easing::EaseInOut);
    let Animatable::Keyframed(volume) = &clip(&e, "c1.a1").props.volume_db else {
        panic!()
    };
    assert_eq!(volume[0].easing, Easing::Linear);
}

#[test]
fn changing_a_keyframe_value_keeps_its_easing() {
    let mut e = zoomed();
    e.dispatch(&tx(vec![set_key("c1", PropPath::Scale, s(1), 1.5, None)]))
        .unwrap();
    assert_eq!(keys_of(&e, "c1")[0].easing, Easing::EaseIn);
    assert_eq!(keys_of(&e, "c1")[0].value, 1.5);
}

#[test]
fn the_easing_of_several_keyframes_changes_in_one_transaction() {
    let mut e = zoomed();
    let overshoot = Easing::Bezier {
        x1: 0.34,
        y1: 1.56,
        x2: 0.64,
        y2: 1.0,
    };
    e.dispatch(&tx(vec![Command::SetKeyframeEasing(SetKeyframeEasing {
        keys: vec![
            key("c1", PropPath::Scale, s(1)),
            key("c1", PropPath::Scale, s(3)),
        ],
        easing: overshoot,
    })]))
    .unwrap();
    assert!(keys_of(&e, "c1").iter().all(|k| k.easing == overshoot));
    // Dépassement : au milieu du segment, la valeur passe au-delà de la droite linéaire.
    let mid = clip(&e, "c1").props.transform.scale.value_at(s(2));
    assert!(mid > 1.5, "{mid}");
}

#[test]
fn an_easing_on_a_missing_keyframe_is_refused_and_nothing_changes() {
    let mut e = zoomed();
    let before = e.project().clone();
    let err = e
        .dispatch(&tx(vec![Command::SetKeyframeEasing(SetKeyframeEasing {
            keys: vec![
                key("c1", PropPath::Scale, s(1)),
                key("c1", PropPath::Scale, s(2)),
            ],
            easing: Easing::Hold,
        })]))
        .unwrap_err();
    assert!(matches!(err, CommandError::KeyframeNotFound { .. }));
    assert_eq!(e.project(), &before);
}

#[test]
fn an_invalid_spring_or_bezier_is_refused() {
    let mut e = zoomed();
    for easing in [
        Easing::Spring { bounce: 2.0 },
        Easing::Bezier {
            x1: -0.5,
            y1: 0.0,
            x2: 1.0,
            y2: 1.0,
        },
    ] {
        let result = e.dispatch(&tx(vec![set_key(
            "c1",
            PropPath::Scale,
            s(1),
            1.0,
            Some(easing),
        )]));
        assert!(
            matches!(result, Err(CommandError::OutOfRange { .. })),
            "{easing:?}"
        );
    }
}

#[test]
fn moving_keyframes_shifts_them_and_keeps_them_in_the_clip() {
    let mut e = zoomed();
    e.dispatch(&tx(vec![Command::MoveKeyframes(MoveKeyframes {
        keys: vec![
            key("c1", PropPath::Scale, s(1)),
            key("c1", PropPath::Scale, s(3)),
        ],
        delta: frames(1),
    })]))
    .unwrap();
    let times: Vec<Flicks> = keys_of(&e, "c1").iter().map(|k| k.time).collect();
    assert_eq!(times, vec![s(1) + frames(1), s(3) + frames(1)]);

    let past_end = e.dispatch(&tx(vec![Command::MoveKeyframes(MoveKeyframes {
        keys: vec![key("c1", PropPath::Scale, s(3) + frames(1))],
        delta: s(20),
    })]));
    assert!(matches!(past_end, Err(CommandError::OutOfRange { .. })));
}

#[test]
fn a_moved_keyframe_replaces_the_one_it_lands_on() {
    let mut e = zoomed();
    e.dispatch(&tx(vec![Command::MoveKeyframes(MoveKeyframes {
        keys: vec![key("c1", PropPath::Scale, s(1))],
        delta: s(2),
    })]))
    .unwrap();
    let keys = keys_of(&e, "c1");
    assert_eq!(keys.len(), 1);
    assert_eq!((keys[0].time, keys[0].value), (s(3), 1.0));
}

#[test]
fn twenty_keyframes_stretched_to_200_percent_then_undone_are_exact() {
    let mut e = editor_with_interview();
    let commands = (0..20)
        .map(|i| {
            set_key(
                "c1",
                PropPath::Rotation,
                frames(i * 7),
                i as f32,
                Some(Easing::EaseOut),
            )
        })
        .collect();
    e.dispatch(&tx(commands)).unwrap();
    let before = e.project().clone();
    let refs: Vec<KeyframeRef> = (0..20)
        .map(|i| key("c1", PropPath::Rotation, frames(i * 7)))
        .collect();
    e.dispatch(&tx(vec![Command::ScaleKeyframes(ScaleKeyframes {
        keys: refs,
        pivot: Flicks::ZERO,
        num: 2,
        den: 1,
    })]))
    .unwrap();
    let Animatable::Keyframed(keys) = &clip(&e, "c1").props.transform.rotation else {
        panic!()
    };
    assert_eq!(keys.len(), 20);
    assert_eq!(keys[19].time, frames(19 * 14));
    e.undo().unwrap();
    assert_eq!(e.project(), &before);
}

#[test]
fn scaling_keyframes_of_two_clips_uses_one_pivot_in_sequence_time() {
    let mut e = editor();
    e.dispatch(&tx(vec![
        add_clip("a", LOGO, VIDEO_TRACK, s(0)),
        add_clip("b", LOGO, VIDEO_TRACK, s(5)),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![
        set_key("a", PropPath::Scale, s(4), 1.0, None),
        set_key("b", PropPath::Scale, s(1), 1.0, None),
    ]))
    .unwrap();
    // Pivot à 4 s : la keyframe de `a` ne bouge pas, celle de `b` (6 s) passe à 5 s.
    e.dispatch(&tx(vec![Command::ScaleKeyframes(ScaleKeyframes {
        keys: vec![
            key("a", PropPath::Scale, s(4)),
            key("b", PropPath::Scale, s(1)),
        ],
        pivot: s(4),
        num: 1,
        den: 2,
    })]))
    .unwrap();
    assert_eq!(keys_of(&e, "a")[0].time, s(4));
    assert_eq!(keys_of(&e, "b")[0].time, Flicks::ZERO);
}

#[test]
fn pasted_keyframes_keep_their_relative_times_on_another_clip() {
    let mut e = editor();
    e.dispatch(&tx(vec![
        add_clip("a", LOGO, VIDEO_TRACK, s(0)),
        add_clip("b", LOGO, VIDEO_TRACK, s(5)),
    ]))
    .unwrap();
    let copied = vec![
        CopiedKeyframe {
            prop: PropPath::Scale,
            offset: Flicks::ZERO,
            value: PropValue::Number(0.5),
            easing: Easing::Spring { bounce: 0.4 },
        },
        CopiedKeyframe {
            prop: PropPath::Scale,
            offset: frames(15),
            value: PropValue::Number(1.0),
            easing: Easing::Linear,
        },
    ];
    e.dispatch(&tx(vec![Command::PasteKeyframes(PasteKeyframes {
        clip: ClipId::new("b"),
        at: s(1),
        keys: copied.clone(),
    })]))
    .unwrap();
    let keys = keys_of(&e, "b");
    assert_eq!(keys[0].time, s(1));
    assert_eq!(keys[1].time, s(1) + frames(15));
    assert_eq!(keys[0].easing, Easing::Spring { bounce: 0.4 });

    let too_late = e.dispatch(&tx(vec![Command::PasteKeyframes(PasteKeyframes {
        clip: ClipId::new("b"),
        at: s(4) + frames(29),
        keys: copied,
    })]));
    assert!(matches!(too_late, Err(CommandError::OutOfRange { .. })));
}

#[test]
fn reversing_keyframes_plays_the_animation_backwards() {
    let mut e = zoomed();
    let before = clip(&e, "c1").props.transform.scale.clone();
    e.dispatch(&tx(vec![Command::ReverseKeyframes(ReverseKeyframes {
        keys: vec![
            key("c1", PropPath::Scale, s(1)),
            key("c1", PropPath::Scale, s(3)),
        ],
    })]))
    .unwrap();
    let keys = keys_of(&e, "c1");
    assert_eq!((keys[0].value, keys[1].value), (2.0, 1.0));
    // « Démarre lentement » joué à l'envers : « freine ».
    assert_eq!(keys[0].easing, Easing::EaseOut);
    let after = &clip(&e, "c1").props.transform.scale;
    for i in 0..=8 {
        let t = s(1) + Flicks(s(2).0 * i / 8);
        let mirrored = s(4) - t;
        assert!((after.value_at(t) - before.value_at(mirrored)).abs() < 1e-3);
    }
}

#[test]
fn clearing_an_animation_keeps_the_value_at_the_given_time() {
    let mut e = zoomed();
    e.dispatch(&tx(vec![Command::ClearAnimation(ClearAnimation {
        clip: ClipId::new("c1"),
        prop: Some(PropPath::Scale),
        at: Some(s(3)),
    })]))
    .unwrap();
    assert_eq!(
        clip(&e, "c1").props.transform.scale,
        Animatable::Static(2.0)
    );
}

#[test]
fn clearing_every_animation_of_a_clip_leaves_no_keyframe() {
    let mut e = zoomed();
    e.dispatch(&tx(vec![set_key("c1", PropPath::Opacity, s(2), 0.5, None)]))
        .unwrap();
    e.dispatch(&tx(vec![Command::ClearAnimation(ClearAnimation {
        clip: ClipId::new("c1"),
        prop: None,
        at: None,
    })]))
    .unwrap();
    let p = &clip(&e, "c1").props;
    assert_eq!(p.transform.scale, Animatable::Static(1.0));
    assert_eq!(p.opacity, Animatable::Static(0.5));
}

#[test]
fn a_spring_is_rendered_the_same_by_the_preview_and_the_export() {
    // Lecteur et export lisent tous deux `video_layers_at` : la valeur rendue est celle du
    // modèle, ressort compris.
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        set_key(
            "c1",
            PropPath::Scale,
            s(0),
            0.0,
            Some(Easing::Spring { bounce: 0.5 }),
        ),
        set_key("c1", PropPath::Scale, s(1), 1.0, None),
    ]))
    .unwrap();
    let seq = e.project().active().unwrap();
    let at = Flicks(s(1).0 / 4);
    let layer = video_layers_at(seq, at)
        .into_iter()
        .find(|l| l.clip.0 == "c1")
        .unwrap();
    let expected = editor_core::animation::spring(0.5, 0.25);
    assert!((layer.scale - expected).abs() < 1e-4);
    assert!(layer.scale > 1.0, "le ressort dépasse : {}", layer.scale);
}

#[test]
fn an_old_project_without_spring_reopens_unchanged() {
    let e = zoomed();
    let dir = std::env::temp_dir()
        .join("editor-core-tests")
        .join("v5-migration");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("project.json");
    let mut json = serde_json::to_value(e.project()).unwrap();
    json["format_version"] = 1.into();
    std::fs::write(&path, serde_json::to_string(&json).unwrap()).unwrap();

    let loaded = load_project(&path).unwrap();
    assert_eq!(&loaded, e.project());
    assert_eq!(loaded.format_version, FORMAT_VERSION);
}

#[test]
fn a_project_with_a_spring_saves_and_reloads() {
    let mut e = zoomed();
    e.dispatch(&tx(vec![set_key(
        "c1",
        PropPath::Scale,
        s(1),
        1.0,
        Some(Easing::Spring { bounce: 0.8 }),
    )]))
    .unwrap();
    let dir = std::env::temp_dir()
        .join("editor-core-tests")
        .join("v5-spring");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("project.json");
    save_project(&path, e.project()).unwrap();
    assert_eq!(&load_project(&path).unwrap(), e.project());
}

/// Trois logos de 5 s côte à côte, chacun avec un zoom à 0 s et 1 s.
fn three_zooms() -> Editor {
    let mut e = editor();
    e.dispatch(&tx(vec![
        add_clip("a", LOGO, VIDEO_TRACK, s(0)),
        add_clip("b", LOGO, VIDEO_TRACK, s(5)),
        add_clip("c", LOGO, VIDEO_TRACK, s(10)),
    ]))
    .unwrap();
    let mut keys = Vec::new();
    for id in ["a", "b", "c"] {
        keys.push(set_key(id, PropPath::Scale, s(0), 0.0, None));
        keys.push(set_key(id, PropPath::Scale, s(1), 1.0, None));
    }
    e.dispatch(&tx(keys)).unwrap();
    e
}

#[test]
fn a_stagger_delays_each_clip_one_more_step_and_undoes_in_one_step() {
    let mut e = three_zooms();
    let before = e.project().clone();
    e.dispatch(&tx(vec![Command::StaggerKeyframes(StaggerKeyframes {
        clips: vec![ClipId::new("a"), ClipId::new("b"), ClipId::new("c")],
        step: frames(6),
    })]))
    .unwrap();
    assert_eq!(keys_of(&e, "a")[0].time, Flicks::ZERO);
    assert_eq!(keys_of(&e, "b")[0].time, frames(6));
    assert_eq!(keys_of(&e, "c")[0].time, frames(12));
    assert_eq!(keys_of(&e, "c")[1].time, s(1) + frames(12));
    e.undo().unwrap();
    assert_eq!(e.project(), &before);
}

#[test]
fn a_stagger_that_would_push_keyframes_out_of_a_clip_is_refused() {
    let mut e = three_zooms();
    let before = e.project().clone();
    let result = e.dispatch(&tx(vec![Command::StaggerKeyframes(StaggerKeyframes {
        clips: vec![ClipId::new("a"), ClipId::new("b"), ClipId::new("c")],
        step: s(3),
    })]));
    assert!(matches!(result, Err(CommandError::OutOfRange { .. })));
    assert_eq!(e.project(), &before);
}

#[test]
fn a_stagger_lists_each_clip_once() {
    let mut e = three_zooms();
    let result = e.dispatch(&tx(vec![Command::StaggerKeyframes(StaggerKeyframes {
        clips: vec![ClipId::new("a"), ClipId::new("b"), ClipId::new("a")],
        step: frames(2),
    })]));
    assert!(result.is_err());
}

// --- Tangentes spatiales de la position (0.6) ---------------------------------------------

fn set_pos(time: Flicks, x: f32, y: f32) -> Command {
    Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new("c1"),
        prop: PropPath::Position,
        time,
        value: PropValue::Vec2(Vec2 { x, y }),
        easing: Some(Easing::Linear),
    })
}

fn set_tangents(time: Flicks, tangents: Option<Tangents>) -> Command {
    Command::SetKeyframeTangents(SetKeyframeTangents {
        clip: ClipId::new("c1"),
        time,
        tangents,
    })
}

fn out_right() -> Tangents {
    Tangents {
        in_handle: Vec2 { x: -60.0, y: 0.0 },
        out_handle: Vec2 { x: 60.0, y: 0.0 },
    }
}

fn in_from_top() -> Tangents {
    Tangents {
        in_handle: Vec2 { x: 0.0, y: -60.0 },
        out_handle: Vec2 { x: 0.0, y: 60.0 },
    }
}

/// La position va de (0, 0) à 1 s vers (100, 100) à 3 s, en courbe (segment de référence de
/// `spatial.rs` et `spatial.test.ts`), easing linéaire.
fn curved_move() -> Editor {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        set_pos(s(1), 0.0, 0.0),
        set_pos(s(3), 100.0, 100.0),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![
        set_tangents(s(1), Some(out_right())),
        set_tangents(s(3), Some(in_from_top())),
    ]))
    .unwrap();
    e
}

fn position_keys(e: &Editor, id: &str) -> Vec<Keyframe<Vec2>> {
    match &clip(e, id).props.transform.position {
        Animatable::Keyframed(keys) => keys.clone(),
        Animatable::Static(_) => vec![],
    }
}

fn rendered_position(e: &Editor, at: Flicks) -> Vec2 {
    let seq = e.project().active().unwrap();
    video_layers_at(seq, at)
        .into_iter()
        .find(|l| l.clip.0 == "c1")
        .unwrap()
        .position
}

#[test]
fn position_tangents_curve_the_rendered_path_and_undo_in_one_step() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        set_pos(s(1), 0.0, 0.0),
        set_pos(s(3), 100.0, 100.0),
    ]))
    .unwrap();
    let straight = rendered_position(&e, s(2));
    assert!((straight.x - 50.0).abs() < 0.01 && (straight.y - 50.0).abs() < 0.01);
    e.dispatch(&tx(vec![
        set_tangents(s(1), Some(out_right())),
        set_tangents(s(3), Some(in_from_top())),
    ]))
    .unwrap();
    // À mi-temps, linéaire : mi-chemin le long de la COURBE (point de référence 72,5 ; 27,5).
    let curved = rendered_position(&e, s(2));
    assert!((curved.x - 72.5).abs() < 0.01 && (curved.y - 27.5).abs() < 0.01);
    e.undo().unwrap();
    assert_eq!(rendered_position(&e, s(2)), straight);
}

#[test]
fn moving_a_keyframe_point_keeps_its_tangents() {
    let mut e = curved_move();
    e.dispatch(&tx(vec![Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new("c1"),
        prop: PropPath::Position,
        time: s(3),
        value: PropValue::Vec2(Vec2 { x: 120.0, y: 90.0 }),
        easing: None,
    })]))
    .unwrap();
    assert_eq!(position_keys(&e, "c1")[1].tangents, Some(in_from_top()));
}

#[test]
fn zero_tangents_go_back_to_a_straight_line_and_store_nothing() {
    let mut e = curved_move();
    e.dispatch(&tx(vec![
        set_tangents(s(1), Some(Tangents::default())),
        set_tangents(s(3), None),
    ]))
    .unwrap();
    assert!(position_keys(&e, "c1").iter().all(|k| k.tangents.is_none()));
}

#[test]
fn tangents_on_a_missing_keyframe_or_out_of_bounds_are_refused() {
    let mut e = curved_move();
    let before = e.project().clone();
    let missing = e.dispatch(&tx(vec![set_tangents(s(2), Some(out_right()))]));
    assert!(matches!(
        missing,
        Err(CommandError::KeyframeNotFound { .. })
    ));
    let huge = Tangents {
        in_handle: Vec2::ZERO,
        out_handle: Vec2 { x: 1e9, y: 0.0 },
    };
    assert!(
        e.dispatch(&tx(vec![set_tangents(s(1), Some(huge))]))
            .is_err()
    );
    assert_eq!(e.project(), &before);
}

#[test]
fn cutting_a_curved_move_keeps_the_same_path_on_both_halves() {
    let mut e = curved_move();
    let before: Vec<Vec2> = [1500, 2000, 2500]
        .iter()
        .map(|ms| rendered_position(&e, Flicks(s(1).0 * ms / 1000)))
        .collect();
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("c1"),
        at: s(2),
        new_id: ClipId::new("r"),
    })]))
    .unwrap();
    let seq = e.project().active().unwrap();
    for (ms, expected) in [1500, 2000, 2500].iter().zip(before) {
        let at = Flicks(s(1).0 * ms / 1000);
        let layer = video_layers_at(seq, at).into_iter().next().unwrap();
        assert!(
            (layer.position.x - expected.x).abs() < 0.3
                && (layer.position.y - expected.y).abs() < 0.3,
            "{ms} ms : {:?} au lieu de {expected:?}",
            layer.position
        );
    }
}

#[test]
fn reversing_a_curved_move_runs_the_same_path_backwards() {
    let mut e = curved_move();
    let at_quarter = rendered_position(&e, Flicks(s(1).0 * 3 / 2));
    e.dispatch(&tx(vec![Command::ReverseKeyframes(ReverseKeyframes {
        keys: vec![
            key("c1", PropPath::Position, s(1)),
            key("c1", PropPath::Position, s(3)),
        ],
    })]))
    .unwrap();
    // Au trois quarts du chemin inversé : le point du premier quart d'avant.
    let mirrored = rendered_position(&e, Flicks(s(1).0 * 5 / 2));
    assert!((mirrored.x - at_quarter.x).abs() < 0.3 && (mirrored.y - at_quarter.y).abs() < 0.3);
}

#[test]
fn a_project_without_tangents_saves_without_the_field_and_one_with_them_reloads() {
    let plain = zoomed();
    let json = serde_json::to_string(plain.project()).unwrap();
    assert!(!json.contains("tangents"));
    let e = curved_move();
    let dir = std::env::temp_dir()
        .join("editor-core-tests")
        .join("0.6-tangents");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("project.json");
    save_project(&path, e.project()).unwrap();
    assert_eq!(&load_project(&path).unwrap(), e.project());
}
