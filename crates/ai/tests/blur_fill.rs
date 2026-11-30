//! `blur_fill` (P2, fiches pub et streamer) : un fond flou pour remplir le cadre derrière un clip.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent;
use editor_core::command::Command;
use editor_core::ids::{ProjectId, SequenceId};
use editor_core::model::Project;
use editor_core::{Flicks, Origin, Transaction, apply_transaction};
use serde_json::{Value, json};

const SECOND: i64 = 705_600_000;

/// Une séquence 1920 x 1080 avec un clip vertical (1080 x 1920, avec son) et un clip plein cadre.
fn project() -> Project {
    let commands: Vec<Value> = vec![
        json!({"type": "SetSequenceSettings", "width": 1920, "height": 1080}),
        json!({"type": "ImportMedia", "assets": [
            {"id": "vert", "path": "C:/rushes/vertical.mp4", "fingerprint": "vert"},
            {"id": "wide", "path": "C:/rushes/large.mp4", "fingerprint": "wide"}]}),
        json!({"type": "SetMediaInfo", "media": "vert", "info": {"kind": "video",
            "duration": 20 * SECOND, "width": 1080, "height": 1920,
            "fps": {"num": 30, "den": 1}, "audio_streams": 1}}),
        json!({"type": "SetMediaInfo", "media": "wide", "info": {"kind": "video",
            "duration": 20 * SECOND, "width": 1920, "height": 1080,
            "fps": {"num": 30, "den": 1}, "audio_streams": 0}}),
        json!({"type": "AddClip", "id": "v", "media": "vert", "track": "s.v1",
            "at": 0, "duration": 10 * SECOND}),
        json!({"type": "AddTrack", "id": "s.v2", "kind": "video"}),
        json!({"type": "AddClip", "id": "w", "media": "wide", "track": "s.v2",
            "at": 0, "duration": 10 * SECOND}),
    ];
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: commands
            .into_iter()
            .map(|c| serde_json::from_value::<Command>(c).unwrap())
            .collect(),
    };
    let empty = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    apply_transaction(&empty, &tx).unwrap().project
}

#[test]
fn blur_fill_puts_a_blurred_enlarged_copy_without_sound_under_a_vertical_clip() {
    let before = project();
    let (valid, _) = agent::propose_preset(
        &before,
        &json!({"label": "Fond flou", "preset": "blur_fill", "clips": ["v"]}),
        "ai-1",
        Flicks(0),
    )
    .unwrap();
    let after = apply_transaction(&before, &valid.transaction)
        .unwrap()
        .project;
    let clips: Vec<_> = after.sequences[0]
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .collect();
    let copy = clips
        .iter()
        .find(|c| c.id.0 == "ai-1-blur0")
        .expect("the blurred copy exists");
    assert_eq!(copy.props.effects.len(), 1);
    let editor_core::model::Animatable::Static(scale) = copy.props.transform.scale else {
        panic!("a fixed scale");
    };
    assert!(scale > 3.0, "{scale}");
    assert!(
        !clips.iter().any(|c| c.id.0 == "ai-1-blur0.a1"),
        "the copy has no sound"
    );
}

#[test]
fn blur_fill_refuses_a_clip_that_already_fills_the_frame() {
    let error = agent::propose_preset(
        &project(),
        &json!({"label": "x", "preset": "blur_fill", "clips": ["w"]}),
        "ai-1",
        Flicks(0),
    )
    .unwrap_err();
    assert!(error.contains("blur_fill"), "{error}");
}
