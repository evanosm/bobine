//! Bob et le MCP font la 0.6 en langage naturel (lot 0.6-E) : pour chaque phrase d'exemple de
//! la conception, le modèle simulé appelle `apply_preset` et Rust construit UNE transaction
//! (une étape d'annulation, ids créés préfixés). Aucun appel réseau.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentHost, AgentRequest, UiContext, ValidProposal};
use editor_ai::llm::{HttpRequest, LlmConfig, LlmError, ProviderKind, Transport};
use editor_ai::mcp::{self, TransactionSink, TransactionStatus};
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::Transcript;
use editor_core::command::Command;
use editor_core::editor::Editor;
use editor_core::ids::{ClipId, ProjectId, SequenceId};
use editor_core::model::{Animatable, Clip, ClipSource, Project, Vec2};
use editor_core::shapes::{ShapeGeometry, ShapePaint, ShapeSource, TrimPath};
use editor_core::{Flicks, Origin, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

/// Images à 30 i/s, en flicks.
fn frames(n: i64) -> i64 {
    n * 705_600_000 / 30
}

fn seconds(s: i64) -> i64 {
    s * 705_600_000
}

fn shape() -> Value {
    serde_json::to_value(ShapeSource {
        geometry: ShapeGeometry::Ellipse {
            size: Animatable::Static(Vec2 { x: 200.0, y: 200.0 }),
        },
        fill: None,
        stroke: Some(editor_core::shapes::ShapeStroke {
            paint: ShapePaint::Solid {
                color: "#FFFFFF".into(),
            },
            width: Animatable::Static(6.0),
            join: Default::default(),
            cap: Default::default(),
        }),
        trim: TrimPath::default(),
    })
    .unwrap()
}

/// Un entretien en 4 plans de 10 s (coupes à 10, 20 et 30 s), un titre, trois titres sur trois
/// pistes, un logo décomposé (un nul et deux formes), à 30 i/s.
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let clip = |id: &str, at: i64| {
        json!({"type": "AddClip", "id": id, "media": "itw", "track": "s.v1", "at": seconds(at),
            "source_in": seconds(at), "duration": seconds(10)})
    };
    let text = |id: &str, track: &str, words: &str| {
        json!({"type": "AddTextClip", "id": id, "track": track, "at": 0, "duration": seconds(5),
            "text": words})
    };
    let shape_clip = |id: &str, track: &str| {
        json!({"type": "AddShape", "id": id, "track": track, "at": seconds(5),
            "duration": seconds(5), "shape": shape()})
    };
    let mut commands = vec![
        json!({"type": "SetSequenceSettings", "fps": {"num": 30, "den": 1}}),
        json!({"type": "ImportMedia", "assets": [{"id": "itw", "path": "C:/rushes/entretien.mp4",
            "fingerprint": "itw"}]}),
        json!({"type": "SetMediaInfo", "media": "itw", "info": {"kind": "video",
            "duration": seconds(60), "width": 1920, "height": 1080,
            "fps": {"num": 30, "den": 1}, "audio_streams": 0}}),
    ];
    for track in ["s.v2", "s.v3", "s.v4", "s.v5"] {
        commands.push(json!({"type": "AddTrack", "id": track, "kind": "video"}));
    }
    commands.extend([
        clip("itw1", 0),
        clip("itw2", 10),
        clip("itw3", 20),
        clip("itw4", 30),
        text("title", "s.v2", "Bobine 0.6"),
        text("t1", "s.v3", "Un"),
        text("t2", "s.v4", "Deux"),
        text("t3", "s.v5", "Trois"),
        json!({"type": "AddNull", "id": "logo", "track": "s.v2", "at": seconds(5),
            "duration": seconds(5)}),
        shape_clip("logo.a", "s.v3"),
        shape_clip("logo.b", "s.v4"),
        json!({"type": "SetParent", "clips": ["logo.a", "logo.b"], "parent": "logo"}),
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

struct Host {
    project: Project,
    playhead: Flicks,
}

impl AgentHost for Host {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext {
            playhead: self.playhead,
            ..UiContext::default()
        }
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

/// Le modèle simulé : un seul appel d'outil, puis plus rien (la proposition termine la demande).
struct OneCall(RefCell<Vec<Value>>);

impl Transport for OneCall {
    fn send(&self, _request: &HttpRequest) -> Result<Value, LlmError> {
        self.0
            .borrow_mut()
            .pop()
            .ok_or_else(|| LlmError::Network("no more recorded replies".into()))
    }
}

/// Bob reçoit `prompt`, appelle `apply_preset` avec `input` ; la proposition validée.
fn bob(prompt: &str, input: Value, playhead: Flicks) -> (Project, Transaction) {
    let reply = json!({
        "content": [{"type": "tool_use", "id": "t1", "name": "apply_preset", "input": input}],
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
        prompt: prompt.into(),
        language: "fr".into(),
        max_context_clips: 100,
        id_prefix: "ai-1".into(),
        ..AgentRequest::default()
    };
    let host = Host {
        project: project(),
        playhead,
    };
    let outcome = agent::run(
        &config,
        &request,
        &host,
        &OneCall(RefCell::new(vec![reply])),
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    let transaction = outcome.proposal.unwrap().transaction;
    assert_eq!(transaction.origin, Origin::Ai);
    (host.project, transaction)
}

/// Appliquée par l'éditeur : une seule étape d'annulation ramène le projet d'avant.
fn applied_in_one_undo_step(before: &Project, transaction: &Transaction) -> Project {
    let mut editor = Editor::new(before.clone());
    editor.dispatch(transaction).unwrap();
    let after = editor.project().clone();
    editor.undo().unwrap();
    assert_eq!(editor.project(), before, "one undo restores the project");
    assert!(!editor.can_undo(), "the preset is ONE undo step");
    after
}

fn commands(transaction: &Transaction) -> Vec<Value> {
    serde_json::to_value(&transaction.commands)
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn clip<'a>(project: &'a Project, id: &str) -> &'a Clip {
    project
        .active()
        .unwrap()
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.id.0 == id)
        .unwrap()
}

fn keys(commands: &[Value], clip: &str, prop: &str) -> Vec<(i64, Value)> {
    commands
        .iter()
        .filter(|c| c["type"] == "SetKeyframe" && c["clip"] == clip && c["prop"] == prop)
        .map(|c| (c["time"].as_i64().unwrap(), c["value"].clone()))
        .collect()
}

/// Les ids créés par la transaction commencent par le préfixe de la demande.
fn created_ids(commands: &[Value]) -> Vec<String> {
    commands
        .iter()
        .filter(|c| c["type"].as_str().unwrap().starts_with("Add"))
        .filter_map(|c| c["id"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn bob_makes_the_title_come_in_as_a_letter_cascade() {
    let (before, tx) = bob(
        "fais entrer le titre en cascade",
        json!({"label": "Titre en cascade", "preset": "cascade_letters", "clips": ["title"]}),
        Flicks(0),
    );
    let c = commands(&tx);
    assert_eq!(c[0]["type"], "SetTextStyle");
    assert_eq!(c[0]["style"]["reveal_unit"], "letter");
    assert_eq!(c[0]["style"]["reveal_effect"], "slide");
    // « Bobine 0.6 » : 9 lettres × 0,08 s = 0,72 s, arrondi à 22 images.
    assert_eq!(
        keys(&c, "title", "text_reveal"),
        vec![(0, json!(0.0)), (frames(22), json!(1.0))]
    );
    applied_in_one_undo_step(&before, &tx);
}

#[test]
fn bob_cascades_an_entry_preset_over_several_titles() {
    let (before, tx) = bob(
        "fais entrer ces trois titres en cascade",
        json!({"label": "Cascade", "preset": "slide_up_in", "clips": ["t1", "t2", "t3"],
            "stagger_f": 3}),
        Flicks(0),
    );
    let c = commands(&tx);
    let starts: Vec<i64> = ["t1", "t2", "t3"]
        .iter()
        .map(|id| keys(&c, id, "opacity")[0].0)
        .collect();
    assert_eq!(starts, vec![0, frames(3), frames(6)]);
    applied_in_one_undo_step(&before, &tx);
}

#[test]
fn bob_zooms_slowly_on_the_speaker() {
    let (before, tx) = bob(
        "zoome lentement sur l'orateur",
        json!({"label": "Zoom lent", "preset": "camera.slow_zoom", "clips": ["itw2"]}),
        Flicks(0),
    );
    let c = commands(&tx);
    // Tout le clip, de 100 % à 115 %, la dernière clé sur la dernière image.
    assert_eq!(
        keys(&c, "itw2", "scale"),
        vec![(0, json!(1.0)), (seconds(10) - frames(1), json!(1.15_f32))]
    );
    applied_in_one_undo_step(&before, &tx);
}

#[test]
fn bob_draws_the_logo_shapes_through_their_null() {
    let (before, tx) = bob(
        "dessine le logo",
        json!({"label": "Logo dessiné", "preset": "draw", "clips": ["logo"]}),
        Flicks(0),
    );
    let c = commands(&tx);
    for shape in ["logo.a", "logo.b"] {
        assert_eq!(
            keys(&c, shape, "trim_end"),
            vec![(0, json!(0.0)), (seconds(1), json!(1.0))]
        );
    }
    let after = applied_in_one_undo_step(&before, &tx);
    let ClipSource::Shape(shape) = &clip(&after, "logo.a").source else {
        panic!("still a shape");
    };
    assert!(matches!(shape.trim.end, Animatable::Keyframed(_)));
}

#[test]
fn draw_on_a_clip_without_shapes_says_to_decompose_the_svg_first() {
    let error = agent::propose_preset(
        &project(),
        &json!({"label": "x", "preset": "draw", "clips": ["itw1"]}),
        "ai-1",
        Flicks(0),
    )
    .unwrap_err();
    assert!(error.contains("decompose"), "{error}");
}

#[test]
fn bob_shakes_the_next_three_cuts_with_a_new_camera() {
    // Tête de lecture à 5 s : les trois coupes suivantes sont à 10, 20 et 30 s.
    let (before, tx) = bob(
        "fais trembler les trois coupes suivantes",
        json!({"label": "Secousses", "preset": "camera.shake", "at_f": [300, 600, 900]}),
        Flicks(seconds(5)),
    );
    let c = commands(&tx);
    assert_eq!(
        created_ids(&c),
        vec!["ai-1-camera.track".to_string(), "ai-1-camera".to_string()]
    );
    let position = keys(&c, "ai-1-camera", "position");
    // Une secousse de 0,5 s à chaque coupe : clés de départ et de fin au repos.
    for cut in [300, 600, 900] {
        let window: Vec<&(i64, Value)> = position
            .iter()
            .filter(|(t, _)| *t >= frames(cut) && *t <= frames(cut + 15))
            .collect();
        assert!(window.len() > 5, "shake at frame {cut}");
        assert_eq!(window[0].1, json!({"x": 0.0, "y": 0.0}));
        assert_eq!(window.last().unwrap().1, json!({"x": 0.0, "y": 0.0}));
    }
    let after = applied_in_one_undo_step(&before, &tx);
    assert!(matches!(
        clip(&after, "ai-1-camera").source,
        ClipSource::Camera
    ));
}

#[test]
fn bob_puts_three_titles_in_a_centered_column_24_px_apart() {
    let (before, tx) = bob(
        "mets ces trois titres en colonne, centrés, 24 px d'écart",
        json!({"label": "Titres en colonne", "preset": "group.column",
            "clips": ["t1", "t2", "t3"], "gap": 24, "align": "center"}),
        Flicks(0),
    );
    let c = commands(&tx);
    assert_eq!(
        created_ids(&c),
        vec!["ai-1-group.track".to_string(), "ai-1-group".to_string()]
    );
    let group = c.iter().find(|c| c["type"] == "AddGroup").unwrap();
    assert_eq!(group["clips"], json!(["t1", "t2", "t3"]));
    assert_eq!(group["layout"]["direction"], "column");
    assert_eq!(group["layout"]["align_cross"], "center");
    assert_eq!(
        group["layout"]["gap"],
        json!({"type": "static", "value": 24.0})
    );
    let after = applied_in_one_undo_step(&before, &tx);
    for id in ["t1", "t2", "t3"] {
        assert_eq!(
            clip(&after, id).props.parent,
            Some(ClipId("ai-1-group".into()))
        );
    }
}

#[test]
fn bob_turns_a_title_into_a_button() {
    let (before, tx) = bob(
        "fais-en un bouton",
        json!({"label": "Bouton", "preset": "group.button", "clips": ["title"]}),
        Flicks(0),
    );
    let c = commands(&tx);
    // Même recette que la bibliothèque (presets/groups.json) : marges 40 × 20, fond rouge.
    let group = c.iter().find(|c| c["type"] == "AddGroup").unwrap();
    assert_eq!(
        group["layout"]["padding"]["left"],
        json!({"type": "static", "value": 40.0})
    );
    assert_eq!(
        group["layout"]["padding"]["top"],
        json!({"type": "static", "value": 20.0})
    );
    let background = c
        .iter()
        .find(|c| c["type"] == "SetGroupBackground")
        .unwrap();
    assert_eq!(background["background"]["fill"]["color"], "#E5484D");
    // La piste du groupe passe sous celle du titre : le fond est derrière.
    let after = applied_in_one_undo_step(&before, &tx);
    let tracks = &after.active().unwrap().tracks;
    let index = |id: &str| {
        tracks
            .iter()
            .position(|t| t.clips.iter().any(|c| c.id.0 == id))
            .unwrap()
    };
    assert!(index("ai-1-group") > index("title"));
}

#[test]
fn an_unknown_preset_comes_back_with_the_list_of_presets() {
    let error = agent::propose_preset(
        &project(),
        &json!({"label": "x", "preset": "explode", "clips": ["title"]}),
        "ai-1",
        Flicks(0),
    )
    .unwrap_err();
    assert!(
        error.contains("camera.shake") && error.contains("group.button"),
        "{error}"
    );
}

#[test]
fn a_preset_can_animate_a_title_added_by_the_same_call() {
    let (valid, _) = agent::propose_preset(
        &project(),
        &json!({"label": "Nouveau titre", "preset": "pop_in", "clips": ["ai-1-t"],
            "commands": [{"type": "AddTextClip", "id": "ai-1-t", "track": "s.v2",
                "at": "300f", "duration": "90f", "text": "Fin"}]}),
        "ai-1",
        Flicks(0),
    )
    .unwrap();
    let c = commands(&valid.transaction);
    // `s.v2` est sous la vidéo : la passe des pistes pose le titre sur une piste neuve au-dessus (0.6.3).
    assert_eq!(c[0]["type"], "AddTrack");
    assert_eq!(c[1]["type"], "AddTextClip");
    assert!(!keys(&c, "ai-1-t", "scale").is_empty());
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
fn mcp_apply_preset_is_listed_and_applied_directly() {
    let host = Host {
        project: project(),
        playhead: Flicks(0),
    };
    let sink = Sink::default();
    let rpc = |method: &str, params: Value| json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params});
    let tools = mcp::handle(&host, &sink, &rpc("tools/list", json!({}))).unwrap();
    let listed = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "apply_preset")
        .unwrap()
        .clone();
    assert!(
        listed["description"]
            .as_str()
            .unwrap()
            .contains("applied immediately")
    );
    let reply = mcp::handle(
        &host,
        &sink,
        &rpc(
            "tools/call",
            json!({"name": "apply_preset", "arguments": {"label": "x", "preset": "fade_in",
                "clips": ["title"]}}),
        ),
    )
    .unwrap();
    assert_eq!(reply["result"]["isError"], false);
    assert_eq!(sink.applied.borrow().len(), 1);
}

#[test]
fn the_self_review_of_a_motion_proposal_lists_the_new_layers_and_the_animation_span() {
    let before = project();
    let (valid, _) = agent::propose_preset(
        &before,
        &json!({"label": "Secousse", "preset": "camera.shake", "at_f": [300]}),
        "ai-1",
        Flicks(0),
    )
    .unwrap();
    let after = apply_transaction(&before, &valid.transaction)
        .unwrap()
        .project;
    let report = editor_ai::review::report(&before, &after, &|_| None);
    assert!(report.contains("new camera «ai-1-camera»"), "{report}");
    // Une secousse de 0,5 s à 10 s : position et rotation, de 10,00 à 10,50 s.
    assert!(
        report.contains("«ai-1-camera» position, rotation:")
            && report.contains("10.00 s to 10.50 s (0.50 s)"),
        "{report}"
    );
}

#[test]
fn a_split_screen_fills_each_cell_edge_to_edge_with_a_divider() {
    let before = project();
    let (valid, _) = agent::propose_preset(
        &before,
        &json!({"label": "Écran partagé", "preset": "layout.stack2", "clips": ["itw1", "itw2"],
            "gap": 6}),
        "ai-1",
        Flicks(0),
    )
    .unwrap();
    let after = applied_in_one_undo_step(&before, &valid.transaction);
    // Séquence 1920 × 1080, média 1920 × 1080 : chaque moitié garde l'échelle 1 et perd un quart
    // en haut et en bas, centrée sur sa case.
    let top = clip(&after, "itw1");
    assert_eq!(
        top.props.transform.position,
        Animatable::Static(Vec2 { x: 0.0, y: -270.0 })
    );
    assert_eq!((top.props.crop.top, top.props.crop.bottom), (0.25, 0.25));
    let bottom = clip(&after, "itw2");
    assert_eq!(
        bottom.props.transform.position,
        Animatable::Static(Vec2 { x: 0.0, y: 270.0 })
    );
    // La ligne de séparation, sur le joint, au-dessus des clips.
    let line = clip(&after, "ai-1-line0");
    assert!(matches!(line.source, ClipSource::Shape(_)));
    assert_eq!(after.active().unwrap().tracks[0].id.0, "ai-1-layout");
}

#[test]
fn a_facecam_layout_shows_the_chosen_region_of_the_source_on_top() {
    let (valid, _) = agent::propose_preset(
        &project(),
        &json!({"label": "Facecam", "preset": "layout.facecam", "clips": ["itw1", "itw2"],
            "layout": {"regions": [[0.75, 0.0, 0.25, 0.25], null]}}),
        "ai-1",
        Flicks(0),
    )
    .unwrap();
    let c = commands(&valid.transaction);
    let crop = c
        .iter()
        .find(|c| c["type"] == "SetCrop" && c["clips"][0] == "itw1")
        .unwrap();
    // Le coin haut droit de la source (la webcam incrustée) remplit la case du haut : rien à
    // gauche de 75 %, rien sous 25 % de la hauteur (au recadrage près pour couvrir la case).
    assert!(
        crop["crop"]["left"].as_f64().unwrap() >= 0.75 - 1e-4,
        "{crop}"
    );
    assert!(
        crop["crop"]["bottom"].as_f64().unwrap() >= 0.75 - 1e-4,
        "{crop}"
    );
    // Pas de ligne sans `gap`.
    assert!(!c.iter().any(|c| c["type"] == "AddShape"));
}

#[test]
fn the_motion_design_skill_names_every_preset_and_only_known_commands() {
    let skill = include_str!("../../../extensions/skills/genez.motion/skill.md");
    for name in editor_ai::presets::preset_names() {
        assert!(
            skill.contains(&format!("`{name}`")),
            "the skill names `{name}`"
        );
    }
    let commands = editor_ai::commands::command_names();
    for word in skill.split('`').skip(1).step_by(2) {
        let looks_like_a_command = word.starts_with(|c: char| c.is_ascii_uppercase())
            && word.chars().all(|c| c.is_ascii_alphanumeric());
        if looks_like_a_command {
            assert!(commands.contains(&word), "`{word}` is a command Bob has");
        }
    }
}

#[test]
fn a_facecam_layout_of_one_stream_clip_duplicates_it_for_the_camera() {
    // Une seule capture de stream : Rust la duplique, la copie (en haut) montre la caméra.
    let before = project();
    let (valid, text) = agent::propose_preset(
        &before,
        &json!({"label": "Facecam", "preset": "layout.facecam", "clips": ["itw1"],
            "layout": {"regions": [[0.0, 0.65, 0.25, 0.25], null]}}),
        "ai-1",
        Flicks(0),
    )
    .unwrap();
    assert!(text.contains("camera on top"), "{text}");
    let after = applied_in_one_undo_step(&before, &valid.transaction);
    let cam = clip(&after, "ai-1-cam");
    assert_eq!(after.active().unwrap().tracks[0].id.0, "ai-1-camtrack");
    // La caméra : le coin bas gauche de la source, en haut de l'image.
    assert!(cam.props.crop.right >= 0.75 - 1e-4, "{:?}", cam.props.crop);
    assert!(matches!(cam.props.transform.position, Animatable::Static(p) if p.y < 0.0));
    // La copie n'a pas de son à elle.
    let sounds = after
        .active()
        .unwrap()
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.id.0.starts_with("ai-1-cam"))
        .count();
    assert_eq!(sounds, 1);
}
