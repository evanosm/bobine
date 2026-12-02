//! `draw` (2026-12-01) : Bob écrit un SVG, Rust le convertit en formes et textes natifs dans UN
//! groupe au-dessus de la vidéo, validé par `validate_proposal` puis appliqué en une étape
//! d'annulation. Un SVG hostile est refusé ou nettoyé, jamais importé. Aucun réseau.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentHost, UiContext, ValidProposal};
use editor_ai::mcp::{self, TransactionSink, TransactionStatus};
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::Transcript;
use editor_core::command::Command;
use editor_core::editor::Editor;
use editor_core::ids::{ClipId, ProjectId, SequenceId};
use editor_core::model::{Animatable, ClipSource, Project};
use editor_core::shapes::{ShapeGeometry, ShapePaint};
use editor_core::{Flicks, Origin, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

fn seconds(s: i64) -> i64 {
    s * 705_600_000
}

/// Une séquence 1920 × 1080 à 30 i/s avec une vidéo de 20 s.
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let commands = vec![
        json!({"type": "SetSequenceSettings", "fps": {"num": 30, "den": 1}}),
        json!({"type": "ImportMedia", "assets": [{"id": "itw", "path": "C:/rushes/itw.mp4",
            "fingerprint": "itw"}]}),
        json!({"type": "SetMediaInfo", "media": "itw", "info": {"kind": "video",
            "duration": seconds(60), "width": 1920, "height": 1080,
            "fps": {"num": 30, "den": 1}, "audio_streams": 0}}),
        json!({"type": "AddClip", "id": "itw1", "media": "itw", "track": "s.v1", "at": 0,
            "source_in": 0, "duration": seconds(20)}),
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

const DIAGRAM: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">
    <rect x="10" y="10" width="60" height="40" rx="6" fill="#FFD400"/>
    <circle cx="160" cy="30" r="20" fill="#2D6CFF" stroke="#FFFFFF" stroke-width="2"/>
    <path d="M70 30 C100 0 120 60 140 30" fill="none" stroke="#FFFFFF" stroke-width="3"/>
    <text x="100" y="90" font-family="Anton" font-size="16" fill="#FFFFFF" text-anchor="middle">+42 %</text>
</svg>"##;

fn draw(input: Value) -> Result<(ValidProposal, String), String> {
    agent::propose_drawing(&project(), &input, "ai-1", Flicks(0))
}

fn commands(valid: &ValidProposal) -> Vec<Value> {
    serde_json::to_value(&valid.transaction.commands)
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn of_type<'a>(commands: &'a [Value], kind: &str) -> Vec<&'a Value> {
    commands.iter().filter(|c| c["type"] == kind).collect()
}

#[test]
fn a_simple_svg_becomes_native_shapes_and_a_text_in_one_group() {
    let (valid, text) =
        draw(json!({"label": "Schéma", "svg": DIAGRAM, "at_f": 30, "duration_f": 90})).unwrap();
    let c = commands(&valid);
    assert_eq!(of_type(&c, "AddShape").len(), 3, "{c:#?}");
    assert_eq!(of_type(&c, "AddTextClip").len(), 1);
    let groups = of_type(&c, "AddGroup");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["clips"].as_array().unwrap().len(), 4);
    assert!(of_type(&c, "ImportMedia").is_empty());
    assert!(text.contains("3 shape(s), 1 text(s)"), "{text}");
    // Toutes les pistes du dessin au-dessus de tout.
    assert!(of_type(&c, "AddTrack").iter().all(|t| t["index"] == 0));

    // Une étape d'annulation ; les éléments sont des formes et un texte, enfants du groupe.
    let before = project();
    let mut editor = Editor::new(before.clone());
    editor.dispatch(&valid.transaction).unwrap();
    let after = editor.project().clone();
    editor.undo().unwrap();
    assert_eq!(editor.project(), &before);
    let sequence = after.active().unwrap();
    let clips: Vec<_> = sequence.tracks.iter().flat_map(|t| &t.clips).collect();
    let group = clips.iter().find(|c| c.id.0 == "ai-1-draw").unwrap();
    assert!(matches!(group.source, ClipSource::Group(_)));
    assert_eq!(group.timeline_start, Flicks(seconds(1)));
    let children: Vec<_> = clips
        .iter()
        .filter(|c| c.props.parent.as_ref().is_some_and(|p| p.0 == "ai-1-draw"))
        .collect();
    assert_eq!(children.len(), 4);
    // La courbe garde ses poignées (relatives au point), le texte sa police embarquée.
    let curve = children
        .iter()
        .find_map(|c| match &c.source {
            ClipSource::Shape(s) if s.fill.is_none() => Some(s.clone()),
            _ => None,
        })
        .unwrap();
    let ShapeGeometry::Path {
        path: Animatable::Static(path),
    } = &curve.geometry
    else {
        panic!("{curve:?}");
    };
    assert!(!path.closed);
    assert!(
        path.points
            .iter()
            .any(|p| p.out_handle.x != 0.0 || p.in_handle.x != 0.0)
    );
    let label = children
        .iter()
        .find_map(|c| match &c.source {
            ClipSource::Text(t) => Some(t.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(label.text, "+42 %");
    assert_eq!(label.style.font_family, "Anton");
}

#[test]
fn the_drawing_fills_the_place_asked_in_the_frame() {
    // viewBox 100 × 50 posé à gauche (x = 0,25), large d'une moitié de cadre : 960 px.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50">
        <rect width="100" height="50" fill="#FF0000" stroke="#000" stroke-width="2"/></svg>"##;
    let (valid, _) = draw(json!({"label": "Bloc", "svg": svg,
        "place": {"x": 0.25, "y": 0.5, "width": 0.5}}))
    .unwrap();
    let c = commands(&valid);
    let shape = of_type(&c, "AddShape")[0];
    assert!(
        (shape["position"]["x"].as_f64().unwrap() + 480.0).abs() < 0.5,
        "{shape}"
    );
    assert!(shape["position"]["y"].as_f64().unwrap().abs() < 0.5);
    let xs: Vec<f64> = shape["shape"]["geometry"]["path"]["value"]["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["position"]["x"].as_f64().unwrap())
        .collect();
    let width =
        xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min);
    assert!((width - 960.0).abs() < 0.5, "{width}");
    // Le contour suit l'échelle : 2 unités × 9,6.
    assert!((shape["shape"]["stroke"]["width"]["value"].as_f64().unwrap() - 19.2).abs() < 0.01);
}

#[test]
fn a_hostile_svg_is_refused_or_cleaned_without_importing_anything() {
    // Trop gros.
    let huge = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\">{}</svg>",
        "<rect width=\"1\" height=\"1\"/>".repeat(2000)
    );
    assert!(
        draw(json!({"label": "x", "svg": huge}))
            .unwrap_err()
            .contains("too large")
    );
    // Entités qui explosent (« billion laughs »).
    let bomb = r#"<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY a "aaaaaaaaaa">
        <!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;"><!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;">
        <!ENTITY d "&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;"><!ENTITY e "&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;">]>
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><text>&e;&e;&e;&e;</text></svg>"#;
    assert!(draw(json!({"label": "x", "svg": bomb})).is_err());
    // Images (externe, fichier, incrustée), script, filtre : seule la forme reste.
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let mixed = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 100 100">
        <script>alert(1)</script>
        <image href="https://example.com/a.png" width="10" height="10"/>
        <image xlink:href="file:///etc/passwd" width="10" height="10"/>
        <image href="data:image/png;base64,{png}" width="10" height="10"/>
        <filter id="f"><feGaussianBlur stdDeviation="3"/></filter>
        <rect x="20" y="20" width="60" height="60" fill="#00FF00" filter="url(#f)"/>
        </svg>"##
    );
    let (valid, text) = draw(json!({"label": "x", "svg": mixed})).unwrap();
    let c = commands(&valid);
    assert_eq!(of_type(&c, "AddShape").len(), 1, "{c:#?}");
    assert!(of_type(&c, "ImportMedia").is_empty() && of_type(&c, "AddClip").is_empty());
    assert!(text.contains("images are not drawn"), "{text}");
    assert!(text.contains("filters"), "{text}");
    // Rien à dessiner, ou pas un SVG.
    assert!(
        draw(json!({"label": "x", "svg": "<svg xmlns=\"http://www.w3.org/2000/svg\"/>"})).is_err()
    );
    assert!(draw(json!({"label": "x", "svg": "hello"})).is_err());
}

