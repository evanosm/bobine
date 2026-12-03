//! Atelier de bout en bout avec un modèle simulé (réponses enregistrées) : aucun appel réseau.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{AgentHost, UiContext};
use editor_ai::llm::{HttpRequest, LlmConfig, LlmError, ProviderKind, Transport};
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::{Segment, Transcript, Word};
use editor_core::command::{AddClip, Command, ImportMedia, ImportedAsset, SetMediaInfo};
use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId};
use editor_core::model::{MediaInfo, MediaKind, Project};
use editor_core::{Flicks, Origin, Rational, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

/// Un rush vidéo de 30 s posé sur la timeline.
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: vec![
            Command::ImportMedia(ImportMedia {
                assets: vec![ImportedAsset {
                    id: MediaId("rush".into()),
                    path: "C:/rushes/rush.mp4".into(),
                    fingerprint: "f".into(),
                }],
            }),
            Command::SetMediaInfo(SetMediaInfo {
                media: MediaId("rush".into()),
                info: MediaInfo {
                    kind: MediaKind::Video,
                    duration: Flicks::from_seconds(30),
                    width: 1920,
                    height: 1080,
                    fps: Rational::new_unchecked(25, 1),
                    audio_streams: 1,
                },
            }),
            Command::AddClip(AddClip {
                id: ClipId("c1".into()),
                media: MediaId("rush".into()),
                track: TrackId("s.v1".into()),
                at: Flicks::ZERO,
                source_in: None,
                duration: None,
                mode: None,
            }),
        ],
    };
    apply_transaction(&p, &tx).unwrap().project
}

fn sentence(text: &str, start: f64) -> Segment {
    let words: Vec<Word> = text
        .split_whitespace()
        .enumerate()
        .map(|(i, w)| Word {
            text: w.into(),
            start: start + 0.4 * i as f64,
            end: start + 0.4 * i as f64 + 0.35,
            probability: 1.0,
        })
        .collect();
    Segment {
        text: text.into(),
        start,
        end: words.last().map_or(start, |w| w.end),
        words,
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
        UiContext::default()
    }
    fn transcript(&self, media: &str) -> Option<Transcript> {
        (media == "rush").then(|| Transcript {
            language: "fr".into(),
            model: "small".into(),
            segments: vec![
                sentence("Bonjour, je suis Rose de WeSur.", 1.0),
                sentence("WeSur compare trente assureurs pour vous.", 6.0),
                sentence("Essayez-le dès aujourd'hui.", 12.0),
            ],
        })
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
}

struct Recorded {
    replies: RefCell<Vec<Value>>,
    requests: RefCell<Vec<HttpRequest>>,
}

impl Transport for Recorded {
    fn send(&self, request: &HttpRequest) -> Result<Value, LlmError> {
        self.requests.borrow_mut().push(request.clone());
        self.replies
            .borrow_mut()
            .pop()
            .ok_or_else(|| LlmError::Network("no more recorded replies".into()))
    }
}

fn recorded(replies: Vec<Value>) -> Recorded {
    Recorded {
        replies: RefCell::new(replies.into_iter().rev().collect()),
        requests: RefCell::new(Vec::new()),
    }
}

fn config() -> LlmConfig {
    LlmConfig {
        provider: ProviderKind::Anthropic,
        model: "claude-sonnet-5-5".into(),
        base_url: String::new(),
        api_key: Some("sk-test".into()),
        demand_id: None,
    }
}

fn tool(name: &str, input: Value) -> Value {
    json!({
        "content": [{"type": "tool_use", "id": format!("t-{name}"), "name": name, "input": input}],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 2000, "output_tokens": 300}
    })
}

fn brief() -> Value {
    json!({"project_type": "promo", "goal": "Présenter WeSur en une minute.",
        "duration_target_s": null, "duration_max_s": null, "aspect": "keep", "pacing": "natural",
        "dialogue_priority": "high", "preserve_authenticity": true, "captions": false,
        "hook_title": false})
}

/// Un plan en trois passages ; `hook` : id de l'événement du premier.
fn plan(hook: &str) -> Value {
    json!({"label": "Pub WeSur", "story": ["Présentation", "Promesse", "Appel"],
        "segments": [
            {"from": hook, "to": hook, "role": "hook", "events": ["e1"], "why": "Elle se présente."},
            {"from": "e2", "to": "e2", "role": "development", "events": ["e2"], "why": "La promesse."},
            {"from": "e3", "to": "e3", "role": "call_to_action", "events": ["e3"], "why": "L'appel."}
        ],
        "decisions": [{"decision": "Ordre chronologique", "why": "Le récit tient tel quel."}],
        "message": "J'ai monté la présentation en trois phrases.",
        "suggestions": ["ajouter des sous-titres"]})
}

fn request(rounds: u32) -> editor_atelier::Request {
    editor_atelier::Request {
        prompt: "Monte une pub avec ces rushes.".into(),
        skills: Vec::new(),
        id_prefix: "ai-1".into(),
        watch: false,
        max_rounds: rounds,
    }
}

#[test]
fn the_plan_becomes_a_valid_edit_of_the_planned_passages_in_a_new_sequence() {
    let host = Host { project: project() };
    let transport = recorded(vec![
        tool("submit_brief", brief()),
        tool("submit_plan", plan("e1")),
    ]);
    let mut stages = Vec::new();
    let out = editor_atelier::run(&config(), &request(0), &host, &transport, &mut |s| {
        stages.push(s.to_string())
    })
    .unwrap();
    assert_eq!(stages, ["percevoir", "brief", "plan", "exécuter"]);
    assert_eq!(out.calls, 2);
    assert!(out.events >= 3, "les trois phrases sont des événements");
    let commands = &out.proposal.as_ref().unwrap().transaction.commands;
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, Command::CreateSequence(_)))
    );
    let clips = commands
        .iter()
        .filter(|c| matches!(c, Command::AddClip(a) if a.media.0 == "rush"))
        .count();
    assert_eq!(clips, 3, "un clip par passage du plan");
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, Command::ImportMedia(_)))
    );
    assert!(out.message.contains("trois phrases") && out.message.contains("Pour la suite"));
    // Le brief et l'index voyagent dans la requête du plan, pas d'historique de conversation.
    let requests = transport.requests.borrow();
    let plan_request = requests[1].body.to_string();
    assert!(plan_request.contains("BRIEF") && plan_request.contains("speech"));
}

#[test]
fn a_plan_citing_an_unknown_event_is_refused_and_the_model_fixes_it() {
    let host = Host { project: project() };
    let transport = recorded(vec![
        tool("submit_brief", brief()),
        tool("submit_plan", plan("e9")),
        tool("submit_plan", plan("e1")),
    ]);
    let out = editor_atelier::run(&config(), &request(0), &host, &transport, &mut |_| {}).unwrap();
    assert_eq!(out.calls, 3);
    let refusal = transport.requests.borrow()[2].body.to_string();
    assert!(refusal.contains("unknown event `e9`"), "{refusal}");
    assert!(out.proposal.is_some());
}

#[test]
fn without_the_video_model_a_clean_draft_ends_after_one_critique_with_no_revision() {
    let host = Host { project: project() };
    let transport = recorded(vec![
        tool("submit_brief", brief()),
        tool("submit_plan", plan("e1")),
    ]);
    let out = editor_atelier::run(&config(), &request(2), &host, &transport, &mut |_| {}).unwrap();
    assert_eq!(out.rounds.len(), 1);
    assert!(out.rounds[0].revision.is_none());
    assert!(out.rounds[0].unseen.is_some());
    assert_eq!(out.calls, 2, "aucun appel de révision");
}
