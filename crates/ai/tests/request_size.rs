//! Taille de la requête envoyée à Bob, par composant (perception-v1 §8 : « on mesure au lieu de
//! deviner »). Demande type : « monte une vidéo style YouTube gaming », skill YouTube gaming
//! coché, projet de quelques clips (gameplay, facecam, musique, titre).
//!
//! Aucun réseau : la requête est construite puis mesurée. Tokens ESTIMÉS (~3,5 caractères par
//! token pour du JSON, ~4 pour du texte), pas comptés par l'API.
//!
//! Rapport : `cargo test -p editor-ai --test request_size -- --nocapture`.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentHost, AgentRequest, SkillPrompt, UiContext};
use editor_ai::llm::{HttpRequest, LlmConfig, LlmError, ProviderKind, Transport};
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::{Segment, Transcript, Word};
use editor_core::command::Command;
use editor_core::ids::{ClipId, ProjectId, SequenceId};
use editor_core::model::Project;
use editor_core::{Origin, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

/// Projet de la demande type : gameplay 30 min (vidéo + son liés) en 3 clips, facecam en 2,
/// une musique, un titre.
fn gaming_project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let s = |v: f64| (v * 705_600_000.0) as i64;
    let media = |id: &str, path: &str, kind: &str, seconds: f64, w: u32, h: u32, audio: u32| {
        [
            json!({"type": "ImportMedia", "assets": [{"id": id, "path": path, "fingerprint": id}]}),
            json!({"type": "SetMediaInfo", "media": id, "info": {"kind": kind,
                "duration": s(seconds), "width": w, "height": h,
                "fps": {"num": 60, "den": 1}, "audio_streams": audio}}),
        ]
    };
    let clip = |id: &str, media: &str, track: &str, at: f64, source_in: f64, duration: f64| {
        json!({"type": "AddClip", "id": id, "media": media, "track": track, "at": s(at),
            "source_in": s(source_in), "duration": s(duration)})
    };
    let mut commands = vec![
        json!({"type": "AddTrack", "id": "s.v2", "kind": "video"}),
        json!({"type": "AddTrack", "id": "s.v3", "kind": "video"}),
        json!({"type": "AddTrack", "id": "s.a2", "kind": "audio"}),
        json!({"type": "AddTrack", "id": "s.a3", "kind": "audio"}),
    ];
    commands.extend(media(
        "game",
        "D:/rushes/session-elden-ring.mp4",
        "video",
        1800.0,
        1920,
        1080,
        1,
    ));
    commands.extend(media(
        "cam",
        "D:/rushes/facecam.mp4",
        "video",
        1800.0,
        1280,
        720,
        1,
    ));
    commands.extend(media(
        "music",
        "D:/sons/lofi-beat.mp3",
        "audio",
        180.0,
        0,
        0,
        1,
    ));
    commands.extend([
        clip("g1", "game", "s.v1", 0.0, 12.0, 95.0),
        clip("g2", "game", "s.v1", 95.0, 340.0, 120.0),
        clip("g3", "game", "s.v1", 215.0, 1210.0, 80.0),
        clip("c1", "cam", "s.v2", 0.0, 12.0, 95.0),
        clip("c2", "cam", "s.v2", 95.0, 340.0, 120.0),
        clip("mu", "music", "s.a3", 0.0, 0.0, 180.0),
        json!({"type": "AddTextClip", "id": "t1", "track": "s.v3", "at": 0, "duration": s(3.0),
            "text": "Elden Ring, épisode 4", "style": {"font_family": "Anton", "font_size": 140}}),
    ]);
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: commands
            .into_iter()
            .map(|c| serde_json::from_value::<Command>(c).unwrap())
            .collect(),
    };
    apply_transaction(&p, &tx).unwrap().project
}

/// Commentaire de 5 min : 60 phrases de 12 mots.
fn commentary() -> Transcript {
    let segments = (0..60)
        .map(|n| {
            let start = 12.0 + f64::from(n) * 5.0;
            let words: Vec<Word> = (0..12)
                .map(|w| Word {
                    text: format!(" mot{w}"),
                    start: start + f64::from(w) * 0.35,
                    end: start + f64::from(w) * 0.35 + 0.3,
                    probability: 0.9,
                })
                .collect();
            Segment {
                text: words.iter().map(|w| w.text.as_str()).collect(),
                start,
                end: start + 4.2,
                words,
            }
        })
        .collect();
    Transcript {
        language: "fr".into(),
        model: "base".into(),
        segments,
    }
}

struct Host {
    project: Project,
}

impl AgentHost for Host {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext {
            language: "fr".into(),
            ..UiContext::default()
        }
    }
    fn transcript(&self, media: &str) -> Option<Transcript> {
        (media == "game").then(commentary)
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
}

/// Garde la première requête et répond par un texte (fin de la demande).
struct FirstRequest(RefCell<Option<HttpRequest>>);