#[test]
fn an_unsupported_gradient_becomes_its_first_color_and_a_ring_is_left_out() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
        <defs><pattern id="p" width="4" height="4"><rect width="2" height="2"/></pattern>
        <linearGradient id="g" gradientTransform="skewX(30)">
            <stop offset="0" stop-color="#112233"/><stop offset="1" stop-color="#FFFFFF"/>
        </linearGradient></defs>
        <rect width="40" height="40" fill="url(#g)"/>
        <path d="M60 50 a20 20 0 1 0 40 0 a20 20 0 1 0 -40 0 M70 50 a10 10 0 1 0 20 0 a10 10 0 1 0 -20 0" fill="#FF0000" fill-rule="evenodd"/>
        </svg>"##;
    let (valid, text) = draw(json!({"label": "x", "svg": svg})).unwrap();
    let c = commands(&valid);
    let shapes = of_type(&c, "AddShape");
    assert_eq!(shapes.len(), 1, "{c:#?}");
    let fill: ShapePaint = serde_json::from_value(shapes[0]["shape"]["fill"].clone()).unwrap();
    assert_eq!(
        fill,
        ShapePaint::Solid {
            color: "#112233".into()
        }
    );
    assert!(
        text.contains("first color") && text.contains("holes"),
        "{text}"
    );
}

