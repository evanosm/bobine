//! Kit de marque (2026-11-30) : `apply_preset` `brand.*` pose filigrane, carte de fin et style
//! des textes depuis le kit du compte ; le logo est importé par Rust, jamais par Bob. Aucun réseau.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentHost, AgentRequest, UiContext, ValidProposal};
use editor_ai::brand::{END_CARD_TRACK, WATERMARK_TRACK};
use editor_ai::llm::{HttpRequest, LlmConfig, LlmError, ProviderKind, Transport};
use editor_ai::mcp::{self, TransactionSink, TransactionStatus};
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::Transcript;
use editor_core::brand::{BrandKit, BrandLogo, Corner, WatermarkKind};
use editor_core::command::Command;
use editor_core::ids::{ClipId, ProjectId, SequenceId};
use editor_core::model::{ClipSource, MediaInfo, MediaKind, Project};
use editor_core::{Flicks, Origin, Rational, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

fn seconds(s: i64) -> i64 {
    s * 705_600_000
}

/// Une vidéo de 10 s et un titre sur la séquence de 1920 × 1080.
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let commands = vec![
        json!({"type": "ImportMedia", "assets": [{"id": "itw", "path": "/rushes/a.mp4",
            "fingerprint": "itw"}]}),
        json!({"type": "SetMediaInfo", "media": "itw", "info": {"kind": "video",
            "duration": seconds(60), "width": 1920, "height": 1080,
            "fps": {"num": 30, "den": 1}, "audio_streams": 0}}),
        json!({"type": "AddClip", "id": "vid", "media": "itw", "track": "s.v1",
            "at": 0, "duration": seconds(10)}),
        json!({"type": "AddTrack", "id": "titles", "kind": "video", "index": 0}),
        json!({"type": "AddTextClip", "id": "t1", "track": "titles", "at": seconds(1),
            "duration": seconds(3), "text": "Bonjour"}),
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

fn kit() -> BrandKit {
    let mut kit = BrandKit::new("k1".into(), "Le Média".into());
    kit.logo = Some(BrandLogo {
        path: "/data/brand/logo.png".into(),
        fingerprint: "logo123".into(),
        info: MediaInfo {
            kind: MediaKind::Image,
            duration: Flicks::ZERO,
            width: 400,
            height: 200,
            fps: Rational { num: 25, den: 1 },
            audio_streams: 0,
        },
        vector: None,
    });
    kit.font = "Anton".into();
    kit.colors.text = "#FAFAFA".into();
    kit.watermark.enabled = true;
    kit.watermark.corner = Corner::BottomRight;
    kit.end_card.enabled = true;
    kit.end_card.text = "Abonnez-vous".into();
    kit.end_card.duration_ms = 2_000;
    kit
}

fn applied(project: &Project, valid: &ValidProposal) -> Project {
    apply_transaction(project, &valid.transaction)
        .unwrap()
        .project
}

#[test]
fn applying_the_kit_imports_its_logo_and_places_watermark_end_card_and_title_style() {
    let before = project();
    let (valid, text) = agent::propose_brand(
        &before,
        &json!({"label": "Kit", "preset": "brand.apply"}),
        &kit(),
        "apply",
        "x1",
    )
    .unwrap();
    assert!(text.contains("watermark"), "{text}");
    let after = applied(&before, &valid);
    // Le logo vient du kit (chemin gardé par l'app).
    let logo = after
        .media
        .iter()
        .find(|m| m.path == "/data/brand/logo.png")
        .unwrap();
    assert!(logo.info.is_some());
    let seq = after.active().unwrap();
    let mark = seq
        .tracks
        .iter()
        .find(|t| t.name == WATERMARK_TRACK)
        .unwrap();
    let clip = &mark.clips[0];
    assert_eq!(clip.media(), Some(&logo.id));
    assert_eq!(clip.timeline_start, Flicks::ZERO);
    assert_eq!(clip.end(), Flicks(seconds(10)));
    // Coin bas droit : à droite et en bas du centre.
    let position = match &clip.props.transform.position {
        editor_core::model::Animatable::Static(p) => *p,
        _ => panic!("static position"),
    };
    assert!(position.x > 0.0 && position.y > 0.0, "{position:?}");
    // Carte de fin après le dernier clip, 2 s.
    let card = seq
        .tracks
        .iter()
        .find(|t| t.name == END_CARD_TRACK)
        .unwrap();
    assert_eq!(card.clips[0].timeline_start, Flicks(seconds(10)));
    assert_eq!(card.clips[0].end(), Flicks(seconds(12)));
    // Le titre prend la police et la couleur du kit.
    let title = seq
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.id.0 == "t1")
        .unwrap();
    let ClipSource::Text(text) = &title.source else {
        panic!("text")
    };
    assert_eq!(text.style.font_family, "Anton");
}

#[test]
fn applying_the_kit_twice_replaces_its_tracks_instead_of_stacking_them() {
    let before = project();
    let input = json!({"preset": "brand.apply"});
    let (first, _) = agent::propose_brand(&before, &input, &kit(), "apply", "x1").unwrap();
    let once = applied(&before, &first);
    let (second, _) = agent::propose_brand(&once, &input, &kit(), "apply", "x2").unwrap();
    let twice = applied(&once, &second);
    let seq = twice.active().unwrap();
    let count = |name: &str| seq.tracks.iter().filter(|t| t.name == name).count();
    assert_eq!(count(WATERMARK_TRACK), 1);
    assert_eq!(count(END_CARD_TRACK), 1);
    // Le logo déjà importé est repris, pas réimporté.
    assert_eq!(
        twice
            .media
            .iter()
            .filter(|m| m.path == "/data/brand/logo.png")
            .count(),
        1
    );
    // La carte de fin reste après la vidéo, pas après l'ancienne carte.
    let card = seq
        .tracks
        .iter()
        .find(|t| t.name == END_CARD_TRACK)
        .unwrap();
    assert_eq!(card.clips[0].timeline_start, Flicks(seconds(10)));
}

#[test]
fn a_text_watermark_needs_no_logo() {
    let mut kit = kit();
    kit.logo = None;
    kit.watermark.kind = WatermarkKind::Text;
    kit.watermark.text = "@lemedia".into();
    let before = project();
    let (valid, _) = agent::propose_brand(&before, &json!({}), &kit, "watermark", "x1").unwrap();
    let after = applied(&before, &valid);
    assert_eq!(after.media.len(), before.media.len());
    let seq = after.active().unwrap();
    let mark = seq
        .tracks
        .iter()
        .find(|t| t.name == WATERMARK_TRACK)
        .unwrap();
    assert!(matches!(mark.clips[0].source, ClipSource::Text(_)));
}

#[test]
fn bob_still_cannot_import_a_file_himself() {
    let error = agent::validate_proposal(
        &project(),
        &json!({"label": "x", "commands": [{"type": "ImportMedia", "assets": [{"id": "m",
            "path": "/data/brand/logo.png", "fingerprint": "logo123"}]}]}),
    )
    .unwrap_err();
    assert!(error.contains("not allowed"), "{error}");
}

#[test]
fn captions_without_a_look_take_the_look_of_the_kit() {
    let mut kit = kit();
    kit.captions_look = Some("news".into());
    let input = agent::with_brand_look(&json!({"label": "x"}), Some(&kit));
    assert_eq!(input["look"], "news");
    // Un look choisi par Bob reste le sien.
    let input = agent::with_brand_look(&json!({"look": "pill"}), Some(&kit));
    assert_eq!(input["look"], "pill");
}

struct Host(Project, Option<BrandKit>);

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
    fn brand_kit(&self) -> Option<BrandKit> {
        self.1.clone()
    }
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
fn an_mcp_client_reads_the_kit_in_one_line_and_applies_it() {
    let host = Host(project(), Some(kit()));
    let sink = Sink::default();
    let reply = call(&host, &sink, "get_brand_kit", json!({}));
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("Brand kit: \"Le Média\", logo 400x200"),
        "{text}"
    );
    let reply = call(
        &host,
        &sink,
        "apply_preset",
        json!({"label": "Kit", "preset": "brand.apply"}),
    );
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    assert_eq!(sink.0.borrow().len(), 1);
}

