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
    assert_eq!(
        drawn[0],
        ImageEffect::Blur {
            radius: 12.0,
            transparent: false
        }
    );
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
        [ImageEffect::Blur {
            radius: 20.0,
            transparent: false
        }]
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

fn punch(at: Flicks) -> Command {
    Command::PunchIn(PunchIn {
        clip: ClipId::new("c1"),
        at,
        amount: None,
        frames: None,
        release: None,
        effect: None,
    })
}

#[test]
fn a_punch_in_is_an_effect_that_zooms_on_top_of_the_clip_frame() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![punch(s(1))])).unwrap();
    // Le cadre du clip ne bouge pas : aucune keyframe d'échelle.
    assert_eq!(
        clip(&e, "c1").props.transform.scale,
        Animatable::Static(1.0)
    );
    assert_eq!(kinds(&e), ["punch"]);
    // Avant le zoom, au plus fort (6 images), revenu (6 + 12 images).
    assert_eq!(layer(&e, s(1) - frames(1)).scale, 1.0);
    assert!((layer(&e, s(1) + frames(6)).scale - 1.04).abs() < 1e-5);
    assert_eq!(layer(&e, s(1) + frames(18)).scale, 1.0);
    // Une seule étape à annuler.
    e.undo().unwrap();
    assert!(clip(&e, "c1").props.effects.is_empty());
}

#[test]
fn a_second_punch_in_on_the_same_clip_gets_its_own_effect() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![punch(s(1)), punch(s(3))])).unwrap();
    assert_eq!(kinds(&e), ["punch", "punch2"]);
}

#[test]
fn a_punch_in_past_the_end_of_the_clip_is_refused() {
    let mut e = editor_with_interview();
    assert!(e.dispatch(&tx(vec![punch(s(10) - frames(2))])).is_err());
}

#[test]
fn a_beat_punch_in_comes_back_every_repeat_frames() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add("beat", EffectKind::PunchIn, Some("beat"))]))
        .unwrap();
    let peak = layer(&e, frames(1)).scale;
    assert!(peak > 1.05);
    assert_eq!(layer(&e, frames(13)).scale, peak);
    assert_eq!(layer(&e, frames(10)).scale, 1.0);
}

#[test]
fn a_transform_effect_moves_and_fades_the_picture_without_touching_the_clip() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("tr", EffectKind::Transform, None),
        set(
            "tr",
            &[
                ("position_x", 100.0),
                ("scale", 50.0),
                ("rotation", 90.0),
                ("opacity", 0.5),
            ],
            None,
        ),
    ]))
    .unwrap();
    let drawn = layer(&e, s(1));
    assert_eq!((drawn.position.x, drawn.position.y), (100.0, 0.0));
    assert_eq!(drawn.scale, 0.5);
    assert_eq!(drawn.rotation, 90.0);
    assert_eq!(drawn.opacity, 0.5);
    let props = &clip(&e, "c1").props;
    assert_eq!(props.transform.scale, Animatable::Static(1.0));
    assert_eq!(props.opacity, Animatable::Static(1.0));
}

#[test]
fn a_transform_scale_around_an_anchor_keeps_that_point_in_place() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("tr", EffectKind::Transform, None),
        set("tr", &[("scale", 200.0), ("anchor_x", 100.0)], None),
    ]))
    .unwrap();
    // Le point à 100 px du centre reste à 100 px : le calque recule de 100 px.
    let drawn = layer(&e, s(1));
    assert_eq!((drawn.position.x, drawn.scale), (-100.0, 2.0));
}

