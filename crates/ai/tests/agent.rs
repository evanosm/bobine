//! Agent et serveur MCP avec un LLM simulé (réponses enregistrées) : aucun appel réseau
//! (knowledge/06 : « tests d'intégration en CI avec un LLM simulé »).
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentError, AgentHost, AgentRequest, UiContext, ValidProposal};
use editor_ai::llm::{HttpRequest, LlmConfig, LlmError, ProviderKind, ToolImage, Transport};
use editor_ai::mcp::{self, TransactionSink, TransactionStatus};
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::Transcript;
use editor_core::command::{
    AddClip, Command, CreateSequence, ImportMedia, ImportedAsset, SetMediaInfo,
};
use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId};
use editor_core::model::{MediaInfo, MediaKind, Project};
use editor_core::{Flicks, Origin, Rational, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

/// Projet de test : une musique de 60 s posée à 0 sur la piste A1.
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: vec![
            Command::ImportMedia(ImportMedia {
                assets: vec![ImportedAsset {
                    id: MediaId("music".into()),
                    path: "C:/sons/Musique.mp3".into(),
                    fingerprint: "f".into(),
                }],
            }),
            Command::SetMediaInfo(SetMediaInfo {
                media: MediaId("music".into()),
                info: MediaInfo {
                    kind: MediaKind::Audio,
                    duration: Flicks::from_seconds(60),
                    width: 0,
                    height: 0,
                    fps: Rational::new_unchecked(25, 1),
                    audio_streams: 1,
                },
            }),
            Command::AddClip(AddClip {
                id: ClipId("m1".into()),
                media: MediaId("music".into()),
                track: TrackId("s.a1".into()),
                at: Flicks::ZERO,
                source_in: None,
                duration: None,
                mode: None,
            }),
        ],
    };
    apply_transaction(&p, &tx).unwrap().project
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
    fn transcript(&self, _media: &str) -> Option<Transcript> {
        None
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
}

/// Transport simulé : renvoie les réponses enregistrées dans l'ordre et garde les requêtes.
struct Recorded {
    replies: RefCell<Vec<Value>>,
    requests: RefCell<Vec<HttpRequest>>,
}

impl Recorded {
    fn new(replies: Vec<Value>) -> Recorded {
        Recorded {
            replies: RefCell::new(replies.into_iter().rev().collect()),
            requests: RefCell::new(Vec::new()),
        }
    }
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

fn anthropic() -> LlmConfig {
    LlmConfig {
        provider: ProviderKind::Anthropic,
        model: "claude-opus-5-5".into(),
        base_url: String::new(),
        api_key: Some("sk-test".into()),
        demand_id: None,
    }
}

fn openai_local() -> LlmConfig {
    LlmConfig {
        provider: ProviderKind::OpenAiCompatible,
        model: "llama".into(),
        base_url: "http://localhost:11434/v1".into(),
        api_key: None,
        demand_id: None,
    }
}

fn request(prompt: &str) -> AgentRequest {
    AgentRequest {
        prompt: prompt.into(),
        language: "fr".into(),
        max_context_clips: 100,
        id_prefix: "ai-1".into(),
        ..AgentRequest::default()
    }
}

/// Réponse Anthropic qui appelle un outil.
fn anthropic_tool(id: &str, name: &str, input: Value) -> Value {
    json!({
        "content": [
            {"type": "thinking", "thinking": "", "signature": "sig"},
            {"type": "tool_use", "id": id, "name": name, "input": input}
        ],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 1000, "output_tokens": 100, "cache_read_input_tokens": 6000}
    })
}

fn anthropic_text(text: &str) -> Value {
    json!({
        "content": [{"type": "text", "text": text}],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 500, "output_tokens": 20}
    })
}

fn volume(db: f64) -> Value {
    json!({
        "label": "Musique à −18 dB",
        "commands": [{"type": "SetClipProp", "clip": "m1", "prop": "volume_db", "value": db}]
    })
}

fn run(
    config: &LlmConfig,
    transport: &Recorded,
) -> (Result<agent::AgentOutcome, AgentError>, Vec<String>) {
    let host = Host { project: project() };
    let mut journal = Vec::new();
    let outcome = agent::run(
        config,
        &request("Mets la musique à −18 dB"),
        &host,
        transport,
        &mut |kind, _| journal.push(kind.to_string()),
        &mut |_| {},
        &|| false,
    );
    (outcome, journal)
}

/// Le proxy de crédits : `bobine-agent`, jeton de session, un identifiant par demande.
fn credits_proxy() -> LlmConfig {
    LlmConfig {
        provider: ProviderKind::Anthropic,
        model: "bobine-agent".into(),
        base_url: "https://api.example.test/v1/llm".into(),
        api_key: Some("session".into()),
        demand_id: Some("0f5b8c1a-1d2e-4f3a-9b8c-7d6e5f4a3b2c".into()),
    }
}

/// Réponse du proxy : celle d'Anthropic, plus le décompte de la demande.
fn charged(mut reply: Value, demand_credits: u32, credits_remaining: u32) -> Value {
    reply["bobine"] =
        json!({"demand_credits": demand_credits, "credits_remaining": credits_remaining});
    reply
}

#[test]
fn every_call_of_a_demand_carries_the_same_demand_id_and_the_outcome_gives_its_credits() {
    let transport = Recorded::new(vec![
        charged(
            anthropic_tool("t1", "find_clips", json!({"name": "musique"})),
            2,
            1_238,
        ),
        charged(
            anthropic_tool("t2", "propose_transaction", volume(-18.0)),
            5,
            1_235,
        ),
    ]);
    let (outcome, _) = run(&credits_proxy(), &transport);
    let outcome = outcome.unwrap();
    // Le dernier décompte porte le total de la demande, arrondi une fois par le serveur.
    assert_eq!(outcome.credits, Some(5));
    assert_eq!(outcome.credits_remaining, Some(1_235));
    let requests = transport.requests.borrow();
    assert_eq!(requests.len(), 2);
    for request in requests.iter() {
        assert!(request.headers.contains(&(
            "x-bobine-demand-id".to_string(),
            "0f5b8c1a-1d2e-4f3a-9b8c-7d6e5f4a3b2c".to_string()
        )));
    }
}

#[test]
fn an_exhausted_balance_comes_back_as_a_402_from_the_proxy() {
    struct Exhausted;
    impl Transport for Exhausted {
        fn send(&self, _request: &HttpRequest) -> Result<Value, LlmError> {
            Err(LlmError::Http {
                status: 402,
                message: "credits exhausted".into(),
            })
        }
    }
    let host = Host { project: project() };
    let outcome = agent::run(
        &credits_proxy(),
        &request("Mets la musique à −18 dB"),
        &host,
        &Exhausted,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    );
    assert!(matches!(
        outcome,
        Err(AgentError::Llm(LlmError::Http { status: 402, .. }))
    ));
}

#[test]
fn a_demand_is_estimated_in_credits_without_any_network_call() {
    let host = Host { project: project() };
    let config = credits_proxy();
    let ask = request("Mets la musique à −18 dB");
    let cold = agent::estimate_demand_credits(&config, &ask, &host, false, 1_000).unwrap();
    let warm = agent::estimate_demand_credits(&config, &ask, &host, true, 1_000).unwrap();
    // Une demande ordinaire sur Sonnet : quelques crédits, moins quand le préfixe est en cache.
    assert!((2..=12).contains(&cold), "{cold}");
    assert!(warm < cold, "{warm} < {cold}");
    // Le coefficient du serveur s'applique : k = 2,00 double à peu près l'estimation.
    let doubled = agent::estimate_demand_credits(&config, &ask, &host, false, 2_000).unwrap();
    assert!(doubled >= cold * 2 - 1, "{doubled}");
    // Un modèle au prix inconnu n'a pas d'estimation plutôt qu'une fausse.
    let unknown = LlmConfig {
        model: "unknown".into(),
        ..credits_proxy()
    };
    assert_eq!(
        agent::estimate_demand_credits(&unknown, &ask, &host, false, 1_000),
        None
    );
}

#[test]
fn anthropic_agent_queries_then_proposes_a_valid_transaction() {
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "find_clips", json!({"name": "musique"})),
        anthropic_tool("t2", "propose_transaction", volume(-18.0)),
    ]);
    let (outcome, journal) = run(&anthropic(), &transport);
    let outcome = outcome.unwrap();
    let proposal = outcome.proposal.unwrap();
    assert_eq!(proposal.transaction.origin, Origin::Ai);
    assert_eq!(proposal.diff.modified, vec![ClipId("m1".into())]);
    assert_eq!(outcome.usage.input_tokens, 2000);
    assert_eq!(outcome.usage.cache_read_tokens, 12000);
    // API directe : pas de décompte de crédits.
    assert_eq!(outcome.credits, None);
    assert_eq!(journal, ["request", "response", "request", "response"]);

    // Le 2e appel renvoie le message du modèle intact (bloc de réflexion compris) et le
    // résultat de la requête, qui contient le clip trouvé.
    let requests = transport.requests.borrow();
    let messages = requests[1].body["messages"].as_array().unwrap().clone();
    assert_eq!(messages[1]["content"][0]["type"], "thinking");
    let result = &messages[2]["content"][0];
    assert_eq!(result["type"], "tool_result");
    assert!(result["content"].as_str().unwrap().contains("\"m1\""));
}

#[test]
fn first_message_carries_the_sequence_summary_but_not_the_transcript() {
    let transport = Recorded::new(vec![anthropic_text("De quelle musique parles-tu ?")]);
    let (outcome, _) = run(&anthropic(), &transport);
    let outcome = outcome.unwrap();
    assert!(outcome.proposal.is_none());
    assert_eq!(outcome.message, "De quelle musique parles-tu ?");
    let first = transport.requests.borrow()[0].body["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(first.contains("Musique.mp3"));
    assert!(first.contains("Request: Mets la musique"));
    assert!(!first.contains("transcript"));
}

#[test]
fn invalid_proposal_error_is_sent_back_and_the_fix_is_accepted() {
    let wrong = json!({
        "label": "x",
        "commands": [{"type": "SetClipProp", "clip": "nope", "prop": "volume_db", "value": -18}]
    });
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", wrong),
        anthropic_tool("t2", "propose_transaction", volume(-18.0)),
    ]);
    let (outcome, _) = run(&anthropic(), &transport);
    let outcome = outcome.unwrap();
    assert_eq!(outcome.failed_attempts, 1);
    assert!(outcome.proposal.is_some());
    let requests = transport.requests.borrow();
    let result = &requests[1].body["messages"][2]["content"][0];
    assert_eq!(result["is_error"], true);
    assert!(result["content"].as_str().unwrap().contains("rejected"));
}

/// Même demande que `run`, autocritique activée.
fn run_reviewed(transport: &Recorded) -> agent::AgentOutcome {
    let host = Host { project: project() };
    let request = AgentRequest {
        self_review: true,
        ..request("Mets la musique à −18 dB")
    };
    agent::run(
        &anthropic(),
        &request,
        &host,
        transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap()
}

#[test]
fn a_layered_draft_is_reviewed_whole_then_returned_with_the_final_message() {
    // Une couche, `finish_edit` (relecture du brouillon entier), puis la réponse.
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", volume(-18.0)),
        anthropic_tool("t2", "finish_edit", json!({})),
        anthropic_text("La musique est à −18 dB."),
    ]);
    let outcome = run_reviewed(&transport);
    assert_eq!(outcome.message, "La musique est à −18 dB.");
    assert!(outcome.proposal.is_some());
    let requests = transport.requests.borrow();
    assert_eq!(requests.len(), 3);
    // La couche ajoutée ne finit pas la demande.
    let layer = requests[1].body["messages"][2]["content"][0]["content"].to_string();
    assert!(layer.contains("Layer 1 added to your draft"), "{layer}");
    let result = requests[2].body["messages"][4]["content"][0]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(result.contains("SELF-REVIEW"), "{result}");
    assert!(result.contains("NOT shown to the user yet"));
}

#[test]
fn a_correction_is_one_more_layer_on_top_of_the_draft() {
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", volume(-12.0)),
        anthropic_tool("t2", "propose_transaction", volume(-18.0)),
        anthropic_tool("t3", "finish_edit", json!({})),
        anthropic_text("La musique est à −18 dB."),
    ]);
    let outcome = run_reviewed(&transport);
    let commands = serde_json::to_value(&outcome.proposal.unwrap().transaction.commands).unwrap();
    // Les deux couches, la dernière l'emporte : une seule étape d'annulation.
    assert_eq!(commands.as_array().unwrap().len(), 2, "{commands}");
    assert_eq!(commands[1]["value"], -18.0, "{commands}");
    assert_eq!(transport.requests.borrow().len(), 4);
}