impl Transport for FirstRequest {
    fn send(&self, request: &HttpRequest) -> Result<Value, LlmError> {
        self.0.borrow_mut().get_or_insert(request.clone());
        Ok(
            json!({"content": [{"type": "text", "text": "ok"}], "stop_reason": "end_turn",
            "usage": {}}),
        )
    }
}

fn gaming_request() -> HttpRequest {
    let config = LlmConfig {
        provider: ProviderKind::Anthropic,
        model: "bobine-agent".into(),
        base_url: "https://example.invalid/v1/llm".into(),
        api_key: Some("session".into()),
        demand_id: None,
    };
    let request = AgentRequest {
        prompt: "Monte une vidéo style YouTube gaming avec ces rushes".into(),
        language: "fr".into(),
        max_context_clips: 100,
        id_prefix: "ai-1".into(),
        skills: vec![SkillPrompt {
            name: "YouTube gaming".into(),
            instructions: include_str!("../../../extensions/skills/genez.gaming/skill.md").into(),
        }],
        ..AgentRequest::default()
    };
    let host = Host {
        project: gaming_project(),
    };
    let transport = FirstRequest(RefCell::new(None));
    agent::run(
        &config,
        &request,
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    transport.0.into_inner().unwrap()
}

/// Tokens estimés d'un JSON (~3,5 caractères par token).
fn json_tokens(bytes: usize) -> usize {
    (bytes as f64 / 3.5).round() as usize
}

/// Tokens estimés d'un texte (~4 caractères par token).
fn text_tokens(bytes: usize) -> usize {
    (bytes as f64 / 4.0).round() as usize
}

/// Une ligne du rapport : composant, octets, tokens estimés.
struct Part {
    name: String,
    bytes: usize,
    tokens: usize,
}

fn measure(body: &Value) -> Vec<Part> {
    let mut parts = Vec::new();
    let system = body["system"].as_str().unwrap_or_default();
    let (rules, skills) = system
        .split_once("\n\nSkills the user chose")
        .map_or((system, ""), |(a, b)| (a, b));
    parts.push(Part {
        name: "system: rules".into(),
        bytes: rules.len(),
        tokens: text_tokens(rules.len()),
    });
    parts.push(Part {
        name: "system: skill YouTube gaming".into(),
        bytes: skills.len(),
        tokens: text_tokens(skills.len()),
    });
    for tool in body["tools"].as_array().unwrap() {
        let bytes = tool.to_string().len();
        // Une description est du texte, un schéma du JSON.
        let description = tool["description"].as_str().unwrap_or_default().len();
        parts.push(Part {
            name: format!("tool: {}", tool["name"].as_str().unwrap_or_default()),
            bytes,
            tokens: text_tokens(description) + json_tokens(bytes - description),
        });
    }
    let first = body["messages"][0]["content"]
        .as_str()
        .unwrap_or_default()
        .len();
    parts.push(Part {
        name: "message: editor state + request".into(),
        bytes: first,
        tokens: json_tokens(first),
    });
    parts
}

fn total(parts: &[Part]) -> usize {
    parts.iter().map(|p| p.tokens).sum()
}

#[test]
fn report_the_size_of_a_new_gaming_request() {
    let request = gaming_request();
    let parts = measure(&request.body);
    println!("\n| Composant | Octets | Tokens estimés |\n| --- | ---: | ---: |");
    for p in &parts {
        println!("| {} | {} | {} |", p.name, p.bytes, p.tokens);
    }
    let tools: usize = parts
        .iter()
        .filter(|p| p.name.starts_with("tool:"))
        .map(|p| p.tokens)
        .sum();
    println!("| **tools (all)** | | **{tools}** |");
    println!(
        "| **total** | {} | **{}** |",
        request.body.to_string().len(),
        total(&parts)
    );

    // Résultats d'outils courants, pour la même demande.
    let host = Host {
        project: gaming_project(),
    };
    for (tool, input) in [
        ("get_sequence_summary", json!({})),
        ("get_transcript", json!({"media": "game"})),
        ("get_transcript", json!({"media": "game", "words": true})),
        (
            "describe_commands",
            json!({"names": ["PunchIn", "SetTrackState", "SetCleanVoice", "AddTextClip"]}),
        ),
    ] {
        let text = agent::run_tool(&host, tool, &input).unwrap().text;
        println!(
            "| result: {tool} | {} | {} |",
            text.len(),
            json_tokens(text.len())
        );
    }
}

/// Plafond de la requête de base (conversation neuve, avant tout outil), en tokens estimés :
/// la valeur atteinte le 2026-11-27 (6 598) + 10 %. Avant le schéma à la demande : 30 360.
/// Un dépassement veut dire qu'un outil, le prompt ou l'état de l'éditeur a grossi : le
/// mesurer (`report_the_size_of_a_new_gaming_request`) avant de relever le plafond.
const BASE_REQUEST_CEILING: usize = 7_258;

#[test]
fn a_new_request_stays_under_its_token_ceiling() {
    let total = total(&measure(&gaming_request().body));
    assert!(
        total <= BASE_REQUEST_CEILING,
        "new request: {total} estimated tokens, ceiling {BASE_REQUEST_CEILING}"
    );
}
