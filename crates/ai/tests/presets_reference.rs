//! Préréglages de motion design recalculés en Rust pour Bob (0.6-E) : mêmes commandes que
//! l'interface, au flick et au pixel près. `presets/reference.json` est généré et comparé par
//! `ui/src/project/presetsReference.test.ts` ; ce test le relit côté Rust.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::presets::{animation_commands, animation_presets, camera_commands, camera_presets};
use editor_core::command::Command;
use editor_core::ids::{ProjectId, SequenceId};
use editor_core::model::{Clip, Project, Sequence};
use editor_core::{Flicks, Origin, Rational, Transaction, apply_transaction};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

fn reference() -> Value {
    serde_json::from_str(include_str!("../../../presets/reference.json")).unwrap()
}

/// Un nul posé comme le clip du cas (début, durée, position, échelle, rotation, opacité), dans
/// une séquence au format de la référence.
fn clip_of(base: &Value, format: &Value) -> (Clip, Sequence) {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let set =
        |prop: &str| json!({"type": "SetClipProp", "clip": "c", "prop": prop, "value": base[prop]});
    let commands = [
        json!({"type": "AddNull", "id": "c", "track": "s.v1", "at": base["timeline_start"],
            "duration": base["duration"]}),
        set("position"),
        set("scale"),
        set("rotation"),
        set("opacity"),
    ];
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: commands
            .into_iter()
            .map(|c| serde_json::from_value::<Command>(c).unwrap())
            .collect(),
    };
    let project = apply_transaction(&p, &tx).unwrap().project;
    let mut sequence = project.active().unwrap().clone();
    let clip = sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.id.0 == "c")
        .unwrap()
        .clone();
    let n = |v: &Value| v.as_u64().unwrap() as u32;
    sequence.width = n(&format["width"]);
    sequence.height = n(&format["height"]);
    sequence.fps = Rational::new_unchecked(n(&format["fps"]["num"]), n(&format["fps"]["den"]));
    (clip, sequence)
}

/// Les commandes comme le TS les écrit : `easing` et valeurs en JSON, sans champ nul.
fn normalized(commands: Vec<Value>) -> Value {
    json!(commands)
}

#[test]
fn rust_presets_give_the_reference_commands_of_the_interface() {
    let reference = reference();
    let format = &reference["sequence"];
    for case in reference["cases"].as_array().unwrap() {
        let (clip, sequence) = clip_of(&case["clip"], format);
        let name = case["preset"].as_str().unwrap();
        let commands = if case["kind"] == "camera" {
            let preset = camera_presets().iter().find(|p| p.id == name).unwrap();
            let at = Flicks(case["playhead"].as_f64().unwrap().round() as i64);
            camera_commands(preset, &clip, &[at], &sequence, None)
        } else {
            let preset = animation_presets().iter().find(|p| p.id == name).unwrap();
            let playhead = case["playhead"].as_f64();
            animation_commands(&clip, preset, &sequence, None, playhead, Flicks(0))
        };
        assert_eq!(normalized(commands), case["commands"], "preset `{name}`");
    }
}
