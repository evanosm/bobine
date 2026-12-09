//! Dérush par l'IA de bout en bout avec un modèle simulé (réponses enregistrées) : aucun appel
//! réseau. Les tests disent ce que le dérush garantit, quelle que soit la réponse du modèle.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{AgentHost, UiContext};
use editor_ai::derush::{self, DerushRequest};
use editor_ai::llm::{HttpRequest, LlmConfig, LlmError, ProviderKind, Transport};
use editor_ai::signals::Signals;
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::{Segment, Transcript, Word};
use editor_core::command::{Command, ImportMedia, ImportedAsset, SetMediaInfo, SetMediaRange};
use editor_core::ids::{ClipId, MediaId, ProjectId, RangeId, SequenceId};
use editor_core::model::{MediaInfo, MediaKind, MediaRange, MediaRangeKind, Project};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Origin, Rational, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

/// Deux médias de 30 s : `rush` (parlé) et `game` (sans parole).
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let mut commands = Vec::new();
    for id in ["rush", "game", "blind"] {
        commands.push(Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: MediaId(id.into()),
                path: format!("C:/rushes/{id}.mp4"),
                fingerprint: id.into(),
            }],
        }));
        commands.push(Command::SetMediaInfo(SetMediaInfo {
            media: MediaId(id.into()),
            info: MediaInfo {
                kind: MediaKind::Video,
                duration: Flicks::from_seconds(30),
                width: 1920,
                height: 1080,
                fps: Rational::new_unchecked(25, 1),
                audio_streams: 1,
            },
        }));
    }
    apply(&p, commands)
}

fn apply(project: &Project, commands: Vec<Command>) -> Project {
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands,
    };
    apply_transaction(project, &tx).unwrap().project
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
    fn signals(&self, media: &str) -> Option<Signals> {
        // Le jeu : deux changements de plan, un pic sonore net à 25 s.
        (media == "game").then(|| {
            let mut loudness = vec![-30.0f32; 30];
            loudness[25] = -18.0;
            Signals {
                duration: 30.0,
                shots: vec![10.0, 20.0],
                loudness,
                ..Signals::default()
            }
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

fn submit(decisions: Value) -> Value {
    json!({
        "content": [{"type": "tool_use", "id": "t1", "name": "submit_derush",
            "input": {"decisions": decisions}}],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 2000, "output_tokens": 300}
    })
}

fn request(media: &[&str]) -> DerushRequest {
    DerushRequest {
        media: media.iter().map(|m| m.to_string()).collect(),
        intent: "pub de 30 s".into(),
        language: "fr".into(),
        id_prefix: "ai-1".into(),
        watch: false,
    }
}

/// Les plages posées par la proposition, après application.
fn ranges_after(project: &Project, out: &derush::DerushOutcome, media: &str) -> Vec<MediaRange> {
    let applied = apply_transaction(project, &out.proposal.transaction)
        .unwrap()
        .project;
    applied
        .asset(&MediaId(media.into()))
        .unwrap()
        .ranges
        .clone()
}

fn at(seconds: f64) -> Flicks {
    Flicks((seconds * FLICKS_PER_SECOND as f64).round() as i64)
}

fn by_id<'a>(ranges: &'a [MediaRange], id: &str) -> &'a MediaRange {
    ranges.iter().find(|r| r.id.0 == id).unwrap()
}

#[test]
fn takes_of_one_line_are_grouped_and_only_the_chosen_one_is_kept() {
    let host = Host { project: project() };
    let transport = recorded(vec![submit(json!([
        {"group": "g1", "state": "keep", "pick": "m2", "reason": "Prise fluide et entière"},
        {"group": "g3", "state": "keep", "pick": "m4", "reason": "La promesse"}
    ]))]);
    let mut steps = Vec::new();
    let out = derush::run(
        &config(),
        &request(&["rush"]),
        &host,
        &transport,
        &mut |s| steps.push(s.to_string()),
    )
    .unwrap();
    assert_eq!(steps, ["measure", "moments", "sort"]);
    // Trois phrases, plus les deux passages sans parole de plus de 3 s (après la 2e prise, à la
    // fin) : jamais supposés vides, oubliés par le modèle donc « à voir ».
    assert_eq!(
        (out.moments, out.kept, out.maybe, out.rejected),
        (5, 2, 2, 1)
    );
    let sent = transport.requests.borrow()[0].body.to_string();
    assert!(sent.contains("g1 (2 variants)"), "{sent}");
    assert!(sent.contains("pub de 30 s"));
    let ranges = ranges_after(&host.project, &out, "rush");
    let (first, second) = (by_id(&ranges, "ai-1-m1"), by_id(&ranges, "ai-1-m2"));
    assert_eq!(first.kind, MediaRangeKind::Rejected);
    assert_eq!(second.kind, MediaRangeKind::Favorite);
    assert_eq!(second.label, "Prise fluide et entière");
    assert_eq!(first.group, second.group, "variantes d'un même moment");
    assert!(first.group.is_some() && ranges.iter().all(|r| r.by_ai));
    assert_eq!(
        by_id(&ranges, "ai-1-m4").group,
        None,
        "un moment sans variante"
    );
    // Bornes sur les mots : 0,15 s avant le premier mot, jamais avant 0.
    assert_eq!(second.start, at(6.85));
}