#[test]
fn a_drawing_can_enter_with_a_preset_and_unknown_presets_are_refused() {
    let (valid, text) =
        draw(json!({"label": "Schéma", "svg": DIAGRAM, "animate": "pop_in"})).unwrap();
    let c = commands(&valid);
    assert!(!of_type(&c, "SetKeyframe").is_empty(), "{c:#?}");
    assert!(text.contains("ai-1-draw"), "{text}");
    let (valid, _) = draw(json!({"label": "Schéma", "svg": DIAGRAM, "animate": "draw"})).unwrap();
    assert!(!of_type(&commands(&valid), "SetKeyframe").is_empty());
    let err = draw(json!({"label": "x", "svg": DIAGRAM, "animate": "camera.shake"})).unwrap_err();
    assert!(err.contains("entry preset"), "{err}");
}

#[test]
fn the_visual_self_review_looks_at_the_drawing() {
    let before = project();
    let (valid, _) = draw(json!({"label": "Schéma", "svg": DIAGRAM, "at_f": 60})).unwrap();
    let after = apply_transaction(&before, &valid.transaction)
        .unwrap()
        .project;
    let times = editor_ai::review::look_times(&before, &after);
    assert!(!times.is_empty());
    assert!(times.iter().all(|t| *t >= Flicks(seconds(2))), "{times:?}");
}

struct Host;

impl AgentHost for Host {
    fn project(&self) -> Project {
        project()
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

#[derive(Default)]
struct Sink {
    applied: RefCell<Vec<ValidProposal>>,
}

impl TransactionSink for Sink {
    fn apply(&self, proposal: ValidProposal) -> Result<String, String> {
        self.applied.borrow_mut().push(proposal);
        Ok("t1".into())
    }
    fn status(&self, _id: &str) -> Option<TransactionStatus> {
        None
    }
}

#[test]
fn mcp_draw_is_listed_and_applied_directly() {
    let sink = Sink::default();
    let rpc = |method: &str, params: Value| json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params});
    let tools = mcp::handle(&Host, &sink, &rpc("tools/list", json!({}))).unwrap();
    assert!(
        tools["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "draw"
                && t["description"]
                    .as_str()
                    .unwrap()
                    .contains("applied immediately"))
    );
    let reply = mcp::handle(
        &Host,
        &sink,
        &rpc(
            "tools/call",
            json!({"name": "draw", "arguments": {"label": "x", "svg": DIAGRAM}}),
        ),
    )
    .unwrap();
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    assert_eq!(sink.applied.borrow().len(), 1);
}