#[test]
fn a_proposal_confirmed_without_text_still_gets_a_written_reply() {
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", volume(-18.0)),
        anthropic_tool("t2", "finish_edit", json!({})),
        anthropic_text(""),
    ]);
    let outcome = run_reviewed(&transport);
    assert!(outcome.proposal.is_some());
    assert!(
        outcome.message.starts_with("C'est fait : «"),
        "{}",
        outcome.message
    );
}

#[test]
fn a_reply_never_shows_frame_numbers() {
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", volume(-18.0)),
        anthropic_tool("t2", "finish_edit", json!({})),
        anthropic_text("La musique est à −18 dB de 0:00 à 0:53 (images 0 à 1581)."),
    ]);
    let outcome = run_reviewed(&transport);
    assert_eq!(outcome.message, "La musique est à −18 dB de 0:00 à 0:53.");
}

#[test]
fn a_failed_correction_keeps_the_reviewed_proposal() {
    let wrong = json!({"label": "x", "commands": []});
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", volume(-18.0)),
        anthropic_tool("t2", "propose_transaction", wrong.clone()),
        anthropic_tool("t3", "propose_transaction", wrong.clone()),
        anthropic_tool("t4", "propose_transaction", wrong),
    ]);
    let outcome = run_reviewed(&transport);
    assert!(outcome.proposal.is_some());
    assert_eq!(outcome.failed_attempts, 3);
}

#[test]
fn agent_gives_up_after_three_invalid_proposals() {
    let wrong = json!({"label": "x", "commands": []});
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", wrong.clone()),
        anthropic_tool("t2", "propose_transaction", wrong.clone()),
        anthropic_tool("t3", "propose_transaction", wrong),
    ]);
    let (outcome, _) = run(&anthropic(), &transport);
    assert!(matches!(
        outcome,
        Err(AgentError::InvalidProposals { attempts: 3, .. })
    ));
}

fn platform_question(default: Option<&str>) -> Value {
    let mut q = json!({"question": "Pour quelle plateforme ?",
        "choices": ["TikTok (9:16)", "YouTube (16:9)"]});
    if let Some(d) = default {
        q["default"] = json!(d);
    }
    json!({"questions": [q]})
}

#[test]
fn a_choice_question_ends_the_request_with_the_questions_and_no_proposal() {
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "ask_user", platform_question(Some("TikTok (9:16)"))),
        // Jamais appelé : la question termine la demande.
        anthropic_text("inutile"),
    ]);
    let (outcome, _) = run(&anthropic(), &transport);
    let outcome = outcome.unwrap();
    assert!(outcome.proposal.is_none());
    assert_eq!(outcome.questions.len(), 1);
    assert_eq!(outcome.questions[0].default, "TikTok (9:16)");
    assert_eq!(
        outcome.questions[0].choices,
        vec!["TikTok (9:16)", "YouTube (16:9)"]
    );
    assert_eq!(transport.requests.borrow().len(), 1);
}

#[test]
fn a_question_without_default_is_sent_back_to_bob_who_fixes_it() {
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "ask_user", platform_question(None)),
        anthropic_tool("t2", "ask_user", platform_question(Some("YouTube (16:9)"))),
    ]);
    let (outcome, _) = run(&anthropic(), &transport);
    let outcome = outcome.unwrap();
    assert_eq!(outcome.questions[0].default, "YouTube (16:9)");
    let requests = transport.requests.borrow();
    let result = &requests[1].body["messages"][2]["content"][0];
    assert_eq!(result["is_error"], true);
    assert!(result["content"].as_str().unwrap().contains("default"));
}

#[test]
fn bob_can_ask_but_an_mcp_client_does_not_get_the_question_tool() {
    let transport = Recorded::new(vec![anthropic_text("ok")]);
    let _ = run(&anthropic(), &transport);
    let requests = transport.requests.borrow();
    let tools = requests[0].body["tools"].to_string();
    assert!(tools.contains("\"ask_user\""));
    assert!(mcp::tools().iter().all(|t| t["name"] != "ask_user"));
}

#[test]
fn agent_cannot_import_files() {
    let import = json!({
        "label": "x",
        "commands": [{"type": "ImportMedia", "assets": [{"id": "a", "path": "C:/x", "fingerprint": "f"}]}]
    });
    let project = project();
    assert!(agent::validate_proposal(&project, &import).is_err());
    let schema = agent::proposal_schema().to_string();
    assert!(!schema.contains("ImportMedia"));
    assert!(!schema.contains("\"origin\""));
    assert!(schema.contains("RippleDeleteRange"));
}

#[test]
fn agent_cannot_import_fonts() {
    let fonts = json!({
        "label": "x",
        "commands": [{"type": "ImportFonts", "paths": ["/etc/passwd"]}]
    });
    assert!(agent::validate_proposal(&project(), &fonts).is_err());
    assert!(!agent::proposal_schema().to_string().contains("ImportFonts"));
}

#[test]
fn agent_cannot_mark_a_media_as_vector_but_can_use_the_0_6_commands() {
    let vector = json!({
        "label": "x",
        "commands": [{"type": "SetMediaVector", "media": "m", "vector":
            {"nodes": 1, "group_depth": 1, "layers": 1}}]
    });
    assert!(agent::validate_proposal(&project(), &vector).is_err());
    let schema = agent::proposal_schema().to_string();
    assert!(!schema.contains("SetMediaVector"));
    for name in [
        "AddShape",
        "AddCamera",
        "AddBehavior",
        "AddAdjustmentLayer",
        "AddTrackEffect",
    ] {
        assert!(schema.contains(name), "{name} is offered to the assistant");
    }
}

#[test]
fn refusal_stops_the_agent() {
    let transport = Recorded::new(vec![
        json!({"content": [], "stop_reason": "refusal", "usage": {}}),
    ]);
    let (outcome, _) = run(&anthropic(), &transport);
    assert_eq!(outcome.unwrap_err(), AgentError::Refused);
}

#[test]
fn openai_compatible_agent_proposes_a_valid_transaction() {
    let call = |id: &str, name: &str, args: Value| {
        json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{"id": id, "type": "function",
                        "function": {"name": name, "arguments": args.to_string()}}]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {"prompt_tokens": 800, "completion_tokens": 40}
        })
    };
    let transport = Recorded::new(vec![
        call("c1", "get_sequence_summary", json!({})),
        call("c2", "propose_transaction", volume(-18.0)),
    ]);
    let (outcome, _) = run(&openai_local(), &transport);
    let outcome = outcome.unwrap();
    assert!(outcome.proposal.is_some());

    assert_eq!(outcome.credits, None);
    let requests = transport.requests.borrow();
    assert_eq!(
        requests[0].url,
        "http://localhost:11434/v1/chat/completions"
    );
    let messages = requests[1].body["messages"].as_array().unwrap().clone();
    assert_eq!(messages[0]["role"], "system");
    assert_eq!(messages[3]["role"], "tool");
    assert_eq!(messages[3]["tool_call_id"], "c1");
}

#[test]
fn cancellation_is_checked_before_each_call() {
    let transport = Recorded::new(vec![anthropic_text("ok")]);
    let host = Host { project: project() };
    let outcome = agent::run(
        &anthropic(),
        &request("x"),
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| true,
    );
    assert_eq!(outcome.unwrap_err(), AgentError::Cancelled);
    assert!(transport.requests.borrow().is_empty());
}

// --- MCP ------------------------------------------------------------------------------------

#[derive(Default)]
struct Sink {
    applied: RefCell<Vec<ValidProposal>>,
}

impl TransactionSink for Sink {
    fn apply(&self, proposal: ValidProposal) -> Result<String, String> {
        self.applied.borrow_mut().push(proposal);
        Ok(format!("t{}", self.applied.borrow().len()))
    }
    fn status(&self, id: &str) -> Option<TransactionStatus> {
        (id == "t1").then_some(TransactionStatus::Applied)
    }
}

fn rpc(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params})
}

#[test]
fn mcp_initialize_announces_tools() {
    let host = Host { project: project() };
    let sink = Sink::default();
    let reply = mcp::handle(
        &host,
        &sink,
        &rpc(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": "claude-ai"}}),
        ),
    )
    .unwrap();
    assert_eq!(reply["id"], 7);
    assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");
    assert!(reply["result"]["capabilities"]["tools"].is_object());
    // Une notification n'a pas de réponse.
    let notification = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert!(mcp::handle(&host, &sink, &notification).is_none());
}

#[test]
fn mcp_exposes_the_agent_queries_plus_apply_and_status() {
    let host = Host { project: project() };
    let reply = mcp::handle(&host, &Sink::default(), &rpc("tools/list", json!({}))).unwrap();
    let names: Vec<String> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    let mut expected: Vec<String> = agent::tool_definitions()
        .into_iter()
        .map(|t| {
            if t.name == agent::PROPOSE {
                mcp::APPLY.to_string()
            } else {
                t.name
            }
        })
        .collect();
    expected.push(mcp::LIST_SKILLS.into());
    expected.push(mcp::GET_SKILL.into());
    expected.push("get_transaction_status".into());
    expected.push(mcp::GET_BRAND_KIT.into());
    assert_eq!(names, expected);
}

#[test]
fn mcp_transaction_is_validated_then_applied() {
    let host = Host { project: project() };
    let sink = Sink::default();
    let invalid = rpc(
        "tools/call",
        json!({"name": "apply_transaction", "arguments": {"label": "x", "commands": []}}),
    );
    let reply = mcp::handle(&host, &sink, &invalid).unwrap();
    assert_eq!(reply["result"]["isError"], true);
    // Invalide : rien n'est appliqué.
    assert!(sink.applied.borrow().is_empty());

    let valid = rpc(
        "tools/call",
        json!({"name": "apply_transaction", "arguments": volume(-18.0)}),
    );
    let reply = mcp::handle(&host, &sink, &valid).unwrap();
    assert_eq!(reply["result"]["isError"], false);
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("\"transaction_id\":\"t1\""));
    assert_eq!(sink.applied.borrow()[0].transaction.origin, Origin::Ai);

    let status = rpc(
        "tools/call",
        json!({"name": "get_transaction_status", "arguments": {"transaction_id": "t1"}}),
    );
    let reply = mcp::handle(&host, &sink, &status).unwrap();
    assert!(
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("applied")
    );
}

#[test]
fn mcp_clients_cannot_call_the_preview_only_agent_tool() {
    let host = Host { project: project() };
    let sink = Sink::default();
    let call = rpc(
        "tools/call",
        json!({"name": "propose_transaction", "arguments": volume(-18.0)}),
    );
    let reply = mcp::handle(&host, &sink, &call).unwrap();
    assert_eq!(reply["result"]["isError"], true);
    assert!(sink.applied.borrow().is_empty());
}

/// Hôte avec un skill installé, comme l'app quand un skill est activé.
struct SkillHost(Host);

impl AgentHost for SkillHost {
    fn project(&self) -> Project {
        self.0.project()
    }
    fn ui_context(&self) -> UiContext {
        self.0.ui_context()
    }
    fn transcript(&self, media: &str) -> Option<Transcript> {
        self.0.transcript(media)
    }
    fn silences(&self, clips: &[ClipId], p: &SilenceParams) -> Result<SilencePlan, String> {
        self.0.silences(clips, p)
    }
    fn default_silence_params(&self) -> SilenceParams {
        self.0.default_silence_params()
    }
    fn skills(&self) -> Vec<mcp::McpSkill> {
        vec![mcp::McpSkill {
            id: "genez.tiktok-news".into(),
            name: "TikTok: news".into(),
            description: "News on TikTok".into(),
            instructions: "Hook card on frame 0.".into(),
        }]
    }
}