#[test]
fn a_group_forgotten_by_the_model_is_to_review_with_the_best_measured_take() {
    let host = Host { project: project() };
    let transport = recorded(vec![submit(json!([
        {"group": "g3", "state": "reject", "pick": "m4", "reason": "Hors sujet"}
    ]))]);
    let out = derush::run(
        &config(),
        &request(&["rush"]),
        &host,
        &transport,
        &mut |_| {},
    )
    .unwrap();
    let ranges = ranges_after(&host.project, &out, "rush");
    let chosen = by_id(&ranges, "ai-1-m2");
    assert_eq!(
        chosen.kind,
        MediaRangeKind::Maybe,
        "jamais écarté par défaut"
    );
    assert_eq!(
        by_id(&ranges, "ai-1-m1").kind,
        MediaRangeKind::Rejected,
        "la prise qui bégaie n'est pas la meilleure mesurée"
    );
    assert_eq!(by_id(&ranges, "ai-1-m4").kind, MediaRangeKind::Rejected);
}

#[test]
fn a_video_without_speech_is_cut_into_shots_and_peaks() {
    let host = Host { project: project() };
    let transport = recorded(vec![submit(json!([
        {"group": "g1", "state": "reject", "pick": "m1", "reason": "Plan vide"},
        {"group": "g4", "state": "reject", "pick": "m4", "reason": "Rien ne se passe"}
    ]))]);
    let out = derush::run(
        &config(),
        &request(&["game"]),
        &host,
        &transport,
        &mut |_| {},
    )
    .unwrap();
    let sent = transport.requests.borrow()[0].body.to_string();
    assert!(sent.contains("no speech") && !sent.contains(" speech flu "));
    assert!(
        sent.contains(" shot ") && sent.contains(" sound "),
        "{sent}"
    );
    let ranges = ranges_after(&host.project, &out, "game");
    // Plans 0-10, 10-20, 20-23, pic 23-28, 28-30 : bords de plan rentrés de 0,25 s.
    assert_eq!(ranges.len(), 5);
    assert_eq!(ranges[0].end, at(9.75));
    assert_eq!(ranges[1].start, at(10.25));
    let peak = ranges
        .iter()
        .find(|r| r.start == Flicks::from_seconds(23))
        .unwrap();
    assert_eq!(peak.end, Flicks::from_seconds(28));
    assert_eq!(peak.id.0, "ai-1-m4");
    assert_eq!(
        peak.kind,
        MediaRangeKind::Maybe,
        "un pic net écarté par le modèle passe à voir"
    );
    assert_eq!(ranges[0].kind, MediaRangeKind::Rejected);
    assert_eq!(
        ranges[4].kind,
        MediaRangeKind::Maybe,
        "oublié par le modèle"
    );
}

#[test]
fn hand_ranges_are_never_touched_and_earlier_ai_ranges_are_replaced() {
    let mut project = project();
    let range = |id: &str, kind, by_ai| {
        Command::SetMediaRange(SetMediaRange {
            media: MediaId("rush".into()),
            id: RangeId(id.into()),
            kind,
            start: Flicks::from_seconds(20),
            end: Flicks::from_seconds(25),
            label: Some("à moi".into()),
            group: None,
            by_ai,
        })
    };
    project = apply(
        &project,
        vec![
            range("hand", MediaRangeKind::Favorite, false),
            range("old", MediaRangeKind::Rejected, true),
        ],
    );
    let host = Host {
        project: project.clone(),
    };
    let transport = recorded(vec![submit(json!([]))]);
    let out = derush::run(
        &config(),
        &request(&["rush"]),
        &host,
        &transport,
        &mut |_| {},
    )
    .unwrap();
    let commands = &out.proposal.transaction.commands;
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, Command::RemoveMediaRange(r) if r.id.0 == "old"))
    );
    assert!(!commands.iter().any(|c| match c {
        Command::RemoveMediaRange(r) => r.id.0 == "hand",
        Command::SetMediaRange(r) => r.id.0 == "hand",
        _ => false,
    }));
    let ranges = ranges_after(&project, &out, "rush");
    let hand = by_id(&ranges, "hand");
    assert_eq!(
        (hand.kind, hand.label.as_str(), hand.by_ai),
        (MediaRangeKind::Favorite, "à moi", false)
    );
    assert!(!ranges.iter().any(|r| r.id.0 == "old"));
}

