//! Bob de la v1 (docs/ia/derush-et-effets-v1.md, « Tranché » 5) : dérush, sélection, habillage
//! de la sélection et réponses, avec un modèle simulé (réponses enregistrées) : aucun réseau.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentHost, AgentOutcome, AgentRequest, UiContext};
use editor_ai::llm::{HttpRequest, LlmConfig, LlmError, ProviderKind, Transport};
use editor_ai::mcp;
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::{Segment, Transcript, Word};
use editor_core::command::Command;
use editor_core::ids::{ClipId, ProjectId, SequenceId};
use editor_core::model::{MediaRangeKind, Project};
use editor_core::{Origin, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

const SECOND: i64 = 705_600_000;

/// Séquence 1920 × 1080 à 30 i/s : un rush parlé de 30 s, deux clips de 10 s bout à bout.
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let commands = [
        json!({"type": "SetSequenceSettings", "width": 1920, "height": 1080,
            "fps": {"num": 30, "den": 1}, "auto_settings": false}),
        json!({"type": "ImportMedia", "assets": [{"id": "rush", "path": "C:/rushes/rush.mp4",
            "fingerprint": "rush"}]}),
        json!({"type": "SetMediaInfo", "media": "rush", "info": {"kind": "video",
            "duration": 30 * SECOND, "width": 1920, "height": 1080,
            "fps": {"num": 30, "den": 1}, "audio_streams": 1}}),
        json!({"type": "AddClip", "id": "c1", "media": "rush", "track": "s.v1", "at": 0,
            "duration": 10 * SECOND}),
        json!({"type": "AddClip", "id": "c2", "media": "rush", "track": "s.v1",
            "at": 10 * SECOND, "source_in": 10 * SECOND, "duration": 10 * SECOND}),
    ];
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
    selected_clips: Vec<String>,
}