/// Règle de FX-0 : un effet ne touche JAMAIS au cadre du clip. Pour chaque type d'effet et
/// chacun de ses préréglages, le transform, l'opacité, le recadrage et toutes leurs keyframes
/// restent identiques ; retirer l'effet ou le couper rend l'image d'avant.
#[test]
fn no_effect_nor_preset_ever_touches_the_clip_frame_or_its_keyframes() {
    let mut e = editor_with_interview();
    let key = |prop: PropPath, time, value| {
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("c1"),
            prop,
            time,
            value,
            easing: None,
        })
    };
    e.dispatch(&tx(vec![
        key(PropPath::Scale, s(0), PropValue::Number(1.2)),
        key(PropPath::Scale, s(4), PropValue::Number(0.8)),
        key(
            PropPath::Position,
            s(2),
            PropValue::Vec2(Vec2 { x: 40.0, y: -20.0 }),
        ),
        key(PropPath::Rotation, s(1), PropValue::Number(5.0)),
        key(PropPath::Opacity, s(3), PropValue::Number(0.7)),
        Command::SetCrop(SetCrop {
            clips: vec![ClipId::new("c1")],
            crop: editor_core::crop::CropPatch {
                left: Some(0.1),
                top: None,
                right: None,
                bottom: None,
                radius: Some(0.2),
            },
        }),
    ]))
    .unwrap();
    let frame_of = |e: &editor_core::Editor| {
        let props = &clip(e, "c1").props;
        (props.transform.clone(), props.opacity.clone(), props.crop)
    };
    let before = frame_of(&e);
    let times = [s(0), frames(3), s(1), s(2) + frames(7), s(4)];
    let pictures = |e: &editor_core::Editor| times.map(|t| layer(e, t));
    let shown = pictures(&e);
    let mut checked = 0;
    for info in editor_core::clip_effects::catalog() {
        for preset in &info.presets {
            e.dispatch(&tx(vec![add("fx", info.kind, Some(&preset.id))]))
                .unwrap();
            assert_eq!(frame_of(&e), before, "{:?} {}", info.kind, preset.id);
            e.dispatch(&tx(vec![set("fx", &[], Some(false))])).unwrap();
            assert_eq!(pictures(&e), shown, "{:?} {} coupé", info.kind, preset.id);
            e.dispatch(&tx(vec![Command::RemoveEffect(RemoveEffect {
                clips: vec![ClipId::new("c1")],
                effect: EffectId::new("fx"),
            })]))
            .unwrap();
            assert_eq!(pictures(&e), shown, "{:?} {} retiré", info.kind, preset.id);
            checked += 1;
        }
    }
    assert!(checked >= 20);
    // Le zoom d'impact de Bob et de la vignette passe par la même règle.
    e.dispatch(&tx(vec![punch(s(1))])).unwrap();
    assert_eq!(frame_of(&e), before);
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
        effect: None,
    });
    assert!(e.dispatch(&tx(vec![punch])).is_ok());
    // Un nul n'a pas de calque : son zoom reste des keyframes d'échelle (ses enfants suivent).
    assert!(matches!(
        clip(&e, "n").props.transform.scale,
        Animatable::Keyframed(_)
    ));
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

#[test]
fn a_vertical_directional_blur_draws_a_vertical_smear_of_its_length() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add(
        "dir",
        EffectKind::DirectionalBlur,
        Some("vertical"),
    )]))
    .unwrap();
    let [ImageEffect::DirectionalBlur { dx, dy }] = layer(&e, s(1)).effects[..] else {
        panic!("un flou directionnel attendu");
    };
    assert!(dx.abs() < 1e-3 && (dy - 40.0).abs() < 1e-3);
}

#[test]
fn a_swirl_is_a_radial_blur_that_turns_and_a_zoom_one_that_does_not() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("swirl", EffectKind::RadialBlur, Some("swirl")),
        add("zoom", EffectKind::RadialBlur, Some("zoom")),
    ]))
    .unwrap();
    assert_eq!(
        layer(&e, s(1)).effects,
        [
            ImageEffect::RadialBlur {
                spin: true,
                center: [0.0, 0.0],
                amount: 13.5,
            },
            ImageEffect::RadialBlur {
                spin: false,
                center: [0.0, 0.0],
                amount: 0.2,
            },
        ]
    );
}

#[test]
fn a_blur_edge_is_a_choice_and_anything_else_is_refused() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add("blur", EffectKind::GaussianBlur, None)]))
        .unwrap();
    let edge = |value: &str| {
        Command::SetEffect(SetEffect {
            clips: vec![ClipId::new("c1")],
            effect: EffectId::new("blur"),
            params: BTreeMap::new(),
            options: [("edge".to_owned(), value.to_owned())].into(),
            enabled: None,
            seed: None,
        })
    };
    assert!(e.dispatch(&tx(vec![edge("mirror")])).is_err());
    e.dispatch(&tx(vec![edge("transparent")])).unwrap();
    assert!(matches!(
        layer(&e, s(1)).effects[0],
        ImageEffect::Blur {
            transparent: true,
            ..
        }
    ));
}

#[test]
fn grain_is_drawn_anew_every_frame_and_glitch_at_its_frequency() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("grain", EffectKind::Grain, None),
        add("glitch", EffectKind::Glitch, None),
    ]))
    .unwrap();
    let at = |frame| match layer(&e, frames(frame)).effects[..] {
        [
            ImageEffect::Grain { frame, .. },
            ImageEffect::Glitch { step, .. },
        ] => (frame, step),
        _ => panic!("grain puis glitch attendus"),
    };
    // 30 i/s, glitch à 8 Hz : un nouveau tirage toutes les 3,75 images.
    assert_eq!(at(0), (0, 0));
    assert_eq!(at(1), (1, 0));
    assert_eq!(at(4), (4, 1));
}

/// Chemin absolu d'une LUT sur chaque système (rien n'est lu sur le disque ici).
const LUT_PATH: &str = if cfg!(windows) {
    "C:\\looks\\film.cube"
} else {
    "/looks/film.cube"
};

fn set_lut(path: &str) -> Command {
    Command::SetEffectLut(SetEffectLut {
        clip: Some(ClipId::new("c1")),
        track: None,
        effect: EffectId::new("lut"),
        path: path.into(),
    })
}