#[test]
fn a_reply_citing_an_unknown_variant_is_refused_and_the_model_fixes_it() {
    let host = Host { project: project() };
    let transport = recorded(vec![
        submit(json!([{"group": "g1", "state": "keep", "pick": "m3", "reason": "x"}])),
        submit(json!([{"group": "g1", "state": "keep", "pick": "m2", "reason": "Fluide"}])),
    ]);
    let out = derush::run(
        &config(),
        &request(&["rush"]),
        &host,
        &transport,
        &mut |_| {},
    )
    .unwrap();
    let refusal = transport.requests.borrow()[1].body.to_string();
    assert!(refusal.contains("is not one of its variants"), "{refusal}");
    assert_eq!(out.kept, 1);
}

#[test]
fn the_selection_lays_kept_moments_end_to_end_with_their_reasons() {
    let host = Host { project: project() };
    let transport = recorded(vec![submit(json!([
        {"group": "g1", "state": "keep", "pick": "m2", "reason": "Prise fluide"},
        {"group": "g3", "state": "keep", "pick": "m4", "reason": "La promesse"}
    ]))]);
    let out = derush::run(
        &config(),
        &request(&["rush"]),
        &host,
        &transport,
        &mut |_| {},
    )
    .unwrap();
    let logged = apply_transaction(&host.project, &out.proposal.transaction)
        .unwrap()
        .project;
    let selection = derush::selection(&logged, &["rush".into()], "ai-2", "Sélection").unwrap();
    let after = apply_transaction(&logged, &selection.transaction)
        .unwrap()
        .project;
    let sequence = after.active().unwrap();
    assert_eq!(sequence.name, "Sélection");
    let clips: Vec<_> = sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.media().is_some_and(|m| m.0 == "rush"))
        .filter(|c| !c.id.0.ends_with(".a1"))
        .collect();
    assert_eq!(clips.len(), 2, "un clip par moment gardé");
    let labels: Vec<&str> = sequence.markers.iter().map(|m| m.label.as_str()).collect();
    assert_eq!(labels, ["Prise fluide", "La promesse"]);
    assert!(sequence.markers.iter().all(|m| m.duration > Flicks::ZERO));
    assert_eq!(
        sequence.markers[1].time, sequence.markers[0].duration,
        "bout à bout"
    );
}

#[test]
fn nothing_kept_gives_no_selection() {
    let project = project();
    assert!(derush::selection(&project, &["rush".into()], "ai-2", "Sélection").is_err());
}

#[test]
fn the_estimate_adds_the_video_model_only_when_allowed_to_watch() {
    let project = project();
    let media = vec!["rush".to_string(), "game".to_string()];
    let without = derush::estimate(&project, &media, false);
    let with = derush::estimate(&project, &media, true);
    assert!(without > 0.0 && with > without);
    assert!(
        without < 0.05,
        "une minute de rushes coûte quelques centimes"
    );
}

#[test]
fn a_media_with_nothing_measured_is_never_cut_into_blind_slices() {
    let host = Host { project: project() };
    // Ni mots, ni signaux, ni dossier : aucun appel au modèle, aucune tranche à l'aveugle.
    let transport = recorded(vec![]);
    let alone = derush::run(
        &config(),
        &request(&["blind"]),
        &host,
        &transport,
        &mut |_| {},
    );
    assert!(alone.unwrap_err().starts_with("no moment found"));
    assert!(transport.requests.borrow().is_empty());

    let transport = recorded(vec![submit(json!([]))]);
    let out = derush::run(
        &config(),
        &request(&["game", "blind"]),
        &host,
        &transport,
        &mut |_| {},
    )
    .unwrap();
    assert!(ranges_after(&host.project, &out, "blind").is_empty());
    assert!(!ranges_after(&host.project, &out, "game").is_empty());
}