#[test]
fn without_a_kit_the_brand_preset_says_where_to_set_one() {
    let host = Host(project(), None);
    let sink = Sink::default();
    let reply = call(
        &host,
        &sink,
        "apply_preset",
        json!({"label": "Kit", "preset": "brand.apply"}),
    );
    assert_eq!(reply["result"]["isError"], true);
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Settings"), "{text}");
    let reply = call(&host, &sink, "get_brand_kit", json!({}));
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("No brand kit"), "{text}");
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

/// Le corps de la première requête envoyée à Bob pour ce projet et ce kit.
fn first_request(kit: Option<BrandKit>) -> String {
    let reply = json!({"content": [{"type": "text", "text": "Ok."}], "stop_reason": "end_turn",
        "usage": {"input_tokens": 1000, "output_tokens": 5}});
    let config = LlmConfig {
        provider: ProviderKind::Anthropic,
        model: "bobine-agent".into(),
        base_url: String::new(),
        api_key: Some("session".into()),
        demand_id: None,
    };
    let request = AgentRequest {
        prompt: "Mets ma marque".into(),
        language: "fr".into(),
        max_context_clips: 100,
        id_prefix: "ai-1".into(),
        ..AgentRequest::default()
    };
    let transport = Replies(RefCell::new(vec![reply]), RefCell::new(Vec::new()));
    agent::run(
        &config,
        &request,
        &Host(project(), kit),
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    transport.1.borrow()[0].clone()
}

#[test]
fn bob_reads_the_active_kit_in_one_line_of_the_editor_state() {
    let body = first_request(Some(kit()));
    assert!(
        body.contains(r#"\"brand\":\"\\\"Le Média\\\", logo 400x200"#),
        "{body}"
    );
    // Sans kit, rien de plus dans la requête.
    assert!(!first_request(None).contains(r#"\"brand\""#));
    let tools = agent::tool_definitions();
    let preset = tools.iter().find(|t| t.name == "apply_preset").unwrap();
    assert!(
        preset
            .description
            .contains("`brand.apply|watermark|end_card|text`")
    );
}

#[test]
fn the_kit_restyles_caption_tracks_with_its_font_text_color_and_accent() {
    let before = project();
    let word = |text: &str, start: f64, end: f64| editor_ai::transcript::Word {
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
    let (captions, _) =
        agent::propose_captions(&before, &json!({"look": "karaoke"}), "c1", &|_| {
            Some(words.clone())
        })
        .unwrap();
    let with_captions = applied(&before, &captions);
    let mut kit = kit();
    kit.colors.accent = "#E0303F".into();
    let (valid, _) = agent::propose_brand(&with_captions, &json!({}), &kit, "text", "x1").unwrap();
    let after = applied(&with_captions, &valid);
    let caption = after
        .active()
        .unwrap()
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find_map(|c| match &c.source {
            ClipSource::Text(t) if t.caption.is_some() => Some(t.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(caption.style.font_family, "Anton");
    let highlight = caption.caption.unwrap().highlight.unwrap();
    assert_eq!(highlight.color, "#E0303F");
}

#[test]
fn an_svg_logo_is_imported_as_a_vector_media_and_watermarked() {
    let mut kit = kit();
    let logo = kit.logo.as_mut().unwrap();
    logo.path = "/data/brand/logo.svg".into();
    logo.vector = Some(editor_core::svg::VectorInfo {
        nodes: 12,
        group_depth: 2,
        layers: 1,
    });
    let before = project();
    let (valid, _) = agent::propose_brand(&before, &json!({}), &kit, "watermark", "x1").unwrap();
    let after = applied(&before, &valid);
    let media = after
        .media
        .iter()
        .find(|m| m.path == "/data/brand/logo.svg")
        .unwrap();
    assert_eq!(media.vector.map(|v| v.nodes), Some(12));
    let seq = after.active().unwrap();
    let mark = seq
        .tracks
        .iter()
        .find(|t| t.name == WATERMARK_TRACK)
        .unwrap();
    assert_eq!(mark.clips[0].media(), Some(&media.id));
}
