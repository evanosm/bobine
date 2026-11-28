//! Ordre des pistes (0.6.3) : ce que Bob ajoute par-dessus une vidéo n'est jamais caché dessous.
//! Piste d'index 0 = la plus haute à l'écran. Modèle simulé, aucun appel réseau.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentHost, AgentRequest, UiContext, ValidProposal};
use editor_ai::llm::{HttpRequest, LlmConfig, LlmError, ProviderKind, Transport};
use editor_ai::mcp::{self, TransactionSink, TransactionStatus};
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::{Transcript, Word};
use editor_core::command::Command;
use editor_core::ids::{ClipId, ProjectId, SequenceId};
use editor_core::model::{ClipSource, Project, Sequence};
use editor_core::{Flicks, Origin, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

fn seconds(s: i64) -> i64 {
    s * 705_600_000
}

/// Une vidéo de 10 s sur `s.v1`, puis `extra` pistes vidéo ajoutées (donc rangées SOUS `s.v1`).
fn project_with(extra: &[&str], more: Vec<Value>) -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let mut commands = vec![
        json!({"type": "SetSequenceSettings", "fps": {"num": 30, "den": 1}}),
        json!({"type": "ImportMedia", "assets": [{"id": "itw", "path": "C:/rushes/a.mp4",
            "fingerprint": "itw"}]}),
        json!({"type": "SetMediaInfo", "media": "itw", "info": {"kind": "video",
            "duration": seconds(60), "width": 1920, "height": 1080,
            "fps": {"num": 30, "den": 1}, "audio_streams": 0}}),
    ];
    for track in extra {
        commands.push(json!({"type": "AddTrack", "id": track, "kind": "video"}));
    }
    commands.push(
        json!({"type": "AddClip", "id": "vid", "media": "itw", "track": "s.v1",
        "at": 0, "duration": seconds(10)}),
    );
    commands.extend(more);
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

fn title(id: &str, track: &str) -> Value {
    json!({"type": "AddTextClip", "id": id, "track": track, "at": seconds(1),
        "duration": seconds(3), "text": "Bonjour"})
}

fn proposal(project: &Project, commands: Vec<Value>) -> Result<ValidProposal, String> {
    agent::validate_proposal(project, &json!({"label": "x", "commands": commands}))
}

fn applied(project: &Project, valid: &ValidProposal) -> Project {
    apply_transaction(project, &valid.transaction)
        .unwrap()
        .project
}

fn index_of(seq: &Sequence, clip: &str) -> usize {
    seq.tracks
        .iter()
        .position(|t| t.clips.iter().any(|c| c.id.0 == clip))
        .unwrap()
}

fn ids(seq: &Sequence) -> Vec<String> {
    seq.tracks.iter().map(|t| t.id.0.clone()).collect()
}

#[test]
fn a_title_added_on_a_track_under_the_video_is_lifted_above_it() {
    // `s.v2` est sous `s.v1` (index 1) : le titre y serait caché par la vidéo.
    let project = project_with(&["s.v2"], vec![]);
    let valid = proposal(&project, vec![title("t", "s.v2")]).unwrap();
    let after = applied(&project, &valid);
    let seq = after.active().unwrap();
    assert!(index_of(seq, "t") < index_of(seq, "vid"), "{:?}", ids(seq));
    assert_eq!(valid.notes.len(), 1, "Bob is told: {:?}", valid.notes);
    assert!(valid.notes[0].contains("hidden"));
    // Les pistes de l'utilisateur gardent leur ordre relatif.
    let user: Vec<_> = ids(seq)
        .into_iter()
        .filter(|id| id.starts_with("s."))
        .collect();
    assert_eq!(user, ["s.v1", "s.v2", "s.a1"]);
}

#[test]
fn a_new_track_made_for_the_title_goes_to_the_top() {
    let project = project_with(&[], vec![]);
    let valid = proposal(
        &project,
        vec![
            json!({"type": "AddTrack", "id": "ai-t", "kind": "video", "name": "Titres"}),
            title("t", "ai-t"),
        ],
    )
    .unwrap();
    let seq_after = applied(&project, &valid);
    let seq = seq_after.active().unwrap();
    assert_eq!(seq.tracks[0].id.0, "ai-t", "{:?}", ids(seq));
    assert_eq!(valid.transaction.commands.len(), 2, "no stray track");
}

#[test]
fn a_new_caption_track_goes_to_the_top() {
    let project = project_with(&["s.v2"], vec![]);
    let word = |text: &str, start: f64, end: f64| Word {
        text: text.into(),
        start,
        end,
        probability: 1.0,
    };
    let words = vec![
        word("Bonjour", 0.5, 1.0),
        word("à", 1.1, 1.2),
        word("tous.", 1.3, 1.8),
    ];
    let (valid, _) =
        agent::propose_captions(&project, &json!({}), "ai-1", &|_| Some(words.clone())).unwrap();
    let after = applied(&project, &valid);
    let seq = after.active().unwrap();
    assert_eq!(seq.tracks[0].id.0, "ai-1-captions", "{:?}", ids(seq));
    assert!(index_of(seq, "ai-1-cap.0") < index_of(seq, "vid"));
}

#[test]
fn an_adjustment_layer_goes_above_the_video_it_changes() {
    let project = project_with(&["s.v2"], vec![]);
    let valid = proposal(
        &project,
        vec![
            json!({"type": "AddAdjustmentLayer", "id": "fx", "track": "s.v2",
            "at": 0, "duration": seconds(5)}),
        ],
    )
    .unwrap();
    let after = applied(&project, &valid);
    let seq = after.active().unwrap();
    assert!(index_of(seq, "fx") < index_of(seq, "vid"));
}

#[test]
fn a_group_preset_on_a_video_puts_the_group_above_it() {
    // Les enfants sont au-dessus de la vidéo ; le groupe se range juste sous eux, au-dessus d'elle.
    let project = project_with(
        &[],
        vec![
            json!({"type": "AddTrack", "id": "s.top", "kind": "video", "index": 0}),
            json!({"type": "AddTrack", "id": "s.top2", "kind": "video", "index": 0}),
            title("a", "s.top"),
            title("b", "s.top2"),
        ],
    );
    let (valid, _) = agent::propose_preset(
        &project,
        &json!({"label": "Groupe", "preset": "group.column", "clips": ["a", "b"]}),
        "ai-1",
        Flicks::ZERO,
    )
    .unwrap();
    let after = applied(&project, &valid);
    let seq = after.active().unwrap();
    let group = after
        .active()
        .unwrap()
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| matches!(c.source, ClipSource::Group(_)))
        .unwrap()
        .id
        .0
        .clone();
    assert!(
        index_of(seq, &group) < index_of(seq, "vid"),
        "{:?}",
        ids(seq)
    );
}

