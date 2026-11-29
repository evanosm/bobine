//! 0.5, lot E2 : la pile d'effets d'un clip. Les tests décrivent le comportement attendu.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::Flicks;
use editor_core::clip_effects::{EffectKind, ImageEffect, MAX_EFFECTS_PER_CLIP};
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::persist::{load_project, save_project};
use editor_core::playback::{VideoLayer, video_layers_at};
use std::collections::BTreeMap;

fn layer(e: &editor_core::Editor, time: Flicks) -> VideoLayer {
    video_layers_at(e.project().active().unwrap(), time)
        .into_iter()
        .find(|l| l.clip.0 == "c1")
        .unwrap()
}

fn add(effect: &str, kind: EffectKind, preset: Option<&str>) -> Command {
    Command::AddEffect(AddEffect {
        clips: vec![ClipId::new("c1")],
        effect: EffectId::new(effect),
        kind,
        preset: preset.map(str::to_owned),
        index: None,
    })
}

fn set(effect: &str, params: &[(&str, f32)], enabled: Option<bool>) -> Command {
    Command::SetEffect(SetEffect {
        clips: vec![ClipId::new("c1")],
        effect: EffectId::new(effect),
        params: params.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect(),
        options: BTreeMap::new(),
        enabled,
        seed: None,
    })
}

fn effect_prop(effect: &str, param: &str) -> PropPath {
    PropPath::Effect {
        effect: EffectId::new(effect),
        param: param.into(),
    }
}

fn kinds(e: &editor_core::Editor) -> Vec<String> {
    clip(e, "c1")
        .props
        .effects
        .iter()
        .map(|fx| fx.id.0.clone())
        .collect()
}

#[test]
fn a_dropped_effect_comes_with_its_tap_in_preset_and_is_drawn_in_stack_order() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("blur", EffectKind::GaussianBlur, None),
        add("vig", EffectKind::Vignette, None),
    ]))
    .unwrap();
    let drawn = layer(&e, s(1)).effects;
    assert_eq!(drawn.len(), 2);
    assert_eq!(drawn[0], ImageEffect::Blur { radius: 12.0 });
    assert!(matches!(drawn[1], ImageEffect::Vignette { amount, .. } if amount == 0.25));

    // Glisser la vignette en tête : elle est dessinée la première.
    e.dispatch(&tx(vec![Command::MoveEffect(MoveEffect {
        clip: ClipId::new("c1"),
        effect: EffectId::new("vig"),
        index: 0,
    })]))
    .unwrap();
    assert_eq!(kinds(&e), ["vig", "blur"]);
    assert!(matches!(
        layer(&e, s(1)).effects[0],
        ImageEffect::Vignette { .. }
    ));
}

#[test]
fn a_disabled_effect_stays_in_the_stack_but_costs_nothing_to_draw() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add(
        "blur",
        EffectKind::GaussianBlur,
        Some("strong"),
    )]))
    .unwrap();
    e.dispatch(&tx(vec![set("blur", &[], Some(false))]))
        .unwrap();
    assert_eq!(kinds(&e), ["blur"]);
    assert!(layer(&e, s(1)).effects.is_empty());
}

#[test]
fn an_effect_parameter_is_animated_with_the_usual_keyframes() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add("blur", EffectKind::GaussianBlur, None)]))
        .unwrap();
    let key = |time, value| {
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c1"),
            prop: effect_prop("blur", "radius"),
            time,
            value: PropValue::Number(value),
            easing: Some(Easing::Linear),
        })
    };
    e.dispatch(&tx(vec![key(s(0), 0.0), key(s(2), 40.0)]))
        .unwrap();
    assert_eq!(
        layer(&e, s(1)).effects,
        [ImageEffect::Blur { radius: 20.0 }]
    );
    // Rayon nul au début : rien à dessiner.
    assert!(layer(&e, s(0)).effects.is_empty());
}

#[test]
fn an_out_of_range_parameter_is_refused_by_every_command() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add("blur", EffectKind::GaussianBlur, None)]))
        .unwrap();
    assert!(
        e.dispatch(&tx(vec![set("blur", &[("radius", 5000.0)], None)]))
            .is_err()
    );
    assert!(
        e.dispatch(&tx(vec![Command::SetClipProp(SetClipProp {
            clip: ClipId::new("c1"),
            prop: effect_prop("blur", "radius"),
            value: PropValue::Number(-1.0),
        })]))
        .is_err()
    );
    assert!(
        e.dispatch(&tx(vec![Command::SetClipProp(SetClipProp {
            clip: ClipId::new("c1"),
            prop: effect_prop("blur", "nope"),
            value: PropValue::Number(1.0),
        })]))
        .is_err()
    );
}

#[test]
fn adding_an_effect_with_its_settings_is_undone_in_one_step() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("shake", EffectKind::Shake, Some("impact")),
        set("shake", &[("amplitude", 20.0)], None),
    ]))
    .unwrap();
    assert_eq!(kinds(&e), ["shake"]);
    e.undo().unwrap();
    assert!(clip(&e, "c1").props.effects.is_empty());
    e.redo().unwrap();
    assert_eq!(kinds(&e), ["shake"]);
}