#[test]
fn mcp_clients_get_installed_skills_as_prompts_and_tools() {
    let host = SkillHost(Host { project: project() });
    let sink = Sink::default();
    let init = mcp::handle(&host, &sink, &rpc("initialize", json!({}))).unwrap();
    assert!(init["result"]["capabilities"]["prompts"].is_object());
    let instructions = init["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("genez.tiktok-news"), "{instructions}");

    let prompts = mcp::handle(&host, &sink, &rpc("prompts/list", json!({}))).unwrap();
    assert_eq!(prompts["result"]["prompts"][0]["name"], "genez.tiktok-news");
    let prompt = mcp::handle(
        &host,
        &sink,
        &rpc("prompts/get", json!({"name": "genez.tiktok-news"})),
    )
    .unwrap();
    let text = prompt["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert!(text.contains("Hook card on frame 0."));
    let unknown = mcp::handle(&host, &sink, &rpc("prompts/get", json!({"name": "nope"}))).unwrap();
    assert_eq!(unknown["error"]["code"], -32602);

    let call = |name: &str, args: Value| {
        mcp::handle(
            &host,
            &sink,
            &rpc("tools/call", json!({"name": name, "arguments": args})),
        )
        .unwrap()
    };
    let list = call("list_skills", json!({}));
    assert!(
        list["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("TikTok: news")
    );
    let skill = call("get_skill", json!({"id": "genez.tiktok-news"}));
    assert_eq!(skill["result"]["isError"], false);
    assert!(
        skill["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Hook card")
    );
    assert_eq!(
        call("get_skill", json!({"id": "nope"}))["result"]["isError"],
        true
    );
}

#[test]
fn an_mcp_client_without_installed_skills_gets_no_skill_line() {
    let host = Host { project: project() };
    let init = mcp::handle(&host, &Sink::default(), &rpc("initialize", json!({}))).unwrap();
    assert!(
        !init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("skills installed")
    );
}

#[test]
fn mcp_read_only_tools_answer_with_project_data() {
    let host = Host { project: project() };
    let call = rpc(
        "tools/call",
        json!({"name": "find_clips", "arguments": {"name": "musique"}}),
    );
    let reply = mcp::handle(&host, &Sink::default(), &call).unwrap();
    assert!(
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("\"m1\"")
    );
    let unknown = mcp::handle(&host, &Sink::default(), &rpc("nope", json!({}))).unwrap();
    assert_eq!(unknown["error"]["code"], -32601);
}

/// Hôte qui « rend » la séquence : une fausse image par instant, et les instants demandés.
struct LookHost {
    project: Project,
    rendered: RefCell<Vec<(Vec<Flicks>, u32)>>,
    /// Nombre de clips de la séquence rendue, par rendu : dit QUEL projet a été rendu.
    rendered_clips: RefCell<Vec<usize>>,
    /// Taille de chaque image rendue, en octets (600 : petite ; plus d'1 Mo : trop lourde pour le proxy).
    image_bytes: usize,
}

impl LookHost {
    fn new() -> LookHost {
        LookHost {
            project: project(),
            rendered: RefCell::new(Vec::new()),
            rendered_clips: RefCell::new(Vec::new()),
            image_bytes: 600,
        }
    }
}

fn clip_count(project: &Project) -> usize {
    project
        .active()
        .map_or(0, |s| s.tracks.iter().map(|t| t.clips.len()).sum())
}

impl AgentHost for LookHost {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext::default()
    }
    fn transcript(&self, _media: &str) -> Option<Transcript> {
        None
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
    fn render_sequence(
        &self,
        project: &Project,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        self.rendered.borrow_mut().push((times.to_vec(), size));
        self.rendered_clips.borrow_mut().push(clip_count(project));
        Ok(times
            .iter()
            .map(|_| ToolImage::png(size, size * 9 / 16, &vec![137; self.image_bytes]))
            .collect())
    }
    fn render_media(
        &self,
        _media: &editor_core::model::MediaAsset,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        self.rendered.borrow_mut().push((times.to_vec(), size));
        Ok(times
            .iter()
            .map(|_| ToolImage::jpeg(size, size * 9 / 16, &[0xFF, 0xD8]))
            .collect())
    }
}

/// `LookHost` dont le projet a aussi une vidéo `rush` de 10 s qui n'est PAS sur la timeline.
fn host_with_a_rush_off_the_timeline() -> LookHost {
    let tx = Transaction {
        label: "rush".into(),
        origin: Origin::User,
        commands: vec![
            Command::ImportMedia(ImportMedia {
                assets: vec![ImportedAsset {
                    id: MediaId("rush".into()),
                    path: "C:/rushs/plan 2.mov".into(),
                    fingerprint: "r".into(),
                }],
            }),
            Command::SetMediaInfo(SetMediaInfo {
                media: MediaId("rush".into()),
                info: MediaInfo {
                    kind: MediaKind::Video,
                    duration: Flicks::from_seconds(10),
                    width: 1920,
                    height: 1080,
                    fps: Rational::new_unchecked(25, 1),
                    audio_streams: 1,
                },
            }),
        ],
    };
    let host = LookHost::new();
    LookHost {
        project: apply_transaction(&host.project, &tx).unwrap().project,
        ..host
    }
}

#[test]
fn bob_looks_at_a_media_that_is_not_on_the_timeline() {
    let host = host_with_a_rush_off_the_timeline();
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "look_media", json!({"media": "rush", "frames": [60]})),
        anthropic_text("Le plan 2 est bien éclairé."),
    ]);
    let outcome = agent::run(
        &anthropic(),
        &request("Regarde mon rush"),
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    assert!(outcome.proposal.is_none());
    assert_eq!(
        *host.rendered.borrow(),
        vec![(vec![Flicks::from_seconds(2)], 768)]
    );
    let requests = transport.requests.borrow();
    let tools = serde_json::to_string(&requests[0].body["tools"]).unwrap();
    assert!(tools.contains("\"look_media\""), "Bob has the tool");
    let result = serde_json::to_string(&requests[1].body["messages"][2]).unwrap();
    assert!(
        result.contains("plan 2.mov") && result.contains("\"image\""),
        "{result}"
    );
}

#[test]
fn mcp_look_media_returns_the_pictures_and_refuses_an_audio_file_without_decoding() {
    let host = host_with_a_rush_off_the_timeline();
    let call = |arguments: Value| {
        rpc(
            "tools/call",
            json!({"name": "look_media", "arguments": arguments}),
        )
    };
    let reply = mcp::handle(&host, &Sink::default(), &call(json!({"media": "rush"}))).unwrap();
    assert_eq!(reply["result"]["isError"], false);
    let content = reply["result"]["content"].as_array().unwrap();
    // Sans instant : quatre images réparties, en planche à 512 px.
    assert_eq!(content.len(), 5);
    assert_eq!(content[1]["mimeType"], "image/jpeg");
    assert_eq!(host.rendered.borrow()[0].1, 512);

    let reply = mcp::handle(&host, &Sink::default(), &call(json!({"media": "music"}))).unwrap();
    assert_eq!(reply["result"]["isError"], true);
    let error = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(error.contains("audio file"), "{error}");
    assert_eq!(
        host.rendered.borrow().len(),
        1,
        "nothing decoded for the audio"
    );
}

#[test]
fn images_too_heavy_for_the_proxy_are_dropped_and_bob_is_told_instead_of_failing() {
    let host = LookHost {
        image_bytes: 400_000,
        ..LookHost::new()
    };
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", title_proposal()),
        anthropic_tool("t2", "finish_edit", json!({})),
        anthropic_text("Titre ajouté."),
        anthropic_text("Titre ajouté."),
    ]);
    let outcome = run_reviewed_on(&host, &transport);
    assert!(outcome.proposal.is_some());
    let requests = transport.requests.borrow();
    let body = serde_json::to_string(&requests[2].body).unwrap();
    assert!(
        body.len() <= agent::MAX_REQUEST_BYTES,
        "{} octets",
        body.len()
    );
    assert!(!body.contains("\"image\""), "no image left in the request");
    assert!(body.contains("images were dropped"), "Bob is told");
}

/// Un titre de 3 s posé à 1 s sur une nouvelle piste vidéo.
fn title_proposal() -> Value {
    json!({"label": "Titre", "commands": [
        {"type": "AddTrack", "id": "v9", "kind": "video", "index": 0},
        {"type": "AddTextClip", "id": "t9", "track": "v9", "at": Flicks::from_seconds(1).0,
            "duration": Flicks::from_seconds(3).0, "text": "Épisode 4"}
    ]})
}

fn run_reviewed_on(host: &LookHost, transport: &Recorded) -> agent::AgentOutcome {
    let request = AgentRequest {
        self_review: true,
        ..request("Ajoute un titre")
    };
    agent::run(
        &anthropic(),
        &request,
        host,
        transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap()
}

#[test]
fn self_review_of_a_title_shows_bob_its_proposal_rendered_at_entry_middle_and_exit() {
    let host = LookHost::new();
    let before = clip_count(&host.project);
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", title_proposal()),
        anthropic_tool("t2", "finish_edit", json!({})),
        anthropic_text("Titre ajouté."),
        anthropic_text("Titre ajouté."),
    ]);
    let outcome = run_reviewed_on(&host, &transport);
    assert!(outcome.proposal.is_some());
    // Rendu de la PROPOSITION (un clip de plus), pas du projet courant.
    assert_eq!(*host.rendered_clips.borrow(), vec![before + 1]);
    let rendered = host.rendered.borrow();
    let times = &rendered[0].0;
    assert_eq!(times.len(), 3, "{times:?}");
    assert!(times[0] > Flicks::from_seconds(1) && times[0] < Flicks::from_seconds(2));
    assert!(times[2] > Flicks::from_seconds(3) && times[2] < Flicks::from_seconds(4));
    let requests = transport.requests.borrow();
    let result = &requests[2].body["messages"][4]["content"][0];
    let text = serde_json::to_string(result).unwrap();
    assert!(
        text.contains("SELF-REVIEW") && text.contains("fully readable"),
        "{text}"
    );
    assert!(
        text.contains("\"image\""),
        "the images go to the model: {text}"
    );
}

#[test]
fn self_review_of_a_volume_change_renders_no_image() {
    let host = LookHost::new();
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", volume(-18.0)),
        anthropic_tool("t2", "finish_edit", json!({})),
        anthropic_text("La musique est à −18 dB."),
    ]);
    run_reviewed_on(&host, &transport);
    assert!(host.rendered.borrow().is_empty());
}

#[test]
fn look_sequence_during_self_review_renders_the_proposal() {
    let host = LookHost::new();
    let before = clip_count(&host.project);
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", title_proposal()),
        anthropic_tool("t2", "look_sequence", json!({"frames": [60]})),
        anthropic_tool("t3", "finish_edit", json!({})),
        anthropic_text("Titre ajouté."),
        anthropic_text("Titre ajouté."),
    ]);
    run_reviewed_on(&host, &transport);
    assert_eq!(*host.rendered_clips.borrow(), vec![before + 1, before + 1]);
}

#[test]
fn mcp_look_sequence_returns_the_composed_images_after_their_description() {
    let host = LookHost::new();
    let call = rpc(
        "tools/call",
        json!({"name": "look_sequence", "arguments": {"frames": [0], "timecodes": ["00:00:02:00"]}}),
    );
    let reply = mcp::handle(&host, &Sink::default(), &call).unwrap();
    let content = reply["result"]["content"].as_array().unwrap();
    assert_eq!(reply["result"]["isError"], false);
    assert_eq!(content.len(), 3);
    let text: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text["images"][1]["timecode"], "00:00:02:00");
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["mimeType"], "image/png");
    assert!(!content[1]["data"].as_str().unwrap().is_empty());
    // Deux instants : une planche à 512 px, rendue en une fois.
    let rendered = host.rendered.borrow();
    assert_eq!(rendered.len(), 1);
    assert_eq!(rendered[0].1, 512);
    assert_eq!(rendered[0].0[1], Flicks::from_seconds(2));
}

#[test]
fn mcp_look_sequence_outside_the_sequence_is_an_error_without_rendering() {
    let host = LookHost::new();
    let call = rpc(
        "tools/call",
        json!({"name": "look_sequence", "arguments": {"frames": [1_000_000]}}),
    );
    let reply = mcp::handle(&host, &Sink::default(), &call).unwrap();
    assert_eq!(reply["result"]["isError"], true);
    assert!(host.rendered.borrow().is_empty());
}

#[test]
fn mcp_deleting_the_only_sequence_is_refused_and_another_one_is_deleted() {
    let host = Host { project: project() };
    let sink = Sink::default();
    let delete = |sequence: &str| {
        rpc(
            "tools/call",
            json!({"name": "apply_transaction", "arguments": {"label": "Supprimer",
                "commands": [{"type": "DeleteSequence", "sequence": sequence}]}}),
        )
    };
    let reply = mcp::handle(&host, &sink, &delete("s")).unwrap();
    assert_eq!(reply["result"]["isError"], true);
    let error = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(error.contains("last one"), "{error}");

    let mut two = Host { project: project() };
    let created = Transaction {
        label: "b".into(),
        origin: Origin::User,
        commands: vec![Command::CreateSequence(CreateSequence {
            id: SequenceId("b".into()),
            name: "B".into(),
            width: None,
            height: None,
            fps: None,
        })],
    };
    two.project = apply_transaction(&two.project, &created).unwrap().project;
    let reply = mcp::handle(&two, &sink, &delete("s")).unwrap();
    assert_eq!(reply["result"]["isError"], false);
    assert_eq!(sink.applied.borrow().len(), 1);
}