#[test]
fn a_group_whose_track_would_sit_under_the_video_is_moved_above_it() {
    let project = project_with(
        &["s.v2"],
        vec![
            json!({"type": "AddTrack", "id": "s.top", "kind": "video", "index": 0}),
            title("a", "s.top"),
        ],
    );
    let valid = proposal(
        &project,
        vec![json!({"type": "AddGroup", "id": "g", "track": "s.v2", "clips": ["a"]})],
    )
    .unwrap();
    let after = applied(&project, &valid);
    let seq = after.active().unwrap();
    assert!(index_of(seq, "g") < index_of(seq, "vid"), "{:?}", ids(seq));
    assert!(
        index_of(seq, "g") > index_of(seq, "a"),
        "below its children"
    );
}

#[test]
fn a_camera_goes_to_the_top() {
    let project = project_with(&["s.v2"], vec![]);
    let valid = proposal(
        &project,
        vec![
            json!({"type": "AddCamera", "id": "cam", "track": "s.v2", "at": 0,
            "duration": seconds(5)}),
        ],
    )
    .unwrap();
    let after = applied(&project, &valid);
    let seq = after.active().unwrap();
    assert_eq!(index_of(seq, "cam"), 0, "{:?}", ids(seq));
}

#[test]
fn an_existing_user_track_is_never_reordered() {
    // Trois pistes de l'utilisateur ; deux titres à corriger : aucune n'est déplacée.
    let project = project_with(&["s.v2", "s.v3"], vec![]);
    let before = ids(project.active().unwrap());
    let valid = proposal(&project, vec![title("t1", "s.v2"), title("t2", "s.v3")]).unwrap();
    let after = applied(&project, &valid);
    let seq = after.active().unwrap();
    let kept: Vec<_> = ids(seq)
        .into_iter()
        .filter(|id| before.contains(id))
        .collect();
    assert_eq!(kept, before);
    assert!(index_of(seq, "t1") < index_of(seq, "vid"));
    assert!(index_of(seq, "t2") < index_of(seq, "vid"));
}

