//! `cut_to_speaker` : coupes de caméra sur le micro le plus fort, sans réseau ni modèle.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent;
use editor_ai::signals::Signals;
use editor_core::ids::{ProjectId, SequenceId};
use editor_core::model::Project;
use editor_core::{Origin, Transaction, apply_transaction};
use serde_json::json;

/// Une image à 25 im./s, en flicks.
fn frames(n: i64) -> i64 {
    n * 28_224_000
}

/// Deux invités, une caméra et un micro chacun, 20 s.
fn two_guests_project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let seconds = |s: i64| s * 705_600_000;
    let media = |id: &str, kind: &str, size: (u32, u32), audio: u32| {
        [
            json!({"type": "ImportMedia", "assets": [{"id": id, "path": format!("C:/{id}"), "fingerprint": id}]}),
            json!({"type": "SetMediaInfo", "media": id, "info": {"kind": kind,
                "duration": seconds(20), "width": size.0, "height": size.1,
                "fps": {"num": 25, "den": 1}, "audio_streams": audio}}),
        ]
    };
    let mut commands = vec![
        json!({"type": "AddTrack", "id": "s.v2", "kind": "video"}),
        json!({"type": "AddTrack", "id": "s.a2", "kind": "audio"}),
    ];
    for (id, kind, size, audio) in [
        ("cam1", "video", (1920, 1080), 0),
        ("cam2", "video", (1920, 1080), 0),
        ("mic1", "audio", (0, 0), 1),
        ("mic2", "audio", (0, 0), 1),
    ] {
        commands.extend(media(id, kind, size, audio));
    }
    commands.extend([
        json!({"type": "AddClip", "id": "c1", "media": "cam1", "track": "s.v1", "at": 0}),
        json!({"type": "AddClip", "id": "c2", "media": "cam2", "track": "s.v2", "at": 0}),
        json!({"type": "AddClip", "id": "m1", "media": "mic1", "track": "s.a1", "at": 0}),
        json!({"type": "AddClip", "id": "m2", "media": "mic2", "track": "s.a2", "at": 0}),
    ]);
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: commands
            .into_iter()
            .map(|c| serde_json::from_value(c).unwrap())
            .collect(),
    };
    apply_transaction(&p, &tx).unwrap().project
}

#[test]
fn the_camera_cuts_to_whoever_has_the_loudest_mic() {
    // Un niveau par dixième de seconde : le micro de celui qui parle à -20 dB, l'autre capte à -45.
    // Le premier parle jusqu'à 8 s, le second ensuite.
    let levels = |media: &str| -> Option<Signals> {
        let first = media == "mic1";
        let levels = (0..200)
            .map(|k| if (k < 80) == first { -20.0 } else { -45.0 })
            .collect();
        Some(Signals {
            levels,
            ..Default::default()
        })
    };
    let (valid, text) = agent::propose_speaker_cuts(
        &two_guests_project(),
        &json!({"mics": ["m1", "m2"], "cameras": ["c1", "c2"]}),
        "ai-1",
        &levels,
        &|_| None,
    )
    .unwrap();
    let commands = serde_json::to_value(&valid.transaction.commands).unwrap();
    let commands = commands.as_array().unwrap();
    // Une coupe à 8 s (image 200) par caméra, puis le morceau muet de chacune est masqué.
    let splits: Vec<_> = commands
        .iter()
        .filter(|c| c["type"] == "SplitClip")
        .collect();
    assert_eq!(splits.len(), 2);
    assert!(splits.iter().all(|c| c["at"] == frames(200)));
    let hidden: Vec<String> = commands
        .iter()
        .filter(|c| c["type"] == "SetClipProp")
        .map(|c| c["clip"].as_str().unwrap().to_string())
        .collect();
    // Caméra 2 : masquée avant 8 s (clip d'origine) ; caméra 1 : masquée après (morceau de droite).
    assert_eq!(hidden.len(), 2);
    assert!(hidden.contains(&"c2".to_string()), "{hidden:?}");
    assert!(text.contains("0@0f 1@200f"), "{text}");
}

#[test]
fn a_cut_to_speaker_without_a_second_mic_says_what_is_missing() {
    let err = agent::propose_speaker_cuts(
        &two_guests_project(),
        &json!({"mics": ["m1"]}),
        "ai-1",
        &|_| None,
        &|_| None,
    )
    .unwrap_err();
    assert!(err.contains("at least 2"), "{err}");
}