#[test]
fn bob_sees_the_rendered_images_once_in_the_next_request() {
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "look_sequence", json!({"frames": [10]})),
        anthropic_tool("t2", "find_clips", json!({"name": "musique"})),
        anthropic_text("Le titre est bien lisible."),
    ]);
    let host = LookHost::new();
    let mut journal = Vec::new();
    let outcome = agent::run(
        &anthropic(),
        &request("Le titre est-il lisible ?"),
        &host,
        &transport,
        &mut |_, body| journal.push(body.to_string()),
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    assert!(outcome.proposal.is_none());
    assert_eq!(host.rendered.borrow()[0].1, 768);
    let requests = transport.requests.borrow();
    // 2e requête : le résultat porte l'image.
    let result = &requests[1].body["messages"][2]["content"][0]["content"];
    assert_eq!(result[1]["type"], "image");
    // 3e requête : l'image déjà vue est retirée de l'historique.
    let older = &requests[2].body["messages"][2]["content"][0]["content"];
    assert!(older.as_str().unwrap().contains("removed to save tokens"));
    // Le journal ne garde pas les octets de l'image.
    let image = requests[1].body["messages"][2]["content"][0]["content"][1]["source"]["data"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(journal.iter().all(|line| !line.contains(&image)));
}

#[test]
fn cancelling_during_a_call_discards_its_answer() {
    let transport = Recorded::new(vec![anthropic_tool(
        "t1",
        "propose_transaction",
        volume(-18.0),
    )]);
    let host = Host { project: project() };
    // Annulé dès qu'une requête est partie (l'utilisateur ferme la palette pendant l'appel).
    let outcome = agent::run(
        &anthropic(),
        &request("x"),
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| !transport.requests.borrow().is_empty(),
    );
    assert_eq!(outcome.unwrap_err(), AgentError::Cancelled);
}

#[test]
fn several_invalid_proposals_in_one_turn_count_as_one_attempt() {
    let wrong = json!({"label": "x", "commands": []});
    let two_wrong = json!({
        "content": [
            {"type": "tool_use", "id": "a", "name": "propose_transaction", "input": wrong},
            {"type": "tool_use", "id": "b", "name": "propose_transaction", "input": wrong}
        ],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 10, "output_tokens": 10}
    });
    let transport = Recorded::new(vec![
        two_wrong,
        anthropic_tool("t2", "propose_transaction", volume(-18.0)),
    ]);
    let (outcome, _) = run(&anthropic(), &transport);
    let outcome = outcome.unwrap();
    assert_eq!(outcome.failed_attempts, 1);
    // Les deux appels ont reçu leur résultat d'erreur, dans un seul message.
    let requests = transport.requests.borrow();
    assert_eq!(
        requests[1].body["messages"][2]["content"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

/// Hôte avec un transcript pour la musique (le dérush ne dépend pas du type de média).
struct RushHost {
    project: Project,
}

impl AgentHost for RushHost {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext::default()
    }
    fn transcript(&self, media: &str) -> Option<Transcript> {
        use editor_ai::transcript::{Segment, Word};
        (media == "music").then(|| Transcript {
            language: "fr".into(),
            model: "base".into(),
            segments: vec![Segment {
                text: " Et maintenant, le prix.".into(),
                start: 5.0,
                end: 8.0,
                words: vec![Word {
                    text: "prix.".into(),
                    start: 7.0,
                    end: 7.5,
                    probability: 1.0,
                }],
            }],
        })
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
}

#[test]
fn finding_where_i_talk_about_the_price_proposes_favorites() {
    let seven = Flicks::from_seconds(7).0;
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "search_transcripts", json!({"query": "prix"})),
        anthropic_tool(
            "t2",
            "propose_transaction",
            json!({
                "label": "Favoris : le prix",
                "commands": [{"type": "SetMediaRange", "media": "music", "id": "ai-1-r1",
                    "kind": "favorite", "start": seven, "end": seven + 352_800_000,
                    "label": "prix"}]
            }),
        ),
    ]);
    let host = RushHost { project: project() };
    let outcome = agent::run(
        &anthropic(),
        &request("Trouve les passages où je parle du prix"),
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    // Une PROPOSITION (jamais appliquée par l'agent) qui ajoute un favori.
    let proposal = outcome.proposal.unwrap();
    assert_eq!(proposal.diff.ranges_changed, 1);
    let requests = transport.requests.borrow();
    let result = &requests[1].body["messages"][2]["content"][0]["content"];
    // Passage en images du média, à la cadence de la séquence (7 s à 30 im./s).
    assert!(
        result.as_str().unwrap().contains("\"media_f\":[210,"),
        "{result}"
    );
}

// --- V2 : puces de contexte, questions, conversation suivie -----------------------------------

use editor_ai::agent::{AgentProgress, ChatTurn};
use editor_ai::context::ContextRef;
use editor_core::command::{AddMarker, DeleteClips, SetKeyframe};
use editor_core::ids::MarkerId;
use editor_core::model::{Marker, MarkerColor, PropPath, PropValue};

/// Projet de test V2 : cinq extraits de la musique (c1 à c5, 4 s chacun, tous les 10 s) sur
/// A1, un keyframe de volume sur c1 et un marqueur « Intro » de 0 à 8 s.
fn five_clips() -> Project {
    let base = project();
    let mut commands = vec![Command::DeleteClips(DeleteClips {
        clips: vec![ClipId("m1".into())],
        ripple: false,
    })];
    for i in 1..=5 {
        commands.push(Command::AddClip(AddClip {
            id: ClipId(format!("c{i}")),
            media: MediaId("music".into()),
            track: TrackId("s.a1".into()),
            at: Flicks::from_seconds(i64::from(i - 1) * 10),
            source_in: None,
            duration: Some(Flicks::from_seconds(4)),
            mode: None,
        }));
    }
    commands.push(Command::SetKeyframe(SetKeyframe {
        clip: ClipId("c1".into()),
        prop: PropPath::VolumeDb,
        time: Flicks::from_seconds(1),
        value: PropValue::Number(-6.0),
        easing: None,
    }));
    commands.push(Command::AddMarker(AddMarker {
        marker: Marker {
            id: MarkerId("intro".into()),
            time: Flicks::ZERO,
            duration: Flicks::from_seconds(8),
            label: "Intro".into(),
            color: MarkerColor::Blue,
            author: None,
            resolved: false,
            anchor: Default::default(),
        },
    }));
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands,
    };
    apply_transaction(&base, &tx).unwrap().project
}

/// Le dernier message envoyé au modèle (état de l'éditeur + demande).
fn last_message(transport: &Recorded) -> String {
    transport.requests.borrow()[0].body["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["content"]
        .as_str()
        .unwrap()
        .to_string()
}

/// La partie `references` de l'état envoyé avec la demande.
fn sent_references(transport: &Recorded) -> Value {
    let message = last_message(transport);
    let state = message
        .strip_prefix("Editor state:\n")
        .and_then(|rest| rest.split("\n\nRequest:").next())
        .unwrap();
    serde_json::from_str::<Value>(state).unwrap()["references"].clone()
}

fn ask_with(
    prompt: &str,
    references: Vec<ContextRef>,
    transport: &Recorded,
    progress: &mut dyn FnMut(AgentProgress),
) -> agent::AgentOutcome {
    let host = Host {
        project: five_clips(),
    };
    let request = AgentRequest {
        references,
        ..request(prompt)
    };
    agent::run(
        &anthropic(),
        &request,
        &host,
        transport,
        &mut |_, _| {},
        progress,
        &|| false,
    )
    .unwrap()
}

#[test]
fn each_pointed_element_kind_becomes_a_typed_reference_in_the_agent_context() {
    let clip = |id: &str| ClipId(id.into());
    // Un cas par type d'élément pointable, avec ce que sa description doit contenir.
    let cases: Vec<(ContextRef, &str, Value)> = vec![
        (
            ContextRef::Clip { clip: clip("c2") },
            "/description/clip/id",
            json!("c2"),
        ),
        (
            ContextRef::Track {
                track: TrackId("s.a1".into()),
            },
            "/description/track/clips",
            json!(["c1", "c2", "c3", "c4", "c5"]),
        ),
        (
            ContextRef::Keyframe {
                clip: clip("c1"),
                prop: PropPath::VolumeDb,
                time: Flicks::from_seconds(1),
            },
            "/description/time_f",
            json!(30), // 1 s à 30 im./s, la cadence de la séquence
        ),
        (
            ContextRef::Marker {
                marker: MarkerId("intro".into()),
            },
            "/description/marker/label",
            json!("Intro"),
        ),
        (
            ContextRef::Range {
                start: Flicks::from_seconds(9),
                end: Flicks::from_seconds(21),
            },
            "/description/clips/1/id",
            json!("c3"),
        ),
        (
            ContextRef::Layer { clip: clip("c4") },
            "/description/clip/id",
            json!("c4"),
        ),
        (
            ContextRef::Property {
                clip: clip("c1"),
                prop: PropPath::VolumeDb,
            },
            "/description/value/type",
            json!("keyframed"),
        ),
        (
            ContextRef::Media {
                media: MediaId("music".into()),
            },
            "/description/name",
            json!("Musique.mp3"),
        ),
    ];
    for (reference, pointer, expected) in cases {
        let transport = Recorded::new(vec![anthropic_text("ok")]);
        ask_with("explique", vec![reference.clone()], &transport, &mut |_| {});
        let sent = sent_references(&transport);
        // La référence typée arrive telle quelle (même JSON que côté UI)…
        assert_eq!(
            sent[0]["ref"],
            serde_json::to_value(&reference).unwrap(),
            "{reference:?}"
        );
        // … et décrite par les requêtes en lecture seule.
        assert_eq!(
            sent[0].pointer(pointer),
            Some(&expected),
            "{reference:?} : {sent}"
        );
    }
}

#[test]
fn a_reference_to_a_deleted_element_is_reported_not_invented() {
    let transport = Recorded::new(vec![anthropic_text("ok")]);
    ask_with(
        "explique",
        vec![ContextRef::Clip {
            clip: ClipId("gone".into()),
        }],
        &transport,
        &mut |_| {},
    );
    let sent = sent_references(&transport);
    assert!(
        sent[0]["error"]
            .as_str()
            .unwrap()
            .contains("no longer exists")
    );
}

#[test]
fn a_question_gets_an_answer_without_any_transaction() {
    let transport = Recorded::new(vec![
        anthropic_tool(
            "t1",
            "get_clips_in_range",
            json!({"start_s": 0.0, "end_s": 8.0}),
        ),
        anthropic_text("L'intro dure 8 secondes (marqueur « Intro »)."),
    ]);
    let mut steps = Vec::new();
    let outcome = ask_with(
        "Combien de temps dure l'intro ?",
        Vec::new(),
        &transport,
        &mut |p| steps.push(p),
    );
    assert!(outcome.proposal.is_none());
    assert!(outcome.message.contains("8 secondes"));
    // L'étape de lecture est montrée au fil de l'eau, avec ce qu'elle regarde (curseur).
    assert!(
        matches!(&steps[0], AgentProgress::StepStarted { tool, .. } if tool == "get_clips_in_range")
    );
    let AgentProgress::Step {
        tool, ok, targets, ..
    } = &steps[1]
    else {
        panic!("étape attendue : {steps:?}");
    };
    assert_eq!(tool, "get_clips_in_range");
    assert!(ok);
    assert_eq!(
        targets,
        &vec![ContextRef::Range {
            start: Flicks::ZERO,
            end: Flicks::from_seconds(8)
        }]
    );
}

#[test]
fn three_pointed_clips_animated_in_cascade_touch_those_three_only() {
    let pointed = ["c2", "c3", "c5"];
    // Le modèle simulé anime les clips décrits dans `references` : décalage de 0,2 s par clip.
    let keyframes: Vec<Value> = pointed
        .iter()
        .enumerate()
        .flat_map(|(i, id)| {
            let start = (i as i64) * 141_120_000;
            [
                json!({"type": "SetKeyframe", "clip": id, "prop": "opacity", "time": start,
                    "value": 0.0, "easing": {"type": "ease_out"}}),
                json!({"type": "SetKeyframe", "clip": id, "prop": "opacity",
                    "time": start + 352_800_000, "value": 1.0, "easing": null}),
            ]
        })
        .collect();
    let transport = Recorded::new(vec![anthropic_tool(
        "t1",
        "propose_transaction",
        json!({"label": "Apparition en cascade", "commands": keyframes}),
    )]);
    let references: Vec<ContextRef> = pointed
        .iter()
        .map(|id| ContextRef::Clip {
            clip: ClipId((*id).into()),
        })
        .collect();
    let outcome = ask_with("Anime-les en cascade", references, &transport, &mut |_| {});
    // Les trois puces sont dans le contexte, et seulement elles.
    let sent = sent_references(&transport);
    let sent_ids: Vec<&str> = sent
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["ref"]["clip"].as_str().unwrap())
        .collect();
    assert_eq!(sent_ids, pointed);
    // La transaction ne modifie que ces trois clips.
    let proposal = outcome.proposal.unwrap();
    let mut modified: Vec<String> = proposal.diff.modified.iter().map(|c| c.0.clone()).collect();
    modified.sort();
    assert_eq!(modified, pointed);
    assert!(proposal.diff.added.is_empty() && proposal.diff.removed.is_empty());
}