impl AgentHost for Host {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext {
            selected_clips: self.selected_clips.clone(),
            language: "fr".into(),
            ..UiContext::default()
        }
    }
    fn transcript(&self, media: &str) -> Option<Transcript> {
        // Deux prises de la même phrase (la première bégaie), puis une autre phrase.
        (media == "rush").then(|| Transcript {
            language: "fr".into(),
            model: "small".into(),
            segments: vec![
                sentence("Bonjour je suis je suis Rose de WeSur.", 1.0),
                sentence("Bonjour je suis Rose de WeSur.", 7.0),
                sentence("WeSur compare trente assureurs pour vous.", 14.0),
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

fn host(selected: &[&str]) -> Host {
    Host {
        project: project(),
        selected_clips: selected.iter().map(|c| c.to_string()).collect(),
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
        model: "bobine-agent".into(),
        base_url: String::new(),
        api_key: Some("session".into()),
        demand_id: None,
    }
}

fn tool(id: &str, name: &str, input: Value) -> Value {
    json!({
        "content": [{"type": "tool_use", "id": id, "name": name, "input": input}],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 1000, "output_tokens": 100}
    })
}

fn text(text: &str) -> Value {
    json!({
        "content": [{"type": "text", "text": text}],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 500, "output_tokens": 20}
    })
}

/// Réponse du tri du dérush (un appel du moteur, même transport que Bob).
fn sorted() -> Value {
    tool(
        "t-sort",
        "submit_derush",
        json!({"decisions": [
            {"group": "g1", "state": "keep", "pick": "m2", "reason": "Prise fluide et entière"},
            {"group": "g3", "state": "keep", "pick": "m4", "reason": "La promesse"}
        ]}),
    )
}

fn ask(host: &Host, prompt: &str, transport: &Recorded) -> AgentOutcome {
    let request = AgentRequest {
        prompt: prompt.into(),
        language: "fr".into(),
        max_context_clips: 50,
        id_prefix: "ai-1".into(),
        self_review: true,
        ..AgentRequest::default()
    };
    agent::run(
        &config(),
        &request,
        host,
        transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap()
}

fn tool_names(request: &HttpRequest) -> Vec<String> {
    request.body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn bob_gets_reading_tools_questions_and_his_three_tasks_never_the_full_edit_tools() {
    let transport = recorded(vec![text("ok")]);
    ask(&host(&[]), "Combien dure la vidéo ?", &transport);
    let names = tool_names(&transport.requests.borrow()[0]);
    for kept in [
        "get_sequence_summary",
        "get_transcript",
        "search_transcripts",
        "look_media",
        "look_sequence",
        "ask_user",
        "derush",
        "make_selection",
        "style_selection",
    ] {
        assert!(names.iter().any(|n| n == kept), "{kept} missing: {names:?}");
    }
    for removed in [
        "propose_transaction",
        "describe_commands",
        "cut_list",
        "assemble",
        "keep_lines",
        "add_captions",
        "apply_preset",
        "draw",
        "place_sound",
        "add_accents",
        "cut_to_speaker",
        "use_media",
        "finish_edit",
        "fix_transcripts",
        "get_silences",
    ] {
        assert!(
            !names.iter().any(|n| n == removed),
            "{removed} still offered"
        );
    }
}

#[test]
fn the_mcp_server_keeps_its_edit_tools_and_never_gets_bobs_tasks() {
    let names: Vec<String> = mcp::tools()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    for kept in ["apply_transaction", "assemble", "cut_list", "apply_preset"] {
        assert!(names.iter().any(|n| n == kept), "{kept} missing");
    }
    for task in ["derush", "make_selection", "style_selection", "ask_user"] {
        assert!(!names.iter().any(|n| n == task), "{task} offered to MCP");
    }
}

#[test]
fn the_prompt_says_what_bob_does_and_does_not_do_in_this_version() {
    let prompt = agent::system_prompt("fr");
    assert!(prompt.contains("`derush`") && prompt.contains("`style_selection`"));
    assert!(prompt.contains("You do not edit in this version"));
    assert!(prompt.contains("Never pretend an edit was done"));
    assert!(prompt.contains("Act by default"));
    assert!(prompt.contains("Call `ask_user` only when two readings give very different results"));
    assert!(!prompt.contains("propose_transaction"));
}

#[test]
fn a_derush_asked_to_bob_marks_the_moments_on_the_media_and_keeps_his_answer() {
    let host = host(&[]);
    let transport = recorded(vec![
        tool(
            "t1",
            "derush",
            json!({"media": ["rush"], "intent": "pub de 30 s"}),
        ),
        sorted(),
        text("J'ai trié les moments du rush.\n→ Je peux monter la sélection des moments gardés."),
    ]);
    let outcome = ask(
        &host,
        "Garde les bons moments pour une pub de 30 s",
        &transport,
    );
    assert_eq!(outcome.message, "J'ai trié les moments du rush.");
    assert_eq!(
        outcome.suggestion.as_deref(),
        Some("Je peux monter la sélection des moments gardés.")
    );
    let proposal = outcome.proposal.unwrap();
    let applied = apply_transaction(&host.project, &proposal.transaction)
        .unwrap()
        .project;
    let ranges = &applied
        .media
        .iter()
        .find(|m| m.id.0 == "rush")
        .unwrap()
        .ranges;
    assert!(ranges.iter().all(|r| r.by_ai));
    assert!(ranges.iter().any(|r| r.kind == MediaRangeKind::Favorite));
    // Le dérush ne touche jamais la timeline.
    assert_eq!(applied.active(), host.project.active());
    // Le tri a reçu l'intention, et Bob le bilan du dérush dans le résultat de l'outil.
    let requests = transport.requests.borrow();
    assert!(requests[1].body.to_string().contains("pub de 30 s"));
    let result = requests[2].body["messages"].to_string();
    assert!(result.contains("gardés"), "{result}");
}

#[test]
fn a_selection_after_the_derush_in_the_same_request_uses_its_kept_moments() {
    let host = host(&[]);
    let transport = recorded(vec![
        tool("t1", "derush", json!({"media": ["rush"]})),
        sorted(),
        tool("t2", "make_selection", json!({})),
        text("La séquence Sélection est prête."),
    ]);
    let outcome = ask(&host, "Dérushe et fais-moi la sélection", &transport);
    let proposal = outcome.proposal.unwrap();
    let applied = apply_transaction(&host.project, &proposal.transaction)
        .unwrap()
        .project;
    let selection = applied
        .sequences
        .iter()
        .find(|s| s.name == "Sélection")
        .unwrap();
    let clips: usize = selection.tracks.iter().map(|t| t.clips.len()).sum();
    assert!(clips >= 2, "the kept moments end to end");
    assert!(!selection.markers.is_empty(), "a range marker per moment");
}

#[test]
fn bob_dresses_the_selected_clips_with_one_effect() {
    let host = host(&["c1"]);
    let transport = recorded(vec![
        tool(
            "t1",
            "style_selection",
            json!({"prompt": "titre punchy au début"}),
        ),
        tool(
            "t-choose",
            "choose_effect",
            json!({"options": [{"template": "hook_title",
                "params": {"text": "Trente assureurs comparés"}, "message": "Un titre d'accroche."}]}),
        ),
        text("J'ai posé un titre d'accroche sur le premier clip."),
    ]);
    let outcome = ask(&host, "Mets un titre punchy", &transport);
    let proposal = outcome.proposal.unwrap();
    assert!(proposal.transaction.label.starts_with("Effet"));
    assert!(apply_transaction(&host.project, &proposal.transaction).is_ok());
    // Le modèle de l'effet a reçu le style demandé.
    assert!(
        transport.requests.borrow()[1]
            .body
            .to_string()
            .contains("titre punchy au début")
    );
}

#[test]
fn without_a_selection_the_dressing_comes_back_to_bob_who_asks_to_select_clips() {
    let host = host(&[]);
    let transport = recorded(vec![
        tool("t1", "style_selection", json!({"prompt": "zoom impact"})),
        text("Sélectionne d'abord les clips à habiller."),
    ]);
    let outcome = ask(&host, "Un zoom impact", &transport);
    assert!(outcome.proposal.is_none());
    let requests = transport.requests.borrow();
    let result = requests[1].body["messages"].to_string();
    assert!(result.contains("no clip selected"), "{result}");
}