// --- `svg.decompose` (2026-12-02) : Bob sépare un SVG en calques ---------------------------

/// Le projet de base plus un SVG de 2 calques posé sur une piste au-dessus.
fn svg_project() -> Project {
    let commands = [
        json!({"type": "ImportMedia", "assets": [{"id": "logo", "path": "C:/art/logo.svg",
            "fingerprint": "logo"}]}),
        json!({"type": "SetMediaInfo", "media": "logo", "info": {"kind": "image",
            "duration": 0, "width": 400, "height": 200, "fps": {"num": 30, "den": 1},
            "audio_streams": 0}}),
        json!({"type": "SetMediaVector", "media": "logo",
            "vector": {"nodes": 6, "group_depth": 1, "layers": 2}}),
        json!({"type": "AddTrack", "id": "s.v2", "kind": "video", "index": 0}),
        json!({"type": "AddClip", "id": "logo1", "media": "logo", "track": "s.v2", "at": 0,
            "duration": seconds(5)}),
    ];
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: commands
            .into_iter()
            .map(|c| serde_json::from_value::<Command>(c).unwrap())
            .collect(),
    };
    apply_transaction(&project(), &tx).unwrap().project
}

/// Ce que l'app construit en lisant le fichier (simplifié) : un clip par calque.
fn decomposition() -> Vec<Value> {
    vec![
        json!({"type": "SetSvgLayer", "clip": "logo1", "layer": 0}),
        json!({"type": "AddTrack", "id": "s.v3", "kind": "video", "index": 0}),
        json!({"type": "AddClip", "id": "logo2", "media": "logo", "track": "s.v3", "at": 0,
            "duration": seconds(5)}),
        json!({"type": "SetSvgLayer", "clip": "logo2", "layer": 1}),
    ]
}

struct SvgHost;

impl AgentHost for SvgHost {
    fn project(&self) -> Project {
        svg_project()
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
    fn decompose_svg(&self, _project: &Project, clip: &ClipId) -> Result<Vec<Command>, String> {
        if clip.0 != "logo1" {
            return Err("not a whole SVG clip (or already one layer)".into());
        }
        Ok(decomposition()
            .into_iter()
            .map(|c| serde_json::from_value(c).unwrap())
            .collect())
    }
}

#[test]
fn bob_splits_an_svg_into_layers_built_by_the_app_but_never_writes_a_layer_himself() {
    let (valid, text) = agent::propose_any_preset(
        &SvgHost,
        &json!({"preset": "svg.decompose", "clips": ["logo1"]}),
        "b1",
    )
    .unwrap();
    assert!(text.contains("2 layer(s)"), "{text}");
    assert_eq!(of_type(&commands(&valid), "SetSvgLayer").len(), 2);

    // Les mêmes commandes écrites par Bob : refusées (il ne lit pas le fichier).
    let error = agent::validate_proposal(
        &svg_project(),
        &json!({"label": "x", "commands": decomposition()}),
    )
    .unwrap_err();
    assert!(error.contains("not allowed"), "{error}");

    // Un clip qui n'est pas un SVG entier : l'erreur de l'hôte revient à Bob.
    let error = agent::propose_any_preset(
        &SvgHost,
        &json!({"preset": "svg.decompose", "clips": ["itw1"]}),
        "b1",
    )
    .unwrap_err();
    assert!(error.contains("not a whole SVG"), "{error}");
}