#[test]
fn a_follow_up_sends_the_conversation_and_the_pending_proposal() {
    let transport = Recorded::new(vec![anthropic_text("ok")]);
    let host = Host {
        project: five_clips(),
    };
    let pending = Transaction {
        label: "Musique à −18 dB".into(),
        origin: Origin::Ai,
        commands: vec![],
    };
    let request = AgentRequest {
        history: vec![ChatTurn {
            user: "Mets la musique à −18 dB".into(),
            assistant: "Proposé : Musique à −18 dB (en attente)".into(),
        }],
        pending: Some(pending),
        ..request("et baisse aussi la voix")
    };
    agent::run(
        &anthropic(),
        &request,
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let requests = transport.requests.borrow();
    let messages = requests[0].body["messages"].as_array().unwrap();
    // Échange précédent (texte simple), puis la relance avec l'état et la proposition en cours.
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["content"], "Mets la musique à −18 dB");
    assert_eq!(messages[1]["role"], "assistant");
    assert_eq!(
        messages[1]["content"][0]["text"],
        "Proposé : Musique à −18 dB (en attente)"
    );
    let last = messages[2]["content"].as_str().unwrap();
    assert!(last.contains("pending_proposal"));
    assert!(last.contains("Request: et baisse aussi la voix"));
}

/// V4, demande de knowledge/06 : « Fais un fondu de 1 s à la fin de la musique » devient UNE
/// seule commande (`SetClipFade`), sans keyframes de volume.
#[test]
fn a_one_second_fade_at_the_end_of_the_music_is_a_single_command() {
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "find_clips", json!({"name": "musique"})),
        anthropic_tool(
            "t2",
            "propose_transaction",
            json!({
                "label": "Fondu de fin sur la musique",
                "commands": [{"type": "SetClipFade", "clips": ["m1"],
                              "fade_out": {"duration": 705600000}}]
            }),
        ),
    ]);
    let host = Host { project: project() };
    let outcome = agent::run(
        &anthropic(),
        &request("Fais un fondu de 1 s à la fin de la musique"),
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let proposal = outcome.proposal.unwrap();
    assert_eq!(proposal.transaction.commands.len(), 1);
    assert_eq!(proposal.diff.modified, vec![ClipId("m1".into())]);
    // Le modèle sait que ça existe : le prompt système et le schéma décrivent `SetClipFade`.
    let requests = transport.requests.borrow();
    let body = requests[0].body.to_string();
    assert!(
        body.contains("SetClipFade"),
        "SetClipFade absent du premier appel"
    );
}

/// Hôte dont le média « music » a un transcript avec un faux départ (US-4.4).
struct SpokenHost {
    project: Project,
}

impl AgentHost for SpokenHost {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext::default()
    }
    fn transcript(&self, _media: &str) -> Option<Transcript> {
        let word = |text: &str, start: f64| editor_ai::transcript::Word {
            text: text.into(),
            start,
            end: start + 0.3,
            probability: 0.9,
        };
        let words = vec![
            word("On", 2.0),
            word("va", 2.4),
            word("On", 3.5),
            word("va", 3.9),
            word("commencer.", 4.3),
        ];
        Some(Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![editor_ai::transcript::Segment {
                text: "On va On va commencer.".into(),
                start: 2.0,
                end: 4.6,
                words,
            }],
        })
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
}

#[test]
fn bob_finds_a_failed_take_and_gets_the_cut_list_that_removes_it() {
    let host = SpokenHost { project: project() };
    let result = agent::run_query(&host, "get_retakes", &json!({"clips": ["m1"]})).unwrap();
    let retakes = result["retakes"].as_array().unwrap();
    assert_eq!(retakes.len(), 1);
    assert_eq!(retakes[0]["removed_text"], "On va");
    assert_eq!(retakes[0]["kept_text"], "On va commencer.");
    // Le `cut_list` rendu passe tel quel à l'outil `cut_list` : une coupe, sur le projet tel quel.
    let input = json!({"label": "ratés", "clips": result["cut_list"]});
    let (proposal, _) = agent::propose_cuts(&host.project, &input, "ai-1").unwrap();
    assert_eq!(proposal.transaction.commands.len(), 1);
    let tx = proposal.transaction;
    let after = apply_transaction(&host.project, &tx).unwrap().project;
    let length = |p: &Project| p.active().unwrap().duration().as_seconds_f64();
    assert!((length(&host.project) - length(&after) - 1.5).abs() < 0.05);
}

#[test]
fn bob_cannot_look_for_failed_takes_without_a_transcript() {
    let host = Host { project: project() };
    let error = agent::run_query(&host, "get_retakes", &json!({"clips": ["m1"]})).unwrap_err();
    assert!(error.contains("transcribe"));
}