#[test]
fn a_title_already_above_the_video_is_left_alone() {
    let project = project_with(
        &[],
        vec![json!({"type": "AddTrack", "id": "s.top", "kind": "video", "index": 0})],
    );
    let valid = proposal(&project, vec![title("t", "s.top")]).unwrap();
    assert!(valid.notes.is_empty());
    assert_eq!(valid.transaction.commands.len(), 1);
}

#[test]
fn a_free_track_above_is_reused_before_creating_one() {
    let project = project_with(
        &["s.v2"],
        vec![json!({"type": "AddTrack", "id": "s.top", "kind": "video", "index": 0})],
    );
    let valid = proposal(&project, vec![title("t", "s.v2")]).unwrap();
    let after = applied(&project, &valid);
    assert_eq!(index_of(after.active().unwrap(), "t"), 0);
    assert_eq!(valid.transaction.commands.len(), 1, "moved, no new track");
}

#[test]
fn a_video_stacked_above_a_title_later_in_the_transaction_is_an_error_for_bob() {
    let project = project_with(&["s.v2"], vec![]);
    let error = proposal(
        &project,
        vec![
            title("t", "s.v2"),
            json!({"type": "AddTrack", "id": "ai-v", "kind": "video", "index": 0}),
            json!({"type": "AddClip", "id": "late", "media": "itw", "track": "ai-v",
                "at": 0, "duration": seconds(5)}),
        ],
    )
    .unwrap_err();
    assert!(
        error.contains("`t`") && error.contains("index: 0"),
        "{error}"
    );
}

struct Host(Project);

impl AgentHost for Host {
    fn project(&self) -> Project {
        self.0.clone()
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

#[test]
fn bob_is_told_in_the_tool_result_which_track_was_fixed() {
    let project = project_with(&["s.v2"], vec![]);
    let call = json!({
        "content": [{"type": "tool_use", "id": "t1", "name": "propose_transaction",
            "input": {"label": "Titre", "commands": [title("t", "s.v2")]}}],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 1000, "output_tokens": 60}
    });
    let config = LlmConfig {
        provider: ProviderKind::Anthropic,
        model: "bobine-agent".into(),
        base_url: String::new(),
        api_key: Some("session".into()),
        demand_id: None,
    };
    let request = AgentRequest {
        prompt: "Ajoute un titre".into(),
        language: "fr".into(),
        max_context_clips: 100,
        id_prefix: "ai-1".into(),
        ..AgentRequest::default()
    };
    let transport = Replies(RefCell::new(vec![call]), RefCell::new(Vec::new()));
    let outcome = agent::run(
        &config,
        &request,
        &Host(project.clone()),
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let valid = outcome.proposal.unwrap();
    assert!(valid.notes[0].contains("`t`"));
    let after = applied(&project, &valid);
    let seq = after.active().unwrap();
    assert!(index_of(seq, "t") < index_of(seq, "vid"));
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

#[test]
fn mcp_apply_transaction_lifts_the_title_and_says_so() {
    let project = project_with(&["s.v2"], vec![]);
    let sink = Sink::default();
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "apply_transaction",
        "arguments": {"label": "Titre", "commands": [title("t", "s.v2")]}}});
    let reply = mcp::handle(&Host(project.clone()), &sink, &message).unwrap();
    assert_eq!(reply["result"]["isError"], false);
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Tracks fixed by Bobine"), "{text}");
    let applied_tx = applied(&project, &sink.0.borrow()[0]);
    let seq = applied_tx.active().unwrap();
    assert!(index_of(seq, "t") < index_of(seq, "vid"));
}

#[test]
fn the_self_review_flags_a_layer_left_under_a_video() {
    // Une commande hors de la passe (déplacement) peut encore cacher un calque : la relecture le dit.
    let project = project_with(
        &["s.v2"],
        vec![
            json!({"type": "AddTrack", "id": "s.top", "kind": "video", "index": 0}),
            title("t", "s.top"),
        ],
    );
    let moved = Transaction {
        label: "x".into(),
        origin: Origin::Ai,
        commands: vec![
            serde_json::from_value(
                json!({"type": "MoveClip", "clip": "t", "track": "s.v2", "at": seconds(1)}),
            )
            .unwrap(),
        ],
    };
    let after = apply_transaction(&project, &moved).unwrap().project;
    let report = editor_ai::review::report(&project, &after, &|_| None);
    assert!(
        !report.contains("Hidden layers"),
        "ancien clip : rien à signaler"
    );
    let lines = editor_ai::layering::hidden_lines(
        &Project::new(ProjectId("p".into()), SequenceId("s".into())),
        &after,
    );
    assert!(lines.iter().any(|l| l.contains("`t`")), "{lines:?}");
}