#[test]
fn a_shake_moves_the_layer_the_same_way_every_time() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add("shake", EffectKind::Shake, Some("impact"))]))
        .unwrap();
    let at = frames(3);
    let a = layer(&e, at);
    assert_eq!(a, layer(&e, at));
    assert!(a.position.x != 0.0 || a.position.y != 0.0);
    assert!(a.scale > 1.0, "zoom de compensation");
    // L'impact a un flou de mouvement : un vecteur qui suit le déplacement.
    assert!(
        a.effects
            .iter()
            .any(|fx| matches!(fx, ImageEffect::MotionBlur { .. }))
    );
}

#[test]
fn duplicating_an_effect_copies_its_keyframes_right_after_it() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("a", EffectKind::Vignette, None),
        add("b", EffectKind::Color, None),
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c1"),
            prop: effect_prop("a", "amount"),
            time: s(1),
            value: PropValue::Number(0.8),
            easing: None,
        }),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![Command::DuplicateEffect(DuplicateEffect {
        clip: ClipId::new("c1"),
        effect: EffectId::new("a"),
        new_effect: EffectId::new("a2"),
    })]))
    .unwrap();
    assert_eq!(kinds(&e), ["a", "a2", "b"]);
    let fx = &clip(&e, "c1").props.effects;
    assert_eq!(fx[0].params, fx[1].params);
}

#[test]
fn a_split_clip_keeps_its_effects_on_both_halves_with_the_same_look() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("blur", EffectKind::GaussianBlur, None),
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c1"),
            prop: effect_prop("blur", "radius"),
            time: s(0),
            value: PropValue::Number(0.0),
            easing: Some(Easing::Linear),
        }),
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c1"),
            prop: effect_prop("blur", "radius"),
            time: s(4),
            value: PropValue::Number(40.0),
            easing: Some(Easing::Linear),
        }),
    ]))
    .unwrap();
    let before = layer(&e, s(3)).effects;
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("c1"),
        at: s(2),
        new_id: ClipId::new("c2"),
    })]))
    .unwrap();
    let after = video_layers_at(e.project().active().unwrap(), s(3))
        .into_iter()
        .find(|l| l.clip.0 == "c2")
        .unwrap()
        .effects;
    assert_eq!(before, after);
}

#[test]
fn effects_are_refused_on_an_audio_clip() {
    let mut e = editor_with_interview();
    let on_audio = Command::AddEffect(AddEffect {
        clips: vec![ClipId::new("c1.a1")],
        effect: EffectId::new("blur"),
        kind: EffectKind::GaussianBlur,
        preset: None,
        index: None,
    });
    assert!(e.dispatch(&tx(vec![on_audio])).is_err());
}

#[test]
fn a_clip_holds_a_limited_number_of_effects() {
    let mut e = editor_with_interview();
    let many: Vec<Command> = (0..MAX_EFFECTS_PER_CLIP)
        .map(|i| add(&format!("fx{i}"), EffectKind::Color, None))
        .collect();
    e.dispatch(&tx(many)).unwrap();
    assert!(
        e.dispatch(&tx(vec![add("one-more", EffectKind::Color, None)]))
            .is_err()
    );
}

#[test]
fn a_punch_in_writes_scale_keyframes_like_an_editor_would() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::PunchIn(PunchIn {
        clip: ClipId::new("c1"),
        at: s(1),
        amount: None,
        frames: None,
        release: None,
    })]))
    .unwrap();
    let Animatable::Keyframed(keys) = &clip(&e, "c1").props.transform.scale else {
        panic!("keyframes d'échelle attendus");
    };
    let times: Vec<Flicks> = keys.iter().map(|k| k.time).collect();
    assert_eq!(times, [s(1), s(1) + frames(6), s(1) + frames(18)]);
    assert_eq!(keys[1].value, 1.04);
    assert_eq!(keys[2].value, 1.0);
    // Une seule étape à annuler.
    e.undo().unwrap();
    assert_eq!(
        clip(&e, "c1").props.transform.scale,
        Animatable::Static(1.0)
    );
}

#[test]
fn a_punch_in_past_the_end_of_the_clip_is_refused() {
    let mut e = editor_with_interview();
    let late = Command::PunchIn(PunchIn {
        clip: ClipId::new("c1"),
        at: s(10) - frames(2),
        amount: None,
        frames: None,
        release: None,
    });
    assert!(e.dispatch(&tx(vec![late])).is_err());
}

fn temp_file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir()
        .join("editor-core-tests")
        .join("effects");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn a_project_with_effects_round_trips_and_one_without_writes_no_effects_field() {
    let mut e = editor_with_interview();
    let plain = temp_file("plain.json");
    save_project(&plain, e.project()).unwrap();
    assert!(
        !std::fs::read_to_string(&plain)
            .unwrap()
            .contains("\"effects\"")
    );
    e.dispatch(&tx(vec![
        add("shake", EffectKind::Shake, None),
        add("look", EffectKind::Filter, Some("vintage")),
    ]))
    .unwrap();
    let path = temp_file("with-effects.json");
    save_project(&path, e.project()).unwrap();
    assert_eq!(&load_project(&path).unwrap(), e.project());
}