#[test]
fn active_skills_are_given_to_bob_after_the_rules() {
    let transport = Recorded::new(vec![anthropic_text("ok")]);
    let host = Host { project: project() };
    let request = AgentRequest {
        skills: vec![agent::SkillPrompt {
            name: "Podcast".into(),
            instructions: "Coupe les blancs au-delà de 0,8 s.".into(),
        }],
        ..request("enlève les blancs")
    };
    agent::run(
        &anthropic(),
        &request,
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let body = transport.requests.borrow()[0].body.to_string();
    let rules = body.find("You are the editing assistant").unwrap();
    let skill = body.find("### Skill: Podcast").unwrap();
    assert!(
        skill > rules,
        "the skill comes after the rules, it never replaces them"
    );
    assert!(body.contains("au-delà de 0,8 s"));
}

#[test]
fn the_prompt_makes_bob_act_by_default_and_ask_only_a_real_ambiguity() {
    let prompt = agent::system_prompt("fr");
    assert!(prompt.contains("Act by default"));
    assert!(prompt.contains("Call `ask_user` only when two readings give very different edits"));
    assert!(prompt.contains("state your choice in one sentence"));
    assert!(prompt.contains("`look_media`"));
    assert!(!prompt.contains("ask what is missing"));
}

#[test]
fn without_skills_the_prompt_is_unchanged() {
    assert_eq!(agent::skills_section(&[]), "");
}

// --- cut_list ---------------------------------------------------------------------------------

/// Gameplay de 10 s à 25 im./s (vidéo `g` + son lié `g.a1`) et facecam sans son (`fc`, V2).
fn cut_project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let seconds = |s: i64| s * 705_600_000;
    let media = |id: &str, audio: u32| {
        [
            json!({"type": "ImportMedia", "assets": [{"id": id, "path": format!("C:/{id}.mp4"), "fingerprint": id}]}),
            json!({"type": "SetMediaInfo", "media": id, "info": {"kind": "video",
                "duration": seconds(10), "width": 1920, "height": 1080,
                "fps": {"num": 25, "den": 1}, "audio_streams": audio}}),
        ]
    };
    let mut commands = vec![json!({"type": "AddTrack", "id": "s.v2", "kind": "video"})];
    commands.extend(media("game", 1));
    commands.extend(media("cam", 0));
    commands.extend([
        json!({"type": "AddClip", "id": "g", "media": "game", "track": "s.v1", "at": 0}),
        json!({"type": "AddClip", "id": "fc", "media": "cam", "track": "s.v2", "at": 0}),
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

fn frames(n: i64) -> i64 {
    n * 28_224_000 // une image à 25 im./s, en flicks
}

#[test]
fn a_cut_list_becomes_the_exact_ripple_cuts_shown_as_a_proposal() {
    let cuts = json!({"label": "Temps forts", "clips": [
        {"clip": "g", "keep": [[25, 50], [100, "00:00:06:00"]]},
        {"clip": "fc", "keep": [[25, 50], [100, 150]]}
    ]});
    let transport = Recorded::new(vec![anthropic_tool("t1", "cut_list", cuts.clone())]);
    let host = Host {
        project: cut_project(),
    };
    let outcome = agent::run(
        &anthropic(),
        &request("Garde les temps forts"),
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let proposal = outcome.proposal.unwrap();
    assert_eq!(proposal.transaction.label, "Temps forts");
    assert_eq!(proposal.transaction.origin, Origin::Ai);
    // De la fin vers le début, vidéo, son lié et facecam coupés par la même commande.
    let cut = |start: i64, end: i64, n: usize| {
        json!({"type": "RippleDeleteRange", "tracks": ["s.v1", "s.a1", "s.v2"],
            "start": frames(start), "end": frames(end), "id_prefix": format!("ai-1-cut.{n}")})
    };
    let commands = serde_json::to_value(&proposal.transaction.commands).unwrap();
    assert_eq!(
        commands.as_array().unwrap()[..3],
        [cut(150, 250, 0), cut(50, 100, 1), cut(0, 25, 2)]
    );
    // Le raccord du son et les bords de l'extrait (pris au milieu du média) reçoivent un
    // micro-fondu d'une image : sortie puis entrée des deux morceaux.
    assert_eq!(commands[3]["type"], "SetClipFade");
    assert_eq!(commands[3]["clips"].as_array().unwrap().len(), 2);
    assert_eq!(commands[3]["fade_out"]["duration"], frames(1));
    assert_eq!(commands[4]["clips"].as_array().unwrap().len(), 2);
    assert_eq!(commands[4]["fade_in"]["duration"], frames(1));
    // Il reste 25 + 50 images.
    let after = apply_transaction(&host.project, &proposal.transaction)
        .unwrap()
        .project;
    assert_eq!(after.active().unwrap().duration().0, frames(75));
    // Le résultat de l'outil est un résumé court, pas la transaction.
    let (_, text) = agent::propose_cuts(&host.project, &cuts, "ai-1").unwrap();
    assert_eq!(
        text,
        "Valid. Shown to the user as a preview: 3 cut(s), 175 frames removed."
    );
}

#[test]
fn a_cut_list_range_outside_its_clip_is_sent_back_with_the_clip_frames() {
    let project = cut_project();
    let error = agent::propose_cuts(
        &project,
        &json!({"label": "x", "clips": [{"clip": "g", "remove": [[300, 400]]}]}),
        "ai-1",
    )
    .unwrap_err();
    assert!(error.contains("covers frames [0, 250)"), "{error}");
    let both = agent::propose_cuts(
        &project,
        &json!({"label": "x", "clips": [{"clip": "g", "keep": [[0, 1]], "remove": [[3, 4]]}]}),
        "ai-1",
    )
    .unwrap_err();
    assert!(both.contains("either `keep` or `remove`"));
}

#[test]
fn a_cut_edge_inside_a_word_moves_to_the_nearest_edge_of_that_word() {
    // « bonjour » de 2,0 à 2,6 s (images 50 à 65) ; Bob coupe à partir de l'image 52.
    let word = editor_ai::transcript::Word {
        text: "bonjour".into(),
        start: 2.0,
        end: 2.6,
        probability: 1.0,
    };
    let (valid, text) = agent::propose_cuts_on_words(
        &cut_project(),
        &json!({"label": "x", "clips": [{"clip": "g", "remove": [[52, 100]]}]}),
        "ai-1",
        &|media| (media == "game").then(|| vec![word.clone()]),
    )
    .unwrap();
    let cut = serde_json::to_value(&valid.transaction.commands[0]).unwrap();
    assert_eq!(
        (cut["start"].as_i64(), cut["end"].as_i64()),
        (Some(frames(50)), Some(frames(100)))
    );
    assert!(text.ends_with("1 cut edge(s) fell inside a word and were moved to its nearest edge."));
}

/// « Les puces coûtent cher. » de 1,0 à 2,9 s dans le média `game`, puis « Et ensuite ».
fn game_words(media: &str) -> Option<Vec<editor_ai::transcript::Word>> {
    let w = |text: &str, start: f64| editor_ai::transcript::Word {
        text: text.into(),
        start,
        end: start + 0.4,
        probability: 1.0,
    };
    (media == "game").then(|| {
        vec![
            w("Les", 1.0),
            w("puces", 1.5),
            w("coûtent", 2.0),
            w("cher.", 2.5),
            w("Et", 6.0),
            w("ensuite", 6.5),
        ]
    })
}

#[test]
fn captions_show_the_spoken_words_from_the_first_word_to_the_last() {
    let (valid, _) = agent::propose_captions(
        &cut_project(),
        &json!({"label": "Sous-titres"}),
        "ai-1",
        &game_words,
    )
    .unwrap();
    let commands = serde_json::to_value(&valid.transaction.commands).unwrap();
    // Une seule commande : la piste de sous-titres (rôle captions) et ses clips qui gardent leurs mots.
    assert_eq!(commands[0]["type"], "AddCaptions");
    let items = commands[0]["items"].as_array().unwrap();
    let first = &items[0];
    assert_eq!(first["text"], "Les puces coûtent cher.");
    // 1,0 s à 2,9 s à 25 im./s : images 25 à 73 (72,5 arrondi).
    assert_eq!(first["at"], frames(25));
    assert_eq!(first["duration"], frames(48));
    assert_eq!(first["caption"]["media"], "game");
    assert_eq!(first["caption"]["words"].as_array().unwrap().len(), 4);
    assert_eq!(items[1]["text"], "Et ensuite");
}

#[test]
fn bob_picks_a_caption_look_and_retouches_it_in_the_same_call() {
    let (valid, _) = agent::propose_captions(
        &cut_project(),
        &json!({"label": "Sous-titres", "look": "news",
            "style": {"words": 2, "active_color": "#777777"}}),
        "ai-1",
        &game_words,
    )
    .unwrap();
    let commands = serde_json::to_value(&valid.transaction.commands).unwrap();
    let add = &commands[0];
    assert_eq!(add["style"]["font_family"], "Montserrat");
    assert_eq!(add["style"]["background"]["enabled"], true);
    let items = add["items"].as_array().unwrap();
    // Deux mots au plus par sous-titre ; les mots à venir grisés dans la couleur demandée.
    assert_eq!(items[0]["text"], "Les puces");
    assert_eq!(items[0]["caption"]["highlight"]["mode"], "dim");
    assert_eq!(items[0]["caption"]["highlight"]["color"], "#777777");
    // Un look inconnu revient à Bob avec la liste.
    let unknown = agent::propose_captions(
        &cut_project(),
        &json!({"label": "x", "look": "neon"}),
        "ai-1",
        &game_words,
    );
    assert!(unknown.unwrap_err().contains("podcast"));
}

#[test]
fn captions_asked_with_cuts_follow_what_remains() {
    let (valid, text) = agent::propose_cuts_on_words(
        &cut_project(),
        &json!({"label": "x", "captions": true,
            "clips": [{"clip": "g", "remove": [[0, 25]]}, {"clip": "fc", "remove": [[0, 25]]}]}),
        "ai-1",
        &game_words,
    )
    .unwrap();
    assert!(text.contains("2 caption(s) added"), "{text}");
    let commands = serde_json::to_value(&valid.transaction.commands).unwrap();
    let caption = commands
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == "AddCaptions")
        .unwrap();
    // La première seconde est coupée : la phrase commence maintenant à 0.
    assert_eq!(caption["items"][0]["at"], 0);
}

#[test]
fn an_assembled_passage_grows_to_its_whole_sentence_and_opens_the_video() {
    // Bob vise « puces coûtent » (images 40 à 55) ; la phrase entière fait 0,9 à 3,05 s, gardée dès 0,85 s.
    let project = cut_project();
    let (valid, text) = agent::propose_assembly(
        &project,
        &json!({"label": "Teaser", "media": "game", "passages": [[40, 55]], "place": "start"}),
        "ai-1",
        &game_words,
    )
    .unwrap();
    assert!(text.contains("«Les puces coûtent cher.»"), "{text}");
    let add = serde_json::to_value(&valid.transaction.commands[0]).unwrap();
    assert_eq!(
        (&add["at"], &add["source_in"], &add["mode"]),
        (&json!(0), &json!(599_760_000), &json!("insert"))
    );
    // La vidéo reste entière, après le passage (59 images : amorce de 0,15 s, fin dite du
    // dernier mot et respiration de 0,3 s).
    let after = apply_transaction(&project, &valid.transaction)
        .unwrap()
        .project;
    assert_eq!(after.active().unwrap().duration().0, frames(250 + 59));
}

#[test]
fn a_new_edit_does_not_stop_on_its_last_word() {
    let project = cut_project();
    let length = |place: &str| {
        let (valid, _) = agent::propose_assembly(
            &project,
            &json!({"label": "x", "media": "game", "passages": [[40, 55]], "place": place}),
            "ai-1",
            &game_words,
        )
        .unwrap();
        let after = apply_transaction(&project, &valid.transaction)
            .unwrap()
            .project;
        after.active().unwrap().duration().0
    };
    // Avant la vidéo : 59 images, rien de plus. En séquence à part : une respiration en plus
    // (0,6 s au plus, bornée par le mot suivant du média).
    let teaser = length("start") - frames(250);
    assert_eq!(teaser, frames(59));
    assert!(length("new_sequence") > teaser, "pas de respiration de fin");
}

#[test]
fn a_cut_list_can_end_with_other_commands_on_the_shortened_timeline() {
    let (valid, _) = agent::propose_cuts(
        &cut_project(),
        &json!({"label": "x", "clips": [{"clip": "fc", "remove": [[0, 125]]}],
            "commands": [{"type": "SetClipProp", "clip": "g", "prop": "volume_db", "value": -6}]}),
        "ai-1",
    )
    .unwrap();
    assert_eq!(valid.transaction.commands.len(), 2);
}

#[test]
fn mcp_cut_list_is_applied_directly() {
    let host = Host {
        project: cut_project(),
    };
    let sink = Sink::default();
    let call = rpc(
        "tools/call",
        json!({"name": "cut_list", "arguments": {"label": "x",
            "clips": [{"clip": "g", "remove": [[0, 25]]}]}}),
    );
    let reply = mcp::handle(&host, &sink, &call).unwrap();
    assert_eq!(reply["result"]["isError"], false);
    assert_eq!(sink.applied.borrow().len(), 1);
}

// --- Cache de prompt et historique ----------------------------------------------------------

#[test]
fn the_tools_and_the_system_prompt_are_identical_from_one_request_to_the_next() {
    let host = Host { project: project() };
    let first_request = |request: AgentRequest| {
        let transport = Recorded::new(vec![anthropic_text("ok")]);
        agent::run(
            &anthropic(),
            &request,
            &host,
            &transport,
            &mut |_, _| {},
            &mut |_| {},
            &|| false,
        )
        .unwrap();
        transport.requests.borrow()[0].body.clone()
    };
    let a = first_request(request("Mets la musique à −18 dB"));
    let b = first_request(AgentRequest {
        id_prefix: "ai-2".into(),
        ..request("Coupe le début")
    });
    // Le préfixe en cache (outils, puis prompt système) ne dépend pas de la demande.
    assert_eq!(a["tools"], b["tools"]);
    assert_eq!(a["system"], b["system"]);
    // Le préfixe des ids, propre à chaque demande, voyage dans l'état de l'éditeur.
    assert!(
        b["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("\"ids\":\"ai-2\"")
    );
}

#[test]
fn a_follow_up_carries_the_earlier_answers_as_text_never_their_tool_results() {
    let transport = Recorded::new(vec![anthropic_text("ok")]);
    let host = Host { project: project() };
    let request = AgentRequest {
        history: vec![ChatTurn {
            user: "Trouve les silences".into(),
            assistant: "J'ai trouvé 12 silences.".into(),
        }],
        ..request("Et baisse la musique")
    };
    agent::run(
        &anthropic(),
        &request,
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let body = transport.requests.borrow()[0].body["messages"].to_string();
    assert!(body.contains("J'ai trouvé 12 silences."));
    assert!(!body.contains("tool_result") && !body.contains("tool_use"));
}

// --- Schéma des commandes à la demande ------------------------------------------------------

#[test]
fn the_proposal_tool_carries_a_catalog_of_every_command_not_the_full_schema() {
    let tools = agent::tool_definitions();
    let propose = tools.iter().find(|t| t.name == agent::PROPOSE).unwrap();
    // Une ligne complète (`\nNom `) ou un nom de la boîte à outils (`: Nom` / ` Nom` en fin de famille).
    for name in editor_ai::commands::command_names() {
        let listed = propose.description.contains(&format!("\n{name} "))
            || propose.description.lines().any(|l| {
                l.starts_with("- ")
                    && l.split_once(": ")
                        .is_some_and(|(_, names)| names.split(' ').any(|n| n == name))
            });
        assert!(listed, "{name} missing from the catalog");
    }
    assert!(propose.input_schema.to_string().len() < 1_000);
    assert!(!propose.input_schema.to_string().contains("$defs"));
}

#[test]
fn bob_gets_the_exact_schema_of_the_commands_it_names_only() {
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "describe_commands", json!({"names": ["SetClipProp"]})),
        anthropic_tool("t2", "propose_transaction", volume(-18.0)),
    ]);
    let (outcome, _) = run(&anthropic(), &transport);
    assert!(outcome.unwrap().proposal.is_some());
    let requests = transport.requests.borrow();
    let result = requests[1].body["messages"][2]["content"][0]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(result.contains("\"SetClipProp\""));
    assert!(result.contains("\"PropPath\""));
    assert!(!result.contains("\"AddTextClip\""));
}

#[test]
fn a_malformed_command_comes_back_with_its_own_schema_and_is_fixed_in_one_turn() {
    let missing_value = json!({
        "label": "x",
        "commands": [{"type": "SetClipProp", "clip": "m1", "prop": "volume_db"}]
    });
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", missing_value),
        anthropic_tool("t2", "propose_transaction", volume(-18.0)),
    ]);
    let (outcome, _) = run(&anthropic(), &transport);
    let outcome = outcome.unwrap();
    assert_eq!(outcome.failed_attempts, 1);
    assert!(outcome.proposal.is_some());
    let requests = transport.requests.borrow();
    let result = &requests[1].body["messages"][2]["content"][0];
    assert_eq!(result["is_error"], true);
    let error = result["content"].as_str().unwrap();
    assert!(
        error.contains("command 0 (`SetClipProp`) is malformed"),
        "{error}"
    );
    assert!(error.contains("Exact schema of `SetClipProp`"));
    assert!(!error.contains("\"AddTextClip\""));
}

#[test]
fn mcp_clients_can_still_read_the_full_command_schema() {
    let host = Host { project: project() };
    let call = rpc(
        "tools/call",
        json!({"name": "describe_commands", "arguments": {"all": true}}),
    );
    let reply = mcp::handle(&host, &Sink::default(), &call).unwrap();
    assert_eq!(reply["result"]["isError"], false);
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    let schema: Value = serde_json::from_str(text).unwrap();
    assert_eq!(&schema, agent::proposal_schema());
    assert!(text.contains("RippleDeleteRange"));
}

/// Hôte d'un podcast de 20 min : une phrase toutes les 10 s, et un sommaire.
struct LongHost {
    project: Project,
}