#[test]
fn a_lut_file_is_chosen_only_by_set_effect_lut_and_survives_a_preset() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add("lut", EffectKind::Lut, None)]))
        .unwrap();
    // Sans fichier, la LUT ne dessine rien.
    assert!(layer(&e, s(1)).effects.is_empty());
    let by_option = Command::SetEffect(SetEffect {
        clips: vec![ClipId::new("c1")],
        effect: EffectId::new("lut"),
        params: BTreeMap::new(),
        options: [("file".to_owned(), LUT_PATH.to_owned())].into(),
        enabled: None,
        seed: None,
    });
    assert!(e.dispatch(&tx(vec![by_option])).is_err());
    assert!(e.dispatch(&tx(vec![set_lut("film.cube")])).is_err());
    assert!(
        e.dispatch(&tx(vec![set_lut(&LUT_PATH.replace(".cube", ".png"))]))
            .is_err()
    );
    e.dispatch(&tx(vec![set_lut(LUT_PATH)])).unwrap();
    let key = editor_core::lut::lut_key(LUT_PATH);
    assert_eq!(
        layer(&e, s(1)).effects,
        [ImageEffect::Lut { key, amount: 1.0 }]
    );
    e.dispatch(&tx(vec![Command::ApplyEffectPreset(ApplyEffectPreset {
        clips: vec![ClipId::new("c1")],
        effect: EffectId::new("lut"),
        preset: "none".into(),
    })]))
    .unwrap();
    assert_eq!(clip(&e, "c1").props.effects[0].options["file"], LUT_PATH);
}

#[test]
fn a_project_with_a_relative_or_remote_lut_path_is_refused_at_opening() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("lut", EffectKind::Lut, None),
        set_lut(LUT_PATH),
    ]))
    .unwrap();
    let path = temp_file("lut.json");
    save_project(&path, e.project()).unwrap();
    let good = std::fs::read_to_string(&path).unwrap();
    for bad in [
        "../film.cube",
        "//server/share/film.cube",
        "http://x/film.cube",
    ] {
        // Le chemin tel qu'il est écrit dans le JSON (barres obliques inverses doublées sous Windows).
        let written = serde_json::to_string(LUT_PATH).unwrap();
        let text = good.replace(&written, &serde_json::to_string(bad).unwrap());
        let file = temp_file("bad-lut.json");
        std::fs::write(&file, text).unwrap();
        assert!(load_project(&file).is_err(), "{bad}");
    }
}

#[test]
fn a_neutral_curve_draws_nothing_and_the_contrast_preset_bends_the_master_curve() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add(
        "curves",
        EffectKind::Curves,
        Some("neutral"),
    )]))
    .unwrap();
    assert!(layer(&e, s(1)).effects.is_empty());
    e.dispatch(&tx(vec![Command::ApplyEffectPreset(ApplyEffectPreset {
        clips: vec![ClipId::new("c1")],
        effect: EffectId::new("curves"),
        preset: "contrast".into(),
    })]))
    .unwrap();
    let [ImageEffect::Curves { points }] = layer(&e, s(1)).effects[..] else {
        panic!("des courbes attendues");
    };
    assert_eq!(&points[..5], &[0.0, 0.18, 0.5, 0.82, 1.0]);
}

#[test]
fn a_drop_shadow_falls_along_its_angle_and_an_outline_alone_has_no_shadow() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("shadow", EffectKind::DropShadow, Some("soft_shadow")),
        add("outline", EffectKind::DropShadow, Some("outline")),
    ]))
    .unwrap();
    let drawn = layer(&e, s(1)).effects;
    let ImageEffect::Shadow { dx, dy, color, .. } = drawn[0] else {
        panic!("une ombre attendue");
    };
    // 45° vers le bas à droite, 12 px, noire.
    assert!((dx - dy).abs() < 1e-4 && (dx.hypot(dy) - 12.0).abs() < 1e-3);
    assert_eq!(color, [0.0; 3]);
    let ImageEffect::Shadow {
        opacity,
        stroke,
        stroke_color,
        ..
    } = drawn[1]
    else {
        panic!("un contour attendu");
    };
    assert_eq!((opacity, stroke, stroke_color), (0.0, 6.0, [1.0; 3]));
}

#[test]
fn a_blue_key_preset_keys_blue_and_a_mosaic_has_its_block_size() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add("key", EffectKind::ChromaKey, Some("blue")),
        add("mosaic", EffectKind::Mosaic, Some("strong")),
    ]))
    .unwrap();
    let drawn = layer(&e, s(1)).effects;
    assert!(matches!(drawn[0], ImageEffect::ChromaKey { color, .. } if color[2] > color[1]));
    assert_eq!(drawn[1], ImageEffect::Mosaic { size: 60.0 });
}
