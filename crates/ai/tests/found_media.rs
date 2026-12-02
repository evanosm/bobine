//! Médias libres trouvés en ligne (2026-12-01) : Bob cherche (`find_media`), puis pose un
//! résultat (`use_media`) importé par Rust ; le crédit suit jusqu'à sa réponse. Aucun réseau :
//! l'hôte simule la recherche et le téléchargement, le transport rejoue des réponses.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentHost, AgentRequest, UiContext, ValidProposal};
use editor_ai::found::{FetchedMedia, FindRequest, FoundKind, FoundMedia};
use editor_ai::llm::{HttpRequest, LlmConfig, LlmError, ProviderKind, ToolImage, Transport};
use editor_ai::mcp::{self, TransactionSink, TransactionStatus};
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::Transcript;
use editor_core::command::Command;
use editor_core::ids::{ClipId, ProjectId, SequenceId};
use editor_core::model::{MediaInfo, MediaKind, Project};
use editor_core::{Flicks, Origin, Rational, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

fn seconds(s: i64) -> i64 {
    s * 705_600_000
}

/// Une interview de 20 s.
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let commands = vec![
        json!({"type": "ImportMedia", "assets": [{"id": "itw", "path": "/rushes/a.mp4",
            "fingerprint": "itw"}]}),
        json!({"type": "SetMediaInfo", "media": "itw", "info": {"kind": "video",
            "duration": seconds(20), "width": 1920, "height": 1080,
            "fps": {"num": 25, "den": 1}, "audio_streams": 0}}),
        json!({"type": "AddClip", "id": "vid", "media": "itw", "track": "s.v1", "at": 0}),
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

fn result(id: &str, license: &str) -> FoundMedia {
    FoundMedia {
        id: id.into(),
        kind: FoundKind::Photo,
        source: "wikimedia".into(),
        title: "Paris rooftops".into(),
        preview_url: "https://upload.wikimedia.org/thumb/p.jpg".into(),
        file_url: "https://upload.wikimedia.org/p.jpg".into(),
        width: 4000,
        height: 3000,
        duration_s: None,
        license: license.into(),
        license_url: None,
        author: "Marie Curie Photo".into(),
        page_url: format!("https://commons.wikimedia.org/wiki/File:{id}.jpg"),
    }
}

/// L'hôte simule la recherche (deux résultats), les aperçus et le téléchargement.
struct Host {
    project: Project,
    searched: RefCell<Vec<String>>,
    fetched: RefCell<Vec<String>>,
}

impl Host {
    fn new() -> Host {
        Host {
            project: project(),
            searched: RefCell::new(Vec::new()),
            fetched: RefCell::new(Vec::new()),
        }
    }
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
    fn find_media(&self, request: &FindRequest) -> Result<Vec<FoundMedia>, String> {
        self.searched.borrow_mut().push(request.query.clone());
        Ok(vec![
            result("wikimedia-photo-11", "cc-by"),
            result("wikimedia-photo-12", "cc0"),
        ])
    }
    fn found_previews(&self, items: &[FoundMedia]) -> Vec<Option<ToolImage>> {
        items
            .iter()
            .map(|_| Some(ToolImage::jpeg(16, 16, &[0xFF, 0xD8, 0xFF])))
            .collect()
    }
    fn fetch_found(&self, item: &FoundMedia) -> Result<FetchedMedia, String> {
        self.fetched.borrow_mut().push(item.file_url.clone());
        Ok(FetchedMedia {
            path: "/data/found-media/0123.jpg".into(),
            fingerprint: "9-0123".into(),
            info: MediaInfo {
                kind: MediaKind::Image,
                duration: Flicks::ZERO,
                width: 4000,
                height: 3000,
                fps: Rational { num: 25, den: 1 },
                audio_streams: 0,
            },
        })
    }
}

struct Replies(RefCell<Vec<Value>>, RefCell<Vec<String>>);

impl Transport for Replies {
    fn send(&self, request: &HttpRequest) -> Result<Value, LlmError> {
        self.1.borrow_mut().push(request.body.to_string());
        self.0
            .borrow_mut()
            .pop()
            .ok_or_else(|| LlmError::Network("no more recorded replies".into()))
    }
}

fn tool_call(id: &str, name: &str, input: Value) -> Value {
    json!({"content": [{"type": "tool_use", "id": id, "name": name, "input": input}],
        "stop_reason": "tool_use", "usage": {"input_tokens": 1000, "output_tokens": 20}})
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

#[test]
fn bob_finds_a_photo_downloads_it_then_edits_it_in_and_the_credit_reaches_the_answer() {
    let host = Host::new();
    // Réponses dans l'ordre inverse (pile). `use_media` télécharge et rend un id de média ;
    // Bob le pose dans SA proposition, la demande continue (2026-12-01).
    let replies = vec![
        tool_call(
            "t3",
            "propose_transaction",
            json!({"label": "Photo de Paris", "commands": [
                {"type": "AddTrack", "id": "ai-1-t", "kind": "video", "index": 0},
                {"type": "AddClip", "id": "ai-1-c", "media": "web-wikimedia-photo-11",
                    "track": "ai-1-t", "at": "100f", "duration": "75f"}]}),
        ),
        tool_call(
            "t2",
            "use_media",
            json!({"label": "Photo de Paris", "id": "wikimedia-photo-11"}),
        ),
        tool_call(
            "t1",
            "find_media",
            json!({"query": "paris rooftops", "kind": "photo", "look": true}),
        ),
    ];
    let transport = Replies(RefCell::new(replies), RefCell::new(Vec::new()));
    let request = AgentRequest {
        prompt: "Ajoute une photo de Paris à 4 s".into(),
        language: "fr".into(),
        max_context_clips: 100,
        id_prefix: "ai-1".into(),
        ..AgentRequest::default()
    };
    let outcome = agent::run(
        &config(),
        &request,
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    assert_eq!(host.searched.borrow().as_slice(), ["paris rooftops"]);
    assert_eq!(
        host.fetched.borrow().as_slice(),
        ["https://upload.wikimedia.org/p.jpg"]
    );
    // La liste rendue à Bob : une ligne par résultat, et les aperçus.
    let sent = transport.1.borrow();
    assert!(
        sent[1].contains("wikimedia-photo-11 | photo 4000x3000"),
        "{}",
        sent[1]
    );
    assert!(sent[1].contains("image/jpeg"));
    let proposal = outcome.proposal.unwrap();
    let after = apply_transaction(&host.project, &proposal.transaction)
        .unwrap()
        .project;
    let sequence = after.active().unwrap();
    let clip = &sequence.tracks[0].clips[0];
    assert_eq!(clip.timeline_start, Flicks(seconds(4)));
    assert!(
        after
            .media
            .iter()
            .any(|m| m.path == "/data/found-media/0123.jpg")
    );
    // Bob n'a pas cité l'auteur : Bobine ajoute le crédit (CC BY) à la réponse.
    assert!(
        outcome
            .message
            .contains("Crédits : « Paris rooftops », Marie Curie Photo, CC BY"),
        "{}",
        outcome.message
    );
}

#[test]
fn use_media_without_a_search_is_refused_and_never_downloads() {
    let host = Host::new();
    let error = agent::propose_found(
        &host,
        &json!({"label": "x", "id": "pexels-photo-unknown-xyz", "at_f": 0}),
        "ai-2",
    )
    .err()
    .unwrap();
    assert!(error.contains("find_media"), "{error}");
    assert!(host.fetched.borrow().is_empty());
}

#[test]
fn bob_still_cannot_import_a_downloaded_file_himself() {
    let error = agent::validate_proposal(
        &project(),
        &json!({"label": "x", "commands": [{"type": "ImportMedia", "assets": [{"id": "m",
            "path": "/data/found-media/0123.jpg", "fingerprint": "9-0123"}]}]}),
    )
    .unwrap_err();
    assert!(error.contains("not allowed"), "{error}");
}

#[derive(Default)]
struct Sink(RefCell<Vec<ValidProposal>>);

impl TransactionSink for Sink {
    fn apply(&self, proposal: ValidProposal) -> Result<String, String> {
        self.0.borrow_mut().push(proposal);
        Ok("t1".into())
    }
    fn status(&self, _id: &str) -> Option<TransactionStatus> {
        None
    }
}

fn call(host: &Host, sink: &Sink, name: &str, arguments: Value) -> Value {
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": arguments}});
    mcp::handle(host, sink, &message).unwrap()
}

#[test]
fn an_mcp_client_finds_and_uses_a_photo_with_its_credit() {
    let host = Host::new();
    let sink = Sink::default();
    let reply = call(
        &host,
        &sink,
        "find_media",
        json!({"query": "paris", "kind": "photo"}),
    );
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("wikimedia-photo-12 | photo"), "{text}");
    let reply = call(
        &host,
        &sink,
        "use_media",
        json!({"label": "Photo", "id": "wikimedia-photo-12", "at_f": 0}),
    );
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("CC0"), "{text}");
    assert_eq!(sink.0.borrow().len(), 1);
}

#[test]
fn the_editor_state_lists_the_credits_of_found_media_in_the_project() {
    struct WithCredit(Host);
    impl AgentHost for WithCredit {
        fn project(&self) -> Project {
            let tx = Transaction {
                label: "x".into(),
                origin: Origin::User,
                commands: vec![
                    serde_json::from_value(json!({"type": "ImportMedia", "assets": [{
                        "id": "web-wikimedia-photo-11", "path": "/data/found-media/0123.jpg",
                        "fingerprint": "9-0123"}]}))
                    .unwrap(),
                ],
            };
            apply_transaction(&self.0.project, &tx).unwrap().project
        }
        fn ui_context(&self) -> UiContext {
            UiContext::default()
        }
        fn transcript(&self, _media: &str) -> Option<Transcript> {
            None
        }
        fn silences(&self, c: &[ClipId], p: &SilenceParams) -> Result<SilencePlan, String> {
            self.0.silences(c, p)
        }
        fn default_silence_params(&self) -> SilenceParams {
            SilenceParams::defaults("fr")
        }
        fn found_credit(&self, fingerprint: &str) -> Option<FoundMedia> {
            (fingerprint == "9-0123").then(|| result("wikimedia-photo-11", "cc-by"))
        }
    }
    let reply = json!({"content": [{"type": "text", "text": "Ok."}], "stop_reason": "end_turn",
        "usage": {"input_tokens": 1000, "output_tokens": 5}});
    let transport = Replies(RefCell::new(vec![reply]), RefCell::new(Vec::new()));
    let request = AgentRequest {
        prompt: "Qui a pris la photo ?".into(),
        language: "fr".into(),
        max_context_clips: 100,
        id_prefix: "ai-3".into(),
        ..AgentRequest::default()
    };
    agent::run(
        &config(),
        &request,
        &WithCredit(Host::new()),
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let sent = &transport.1.borrow()[0];
    assert!(
        sent.contains("\\\"credits\\\":[\\\"« Paris rooftops »"),
        "{sent}"
    );
}