impl AgentHost for LongHost {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext::default()
    }
    fn transcript(&self, media: &str) -> Option<Transcript> {
        (media == "music").then(|| Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: (0..120)
                .map(|i| editor_ai::transcript::Segment {
                    text: format!("Phrase {i}."),
                    start: f64::from(i) * 10.0,
                    end: f64::from(i) * 10.0 + 8.0,
                    words: vec![],
                })
                .collect(),
        })
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
    /// Une parole régulière à -20 dB et un pic à -15 dB à 655 s (un rire).
    fn signals(&self, media: &str) -> Option<editor_ai::signals::Signals> {
        (media == "music").then(|| {
            let mut loudness = vec![-20.0; 1200];
            loudness[655] = -15.0;
            editor_ai::signals::Signals {
                duration: 1200.0,
                loudness,
                // Deux coups dans les 60 s du clip, un au-delà.
                onsets: vec![1.0, 2.51, 70.0],
                ..Default::default()
            }
        })
    }
    fn outline(&self, media: &str) -> Option<editor_ai::outline::Outline> {
        (media == "music").then(|| {
            editor_ai::outline::parse(
                "{\"summary\": \"Un podcast.\", \"parts\": [{\"start\": 0, \"end\": 1200, \
                \"title\": \"Tout\"}], \"moments\": [{\"start\": 650, \"end\": 660, \"kind\": \"funny\", \"text\": \"token bio\"}, {\"start\": 900, \"end\": 905, \"kind\": \"funny\", \"text\": \"ascenseur\"}], \"names\": []}",
            )
            .unwrap()
        })
    }
}

#[test]
fn a_long_transcript_is_refused_whole_and_points_to_the_outline() {
    let host = LongHost { project: project() };
    let error = agent::run_tool(&host, "get_transcript", &json!({"media": "music"})).unwrap_err();
    assert!(error.contains("get_outline"), "{error}");
}

#[test]
fn a_transcript_range_returns_only_its_sentences() {
    let host = LongHost { project: project() };
    // Images du média à 30 i/s (cadence de la séquence de test) : 60 s à 90 s.
    let input = json!({"media": "music", "start_f": 1800, "end_f": 2700});
    let text = agent::run_tool(&host, "get_transcript", &input)
        .unwrap()
        .text;
    assert!(
        text.contains("Phrase 6.") && text.contains("Phrase 8."),
        "{text}"
    );
    assert!(
        !text.contains("Phrase 5.") && !text.contains("Phrase 9."),
        "{text}"
    );
    let too_long = json!({"media": "music", "start_f": 0, "end_f": 30 * 400});
    assert!(agent::run_tool(&host, "get_transcript", &too_long).is_err());
}

#[test]
fn the_outline_tool_gives_the_summary_and_parts() {
    let host = LongHost { project: project() };
    let text = agent::run_tool(&host, "get_outline", &json!({"media": "music"}))
        .unwrap()
        .text;
    // Le pic sonore marque le moment qui le contient, pas l'autre.
    assert!(text.contains("token bio [loud +5 dB here"), "{text}");
    assert!(text.contains("ascenseur\\n"), "{text}");
    assert!(
        text.contains("Un podcast.") && text.contains("Tout"),
        "{text}"
    );
}

#[test]
fn get_hits_gives_the_frame_holding_each_hit_and_snaps_planned_cuts() {
    let host = LongHost { project: project() };
    let fps = host.project.active().unwrap().fps;
    let frame = |s: f64| (s * fps.num as f64 / fps.den as f64).floor() as i64;
    let hits = agent::run_query(&host, "get_hits", &json!({"clip": "m1"})).unwrap();
    // L'image qui contient le coup : la coupe tombe au plus une image AVANT, jamais après.
    assert_eq!(hits["hits_f"], json!([frame(1.0), frame(2.51)]));
    let planned = [frame(2.51) - 2, frame(2.51) + 20];
    let snapped =
        agent::run_query(&host, "get_hits", &json!({"clip": "m1", "near": planned})).unwrap();
    assert_eq!(snapped["snapped"], json!([frame(2.51), frame(2.51) + 20]));
    let text = agent::run_tool(&host, "get_outline", &json!({"media": "music"}))
        .unwrap()
        .text;
    assert!(text.contains("Strong sound hits"), "{text}");
}

#[test]
fn agent_can_add_a_lut_effect_but_never_choose_its_file() {
    let add = json!({"type": "AddTrackEffect", "track": "s.v1", "effect": "lut",
        "kind": "lut", "preset": null, "index": null});
    let proposal = |commands: Vec<Value>| json!({"label": "x", "commands": commands});
    assert!(agent::validate_proposal(&project(), &proposal(vec![add.clone()])).is_ok());
    let by_option = json!({"type": "SetTrackEffect", "track": "s.v1", "effect": "lut",
        "preset": null, "params": {}, "options": {"file": "/Users/me/look.cube"},
        "enabled": null, "seed": null});
    assert!(agent::validate_proposal(&project(), &proposal(vec![add.clone(), by_option])).is_err());
    let by_command = json!({"type": "SetEffectLut", "clip": null, "track": "s.v1",
        "effect": "lut", "path": "/Users/me/look.cube"});
    assert!(agent::validate_proposal(&project(), &proposal(vec![add, by_command])).is_err());
    assert!(
        !agent::proposal_schema()
            .to_string()
            .contains("SetEffectLut")
    );
}

/// Média pas encore analysé : ni transcript, ni signaux (mesure en cours chez l'hôte). Le journal
/// suit l'ordre de ce qui arrive : étapes émises et appels de l'hôte.
struct MeasuringHost {
    project: Project,
    log: RefCell<Vec<String>>,
}

impl AgentHost for MeasuringHost {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext::default()
    }
    fn transcript(&self, _media: &str) -> Option<Transcript> {
        None
    }
    fn signals(&self, _media: &str) -> Option<editor_ai::signals::Signals> {
        self.log.borrow_mut().push("host.signals".into());
        None
    }
    fn signals_eta(&self, _media: &str) -> Option<u32> {
        Some(150)
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
}

#[test]
fn the_outline_of_an_unmeasured_media_answers_at_once_with_what_is_known() {
    let host = MeasuringHost {
        project: project(),
        log: RefCell::new(Vec::new()),
    };
    let text = agent::run_tool(&host, "get_outline", &json!({"media": "music"}))
        .unwrap()
        .text;
    assert!(text.contains("Musique.mp3"), "{text}");
    assert!(text.contains("1:00 long (1800f)"), "{text}");
    // Pas de transcript ne bloque rien : une musique, un gameplay se montent sur l'image et le son.
    assert!(!text.contains(agent::NOT_TRANSCRIBED), "{text}");
    assert!(text.contains("work from the picture and sound"), "{text}");
    assert!(text.contains("ready in about 3 min"), "{text}");
}

#[test]
fn each_step_is_announced_before_its_tool_runs_and_a_missing_transcript_is_not_an_error() {
    let host = MeasuringHost {
        project: project(),
        log: RefCell::new(Vec::new()),
    };
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "get_outline", json!({"media": "music"})),
        anthropic_tool("t2", "get_transcript", json!({"media": "music"})),
        anthropic_text("Musique.mp3 n'est pas encore transcrit."),
    ]);
    let mut steps: Vec<AgentProgress> = Vec::new();
    let outcome = agent::run(
        &anthropic(),
        &request("Fais 5 extraits TikTok"),
        &host,
        &transport,
        &mut |_, _| {},
        &mut |p| {
            let entry = match &p {
                AgentProgress::StepStarted { tool, .. } => format!("started {tool}"),
                AgentProgress::Step { tool, .. } => format!("done {tool}"),
                _ => "other".into(),
            };
            host.log.borrow_mut().push(entry);
            steps.push(p);
        },
        &|| false,
    )
    .unwrap();
    assert_eq!(
        host.log.borrow()[..3],
        ["started get_outline", "host.signals", "done get_outline"]
    );
    let waiting: Vec<(bool, bool)> = steps
        .iter()
        .filter_map(|p| match p {
            AgentProgress::Step { ok, waiting, .. } => Some((*ok, *waiting)),
            _ => None,
        })
        .collect();
    // Le sommaire répond sans rien attendre ; seule la lecture des MOTS, qui échoue, est « en attente ».
    assert_eq!(waiting, [(true, false), (false, true)]);
    assert_eq!(outcome.needs_transcript, ["music"]);
}

#[test]
fn at_the_step_limit_bob_is_warned_then_his_last_words_are_returned_instead_of_a_failure() {
    let replies: Vec<Value> = (0..25)
        .map(|n| {
            let mut reply = anthropic_tool(
                &format!("t{n}"),
                "get_clips_in_range",
                json!({"start_s": 0.0, "end_s": 1.0}),
            );
            reply["content"].as_array_mut().unwrap().insert(
                0,
                json!({"type": "text", "text": format!("J'ai regardé {n} plages.")}),
            );
            reply
        })
        .collect();
    let transport = Recorded::new(replies);
    let host = Host { project: project() };
    let outcome = agent::run(
        &anthropic(),
        &request("Regarde tout"),
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    assert_eq!(outcome.message, "J'ai regardé 24 plages.");
    let requests = transport.requests.borrow();
    assert_eq!(requests.len(), 25);
    let warned = |r: &HttpRequest| r.body.to_string().contains("model call(s) left");
    assert!(!warned(&requests[21]));
    assert!(warned(&requests[22]) && warned(&requests[24]));
}

#[test]
fn several_extracts_become_one_sequence_each_with_their_own_captions_in_one_proposal() {
    let project = cut_project();
    let (valid, text) = agent::propose_assembly(
        &project,
        &json!({"label": "TikTok", "media": "game", "passages": [[40, 55], [180, 200]],
            "place": "sequences", "captions": true}),
        "ai-1",
        &game_words,
    )
    .unwrap();
    assert!(text.contains("2 new sequence(s)"), "{text}");
    let after = apply_transaction(&project, &valid.transaction)
        .unwrap()
        .project;
    let created: Vec<_> = after
        .sequences
        .iter()
        .filter(|s| s.id.0.starts_with("ai-1-seq"))
        .collect();
    assert_eq!(created.len(), 2);
    assert_eq!(created[0].name, "TikTok 1");
    for sequence in created {
        let clips: Vec<_> = sequence
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .collect();
        assert!(clips.iter().any(|c| c.id.0.starts_with("ai-1-as.")));
    }
    // Les sous-titres du premier extrait sont dans SA séquence.
    let first = after
        .sequences
        .iter()
        .find(|s| s.id.0 == "ai-1-seq0")
        .unwrap();
    assert!(
        first
            .tracks
            .iter()
            .any(|t| t.role == editor_core::model::TrackRole::Captions)
    );
}

/// Hôte de `cut_project` qui voit un visage fixe à gauche de l'image.
struct FaceHost {
    project: Project,
}

impl AgentHost for FaceHost {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext::default()
    }
    fn transcript(&self, _media: &str) -> Option<Transcript> {
        None
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
    fn faces(
        &self,
        _media: &str,
        _range: (Flicks, Flicks),
    ) -> Result<editor_ai::faces::Faces, String> {
        let face = editor_ai::faces::Face {
            x: 0.3,
            y: 0.4,
            w: 0.12,
            h: 0.24,
            eyes: 0.35,
            mouth: [0.27, 0.47, 0.33, 0.47],
            score: 0.9,
            talk: 0.0,
        };
        Ok(editor_ai::faces::Faces {
            version: editor_ai::faces::VERSION,
            rate: editor_ai::faces::RATE,
            start: 0,
            frames: vec![vec![face]; (10.0 * editor_ai::faces::RATE) as usize],
        })
    }
}

/// Les commandes de la proposition qui touchent la position de `clip`.
fn moves_of(valid: &ValidProposal, clip: &str) -> usize {
    valid
        .transaction
        .commands
        .iter()
        .map(|c| serde_json::to_value(c).unwrap())
        .filter(|c| c["clip"] == clip && c.to_string().contains("position"))
        .count()
}

#[test]
fn a_tiktok_skill_makes_an_extract_vertical_reframed_and_captioned() {
    let host = FaceHost {
        project: cut_project(),
    };
    let tiktok = "---\nshort_video: vertical\ncaptions: auto\n---\nShort video.";
    let format = editor_ai::short_format::of_skills([tiktok]);
    let input = json!({"label": "Extrait", "media": "game", "passages": [[40, 55]],
        "place": "new_sequence"});
    let build = |input: &Value| agent::propose_assembly(&host.project, input, "ai-1", &game_words);
    let (valid, text) = agent::propose_short(&host, &input, format.as_ref(), true, &build).unwrap();
    assert!(text.contains("made 9:16"), "{text}");
    assert!(moves_of(&valid, "ai-1-as.0") > 0);
    let after = apply_transaction(&host.project, &valid.transaction)
        .unwrap()
        .project;
    let sequence = after.active().unwrap();
    assert_eq!((sequence.width, sequence.height), (1080, 1920));
    assert!(
        sequence
            .tracks
            .iter()
            .any(|t| t.role == editor_core::model::TrackRole::Captions)
    );
    // Sans skill, rien ne change : l'extrait reste au format de la séquence, sans sous-titres.
    let (plain, _) = agent::propose_short(&host, &input, None, true, &build).unwrap();
    let plain = apply_transaction(&host.project, &plain.transaction)
        .unwrap()
        .project;
    assert_eq!(plain.active().unwrap().width, 1920);
}

#[test]
fn a_cut_list_turns_vertical_only_when_it_leaves_a_shorter_video() {
    let host = FaceHost {
        project: cut_project(),
    };
    let format = editor_ai::short_format::of_skills(["---\nshort_video: vertical\n---\n"]);
    let build = |input: &Value| agent::propose_cuts(&host.project, input, "ai-1");
    let shorter = json!({"label": "x", "clips": [{"clip": "g", "remove": [[0, 50]]}, {"clip": "fc", "remove": [[0, 50]]}]});
    let (valid, _) = agent::propose_short(&host, &shorter, format.as_ref(), false, &build).unwrap();
    let after = apply_transaction(&host.project, &valid.transaction)
        .unwrap()
        .project;
    assert_eq!(after.active().unwrap().height, 1920);
    // Bob a écrit son propre format : il est gardé.
    let own = json!({"label": "x", "clips": [{"clip": "g", "remove": [[0, 50]]}, {"clip": "fc", "remove": [[0, 50]]}],
        "commands": [{"type": "SetSequenceSettings", "width": 1080, "height": 1350, "conform": "fill"}]});
    let (valid, _) = agent::propose_short(&host, &own, format.as_ref(), false, &build).unwrap();
    let after = apply_transaction(&host.project, &valid.transaction)
        .unwrap()
        .project;
    assert_eq!(after.active().unwrap().height, 1350);
}

#[test]
fn a_hook_title_preset_puts_a_boxed_card_above_the_video_from_the_first_frame() {
    let project = cut_project();
    let (valid, _) = agent::propose_preset(
        &project,
        &json!({"label": "Accroche", "preset": "title.hook",
            "layout": {"text": "Le vrai frein de l'IA"}}),
        "ai-1",
        Flicks::from_seconds(4),
    )
    .unwrap();
    let after = apply_transaction(&project, &valid.transaction)
        .unwrap()
        .project;
    let sequence = after.active().unwrap();
    // Piste du titre tout en haut ; le titre commence à 0, pas à la tête de lecture.
    let title = &sequence.tracks[0].clips[0];
    assert_eq!(title.timeline_start, Flicks::ZERO);
    let card = serde_json::to_value(&title.source).unwrap();
    assert!(card.to_string().contains("Archivo Black"), "{card}");
}

#[test]
fn an_extract_cut_out_of_one_media_with_a_cut_list_is_sent_to_assemble() {
    // Garder 25 images sur 250 d'un seul média : un extrait, refusé au profit d'`assemble`
    // (phrases entières, sans blancs ni prises ratées).
    let cuts = json!({"label": "Extrait", "clips": [{"clip": "g", "keep": [[25, 50]]}]});
    let transport = Recorded::new(vec![anthropic_tool("t1", "cut_list", cuts)]);
    // Le jeu seul (sans la facecam) : un seul média.
    let base = cut_project();
    let only_game = Transaction {
        label: "t".into(),
        origin: Origin::User,
        commands: vec![
            serde_json::from_value(
                json!({"type": "DeleteClips", "clips": ["fc"], "ripple": false}),
            )
            .unwrap(),
        ],
    };
    let host = Host {
        project: apply_transaction(&base, &only_game).unwrap().project,
    };
    let _ = agent::run(
        &anthropic(),
        &request("Fais un extrait"),
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    );
    let sent = transport.requests.borrow();
    let retry = sent
        .get(1)
        .expect("Bob gets the refusal back")
        .body
        .to_string();
    assert!(retry.contains("use `assemble`"), "{retry}");
}

#[test]
fn a_draft_answered_without_finish_edit_is_still_reviewed_before_it_is_returned() {
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "propose_transaction", volume(-18.0)),
        anthropic_text("Fini."),
        anthropic_text("La musique est à −18 dB."),
    ]);
    let outcome = run_reviewed(&transport);
    assert_eq!(outcome.message, "La musique est à −18 dB.");
    assert!(outcome.proposal.is_some());
    let requests = transport.requests.borrow();
    assert_eq!(requests.len(), 3);
    let last = requests[2].body["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .to_string();
    assert!(last.contains("SELF-REVIEW"), "{last}");
}