#[test]
fn a_null_takes_no_image_effect_but_can_carry_a_punch_in() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::AddNull(AddNull {
        id: ClipId::new("n"),
        track: TrackId::new(VIDEO_TRACK),
        at: s(0),
        duration: None,
    })]))
    .unwrap();
    let blur = Command::AddEffect(AddEffect {
        clips: vec![ClipId::new("n")],
        effect: EffectId::new("blur"),
        kind: EffectKind::GaussianBlur,
        preset: None,
        index: None,
    });
    assert!(e.dispatch(&tx(vec![blur])).is_err());
    let punch = Command::PunchIn(PunchIn {
        clip: ClipId::new("n"),
        at: s(1),
        amount: None,
        frames: None,
        release: None,
    });
    assert!(e.dispatch(&tx(vec![punch])).is_ok());
}

#[test]
fn a_hostile_project_with_bad_effects_is_refused_at_opening() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add("blur", EffectKind::GaussianBlur, None)]))
        .unwrap();
    let path = temp_file("good.json");
    save_project(&path, e.project()).unwrap();
    let good = std::fs::read_to_string(&path).unwrap();
    assert!(good.contains("\"radius\""));

    let refused = |text: String, name: &str| {
        let bad = temp_file(name);
        std::fs::write(&bad, text).unwrap();
        assert!(load_project(&bad).is_err(), "{name} aurait dû être refusé");
    };
    // Rayon hors bornes.
    let mut json: serde_json::Value = serde_json::from_str(&good).unwrap();
    let blur = json
        .pointer_mut("/sequences/0/tracks/0/clips/0/props/effects/0")
        .unwrap()
        .clone();
    let mut huge = blur.clone();
    huge["params"]["radius"] = serde_json::json!({"type": "static", "value": 1.0e12});
    json["sequences"][0]["tracks"][0]["clips"][0]["props"]["effects"] = serde_json::json!([huge]);
    refused(json.to_string(), "huge-radius.json");
    // Trop d'effets.
    let many: Vec<serde_json::Value> = (0..=MAX_EFFECTS_PER_CLIP)
        .map(|i| {
            let mut fx = blur.clone();
            fx["id"] = serde_json::json!(format!("fx{i}"));
            fx
        })
        .collect();
    json["sequences"][0]["tracks"][0]["clips"][0]["props"]["effects"] = serde_json::json!(many);
    refused(json.to_string(), "too-many.json");
    // Effet sur une piste audio.
    let mut on_audio: serde_json::Value = serde_json::from_str(&good).unwrap();
    on_audio["sequences"][0]["tracks"][0]["clips"][0]["props"]["effects"] = serde_json::json!([]);
    on_audio["sequences"][0]["tracks"][1]["clips"][0]["props"]["effects"] =
        serde_json::json!([blur]);
    refused(on_audio.to_string(), "on-audio.json");
}

#[test]
fn a_corner_pin_with_every_corner_at_zero_draws_nothing() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add("pin", EffectKind::CornerPin, None)]))
        .unwrap();
    assert!(layer(&e, s(1)).effects.is_empty());
}

#[test]
fn a_corner_pin_gives_the_eight_offsets_in_corner_order() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("pin", EffectKind::CornerPin, Some("none")),
        set(
            "pin",
            &[("tl_x", 10.0), ("br_y", -20.0), ("bl_x", 5.0)],
            None,
        ),
    ]))
    .unwrap();
    assert_eq!(
        layer(&e, s(1)).effects,
        [ImageEffect::CornerPin {
            offsets: [10.0, 0.0, 0.0, 0.0, 0.0, -20.0, 5.0, 0.0]
        }]
    );
}

#[test]
fn a_corner_pin_keyframe_is_interpolated_between_its_values() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add("pin", EffectKind::CornerPin, None)]))
        .unwrap();
    let key = |time, value| {
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c1"),
            prop: effect_prop("pin", "tr_x"),
            time,
            value: PropValue::Number(value),
            easing: Some(Easing::Linear),
        })
    };
    e.dispatch(&tx(vec![key(s(0), 0.0), key(s(2), -400.0)]))
        .unwrap();
    assert_eq!(
        layer(&e, s(1)).effects,
        [ImageEffect::CornerPin {
            offsets: [0.0, 0.0, -200.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        }]
    );
}

#[test]
fn a_corner_pin_offset_out_of_bounds_is_refused() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add("pin", EffectKind::CornerPin, None)]))
        .unwrap();
    assert!(
        e.dispatch(&tx(vec![set("pin", &[("tl_x", 20000.0)], None)]))
            .is_err()
    );
    assert!(
        e.dispatch(&tx(vec![set("pin", &[("tl_x", -16384.0)], None)]))
            .is_ok()
    );
}