#[test]
fn a_request_on_a_media_without_speech_never_asks_for_a_transcript() {
    let host = MeasuringHost {
        project: project(),
        log: RefCell::new(Vec::new()),
    };
    // Un edit sur la musique : Bob regarde le média puis monte sans lire de mots.
    let transport = Recorded::new(vec![
        anthropic_tool("t1", "get_outline", json!({"media": "music"})),
        anthropic_text("Je cale les coupes sur les temps forts de la musique."),
    ]);
    let outcome = agent::run(
        &anthropic(),
        &request("Fais un edit rythmé sur la musique"),
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    assert!(outcome.needs_transcript.is_empty());
}

#[test]
fn a_media_named_by_its_file_is_found_like_its_id() {
    let p = project();
    let input = json!({"media": "musique.MP3", "passages": [{"media": "Musique.mp3", "from": 0, "to": 10}]});
    assert_eq!(
        agent::with_media_ids(&p, &input),
        json!({"media": "music", "passages": [{"media": "music", "from": 0, "to": 10}]})
    );
    // Un id connu ou un nom inconnu ne change pas : l'outil dit lui-même ce qui ne va pas.
    let kept =
        json!({"media": "music", "clips": ["Musique.mp3"], "other": {"media": "inconnu.mov"}});
    assert_eq!(agent::with_media_ids(&p, &kept), kept);
}

/// Hôte dont le transcript écrit mal la marque, et qui garde la version corrigée.
struct MisspelledHost {
    project: Project,
    saved: RefCell<Option<Transcript>>,
}

impl AgentHost for MisspelledHost {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext::default()
    }
    fn transcript(&self, _media: &str) -> Option<Transcript> {
        if let Some(saved) = self.saved.borrow().clone() {
            return Some(saved);
        }
        let words: Vec<editor_ai::transcript::Word> = ["Bienvenue", "chez", "Wissure."]
            .iter()
            .enumerate()
            .map(|(i, w)| editor_ai::transcript::Word {
                text: format!(" {w}"),
                start: i as f64,
                end: i as f64 + 0.5,
                probability: 0.9,
            })
            .collect();
        Some(Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![editor_ai::transcript::Segment {
                text: " Bienvenue chez Wissure.".into(),
                start: 0.0,
                end: 2.5,
                words,
            }],
        })
    }
    fn replace_transcript(&self, _media: &str, transcript: &Transcript) -> Result<(), String> {
        *self.saved.borrow_mut() = Some(transcript.clone());
        Ok(())
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
}

fn misspelled() -> MisspelledHost {
    MisspelledHost {
        project: project(),
        saved: RefCell::new(None),
    }
}

fn run_on(host: &MisspelledHost, prompt: &str, transport: &Recorded) -> agent::AgentOutcome {
    agent::run(
        &anthropic(),
        &request(prompt),
        host,
        transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap()
}

#[test]
fn a_name_the_transcript_spells_otherwise_is_fixed_before_bob_reads_a_word() {
    let host = misspelled();
    let transport = Recorded::new(vec![
        anthropic_text(r#"{"fixes": [{"heard": "Wissure", "fixed": "wesur"}]}"#),
        anthropic_text("Transcription corrigée : Wissure devient wesur."),
    ]);
    run_on(&host, "Fais un TikTok pour présenter wesur", &transport);
    let saved = host.saved.borrow().clone().expect("transcript kept");
    assert_eq!(saved.segments[0].text.trim(), "Bienvenue chez wesur.");
    // Le petit modèle part d'abord, avec le nom tel que l'utilisateur l'écrit ; Bob le sait.
    let requests = transport.requests.borrow();
    assert_eq!(requests[0].body["model"], "bobine-light");
    assert!(
        requests[0]
            .body
            .to_string()
            .contains("Names as the user writes them: wesur")
    );
    assert!(
        requests[1]
            .body
            .to_string()
            .contains("fixed the transcripts before you started")
    );
}

#[test]
fn bob_can_have_the_transcripts_fixed_himself_and_the_fix_is_kept() {
    let host = misspelled();
    let transport = Recorded::new(vec![
        anthropic_tool(
            "t1",
            "fix_transcripts",
            json!({"media": ["music"], "names": ["Wesur"]}),
        ),
        anthropic_text(r#"{"fixes": [{"heard": "Wissure", "fixed": "Wesur"}]}"#),
        anthropic_text("Transcription corrigée : Wissure devient Wesur."),
    ]);
    let outcome = run_on(&host, "Fais un TikTok de ces rushes", &transport);
    let saved = host.saved.borrow().clone().expect("transcript kept");
    assert_eq!(saved.segments[0].text.trim(), "Bienvenue chez Wesur.");
    let requests = transport.requests.borrow();
    assert_eq!(requests[1].body["model"], "bobine-light");
    assert!(requests[2].body.to_string().contains("Transcripts fixed"));
    assert!(outcome.message.contains("Wesur"));
}

/// Hôte dont le média dit la même phrase deux fois : bégayée à 10 s, propre à 30 s.
struct TwoTakesHost {
    project: Project,
}

impl AgentHost for TwoTakesHost {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext::default()
    }
    fn transcript(&self, _media: &str) -> Option<Transcript> {
        let take = |text: &str, at: f64| -> Vec<editor_ai::transcript::Word> {
            text.split(' ')
                .enumerate()
                .map(|(i, w)| editor_ai::transcript::Word {
                    text: format!(" {w}"),
                    start: at + i as f64 * 0.4,
                    end: at + i as f64 * 0.4 + 0.3,
                    probability: 0.9,
                })
                .collect()
        };
        let mut words = take(
            "Un vrai courtier augmenté, avec un vrai courtier augmenté derrière.",
            10.0,
        );
        words.extend(take("Un vrai courtier augmenté derrière.", 30.0));
        Some(Transcript {
            language: "fr".into(),
            model: "test".into(),
            segments: vec![editor_ai::transcript::Segment {
                text: String::new(),
                start: 10.0,
                end: 32.0,
                words,
            }],
        })
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
}

#[test]
fn an_assembled_sentence_said_twice_in_the_rushes_uses_its_clean_take() {
    let host = TwoTakesHost { project: project() };
    let fps = host.project.active().unwrap().fps;
    let frame = |s: f64| Flicks((s * 705_600_000.0).round() as i64).to_frame_nearest(fps);
    let input = json!({"label": "x", "media": "music", "place": "new_sequence",
        "passages": [[frame(9.8), frame(15.0)]]});
    let (swapped, note) = editor_ai::takes::with_best_takes(&host, &input).expect("a better take");
    assert!(note.contains("1 sentence"), "{note}");
    let passage = &swapped["passages"][0];
    assert_eq!(passage["media"], "music");
    // La prise propre commence à 30 s.
    assert_eq!(passage["from"], json!(frame(30.0)));
    // Une phrase dite une seule fois ne change rien.
    let once = json!({"label": "x", "media": "music", "place": "new_sequence",
        "passages": [[frame(29.8), frame(32.0)]]});
    assert!(editor_ai::takes::with_best_takes(&host, &once).is_none());
}

#[test]
fn speech_placed_by_hand_is_sent_back_to_assemble() {
    let host = TwoTakesHost { project: project() };
    let transport = Recorded::new(vec![
        anthropic_tool(
            "t1",
            "propose_transaction",
            json!({"label": "TikTok", "commands": [
                {"type": "CreateSequence", "id": "s2", "name": "TikTok"},
                {"type": "AddClip", "id": "a", "media": "music", "track": "s2.a1", "at": 0,
                    "source_in": "300f", "duration": "60f"},
                {"type": "AddClip", "id": "b", "media": "music", "track": "s2.a1", "at": "60f",
                    "source_in": "900f", "duration": "60f"}
            ]}),
        ),
        anthropic_text("Je repasse par l'assemblage."),
    ]);
    agent::run(
        &anthropic(),
        &request("Fais un TikTok"),
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let requests = transport.requests.borrow();
    let back = requests[1].body.to_string();
    assert!(back.contains("Speech is never placed by hand"), "{back}");
    assert!(back.contains("\\\"media\\\":\\\"music\\\""), "{back}");
}
