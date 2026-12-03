//! Effets sur la sélection (`effects`) avec un modèle simulé (réponses enregistrées) : aucun
//! appel réseau. Le modèle choisit un gabarit, un repère et un sujet par leur numéro ; Rust
//! construit la transaction avec les instants mesurés.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{AgentHost, UiContext};
use editor_ai::effects::context::{Person, subject_from_words};
use editor_ai::effects::{self, EffectRequest, LibraryItem, templates};
use editor_ai::faces::{self, Face, Faces};
use editor_ai::llm::{HttpRequest, LlmConfig, LlmError, ProviderKind, Transport};
use editor_ai::signals::Signals;
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::track::{End, RATE, Request, Track, TrackPoint, VERSION};
use editor_ai::transcript::{Segment, Transcript, Word};
use editor_core::command::Command;
use editor_core::ids::{ClipId, ProjectId, SequenceId};
use editor_core::model::Project;
use editor_core::{Flicks, Origin, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

const SECOND: i64 = 705_600_000;

fn transaction(commands: Vec<Value>) -> Transaction {
    Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: commands
            .into_iter()
            .map(|c| serde_json::from_value::<Command>(c).unwrap())
            .collect(),
    }
}

/// Séquence 1920 × 1080 à 30 i/s : deux clips de 10 s d'un rush de 30 s, bout à bout.
fn project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let tx = transaction(vec![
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
    ]);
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

fn face(x: f32, talk: f32) -> Face {
    Face {
        x,
        y: 0.35,
        w: 0.1,
        h: 0.18,
        eyes: 0.32,
        mouth: [x - 0.02, 0.4, x + 0.02, 0.4],
        score: 0.9,
        talk,
    }
}

/// Un fichier de la bibliothèque, écrit pour le test (l'empreinte lit le fichier).
/// Écrit une seule fois : les tests tournent en parallèle.
fn library_file() -> String {
    static PATH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("bobine-effects-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("whoosh-sombre.wav");
        std::fs::write(&path, b"RIFF....WAVEfmt fake sound for the fingerprint").unwrap();
        path.to_string_lossy().into_owned()
    })
    .clone()
}

fn image_file() -> String {
    format!(
        "{}/tests/fixtures/portrait-lincoln-1863.png",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// Hôte de test : un rush parlé, deux personnes (gauche, droite qui parle), deux attaques du
/// son (3 s et 12,5 s du média), un suivi simulé, une bibliothèque de deux fichiers.
struct Host {
    project: Project,
    tracked: RefCell<Option<Request>>,
    tracking: bool,
    /// Visages rendus tels quels, quelle que soit la plage demandée (cache du média entier).
    whole_faces: Option<Faces>,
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
                sentence("Bonjour je suis Rose de WeSur.", 1.0),
                sentence("On compare trente assureurs pour vous.", 11.0),
            ],
        })
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
    fn signals(&self, _media: &str) -> Option<Signals> {
        Some(Signals {
            version: 3,
            duration: 30.0,
            onsets: vec![3.0, 12.5],
            ..Signals::default()
        })
    }
    fn faces(&self, _media: &str, range: (Flicks, Flicks)) -> Result<Faces, String> {
        if let Some(whole) = &self.whole_faces {
            return Ok(whole.clone());
        }
        let count = ((range.1 - range.0).0 / (SECOND / 5)) as usize;
        Ok(Faces {
            version: faces::VERSION,
            rate: 5.0,
            start: range.0.0,
            frames: (0..count)
                .map(|_| vec![face(0.3, 0.01), face(0.7, 0.05)])
                .collect(),
        })
    }
    fn track_region(&self, _media: &str, request: &Request) -> Result<Track, String> {
        if !self.tracking {
            return Err("lost at once".into());
        }
        *self.tracked.borrow_mut() = Some(*request);
        let r = request.region;
        let points = (0..=30)
            .map(|n| TrackPoint {
                x: (r.x + 0.005 * f64::from(n)) as f32,
                y: r.y as f32,
                w: r.w as f32,
                h: r.h as f32,
                score: 0.9,
            })
            .collect();
        Ok(Track {
            version: VERSION,
            rate: RATE,
            start: request.at,
            points,
            before: End::Edge,
            after: End::Edge,
        })
    }
    fn sound_file(&self, sound: &editor_sounds::Sound) -> Result<(String, String), String> {
        Ok((
            format!("/banque/{}.opus", sound.id),
            format!("1-{}", sound.id),
        ))
    }
    fn library(&self) -> Vec<LibraryItem> {
        vec![
            LibraryItem {
                path: library_file(),
                name: "whoosh-sombre.wav".into(),
                kind: "audio".into(),
                duration_s: Some(1.2),
            },
            LibraryItem {
                path: image_file(),
                name: "lueur.png".into(),
                kind: "image".into(),
                duration_s: None,
            },
        ]
    }
}

fn host() -> Host {
    Host {
        project: project(),
        tracked: RefCell::new(None),
        tracking: true,
        whole_faces: None,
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

fn choose(options: Value) -> Value {
    json!({
        "content": [{"type": "tool_use", "id": "t-choose", "name": "choose_effect",
            "input": {"options": options}}],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 3000, "output_tokens": 200}
    })
}

fn request(prompt: &str, variant: u32) -> EffectRequest {
    EffectRequest {
        prompt: prompt.into(),
        clips: vec!["c1".into(), "c2".into()],
        language: "fr".into(),
        id_prefix: "ai-7".into(),
        variant,
        skills: Vec::new(),
    }
}

/// Les réglages à donner pour qu'un gabarit ait ce qu'il lui faut (textes, élément de bibliothèque).
fn params_for(id: &str) -> Value {
    match id {
        "hook_title" => json!({"text": "Trente assureurs comparés"}),
        "name_tag" | "name_tag_tracked" => json!({"name": "Rose", "role": "Fondatrice de WeSur"}),
        "lower_third" => json!({"title": "WeSur", "subtitle": "Assurance en ligne"}),
        "counter" => json!({"value": "30", "sound": "cash"}),
        "library_sound" => json!({"item": "L1"}),
        "library_overlay" => json!({"item": "L2"}),
        _ => json!({}),
    }
}

fn commands_of(outcome: &effects::EffectOutcome) -> &[Command] {
    &outcome.proposal.transaction.commands
}

#[test]
fn every_template_loads_and_builds_a_valid_transaction_on_a_test_project() {
    assert_eq!(templates::all().len(), templates::file_count());
    assert!(templates::all().len() >= 15);
    for template in templates::all() {
        let host = host();
        let transport = recorded(vec![choose(json!([
            {"template": template.id, "params": params_for(&template.id), "message": "Fait."}
        ]))]);
        let outcome = effects::propose(&config(), &request("habille", 0), &host, &transport)
            .unwrap_or_else(|e| panic!("{}: {e}", template.id));
        assert_eq!(outcome.template, template.id);
        let label = &outcome.proposal.transaction.label;
        assert!(label.starts_with("Effet : "), "{label}");
        assert!(!template.name.fr.is_empty() && !template.name.en.is_empty());
        // Le seul import possible : un son de la banque ou un fichier de la bibliothèque.
        let allowed = [library_file(), image_file()];
        for c in commands_of(&outcome) {
            if let Command::ImportMedia(i) = c {
                for a in &i.assets {
                    assert!(
                        a.path.starts_with("/banque/") || allowed.contains(&a.path),
                        "{}: {}",
                        template.id,
                        a.path
                    );
                }
            }
        }
        // La transaction s'applique au projet tel quel.
        apply_transaction(&host.project, &outcome.proposal.transaction)
            .unwrap_or_else(|e| panic!("{}: {e}", template.id));
    }
}

#[test]
fn templates_use_no_spring_or_bounce_and_name_real_sounds() {
    for template in templates::all() {
        let text = serde_json::to_string(&template.recipe).unwrap();
        for banned in [
            "pop_in",
            "pop_quick",
            "spin_in",
            "bounce",
            "wobble",
            "spring",
        ] {
            assert!(!text.contains(banned), "{}: {banned}", template.id);
        }
        for (key, param) in &template.params {
            if let templates::Param::Choice { choices, .. } = param
                && key == "sound"
            {
                for c in choices.iter().filter(|c| *c != "none") {
                    assert!(editor_sounds::find(c).is_some(), "{}: {c}", template.id);
                }
            }
        }
    }
}

#[test]
fn a_cue_cited_by_its_id_becomes_the_measured_instant() {
    let host = host();
    // h2 = l'attaque à 12,5 s du média, montrée par c2 à 12,5 s de la timeline.
    let transport = recorded(vec![choose(json!([
        {"template": "impact_zoom", "cue": "h2", "message": "Zoom sur le coup."}
    ]))]);
    let outcome = effects::propose(
        &config(),
        &request("zoom impact sur le kill", 0),
        &host,
        &transport,
    )
    .unwrap();
    let punch = commands_of(&outcome)
        .iter()
        .find_map(|c| match c {
            Command::PunchIn(p) => Some(p.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(punch.clip.0, "c2");
    assert_eq!(punch.at, Flicks(SECOND * 5 / 2));
    // Le flash part de la même image, le bruitage aussi (posé avant pour que son coup y tombe).
    assert!(
        commands_of(&outcome)
            .iter()
            .any(|c| matches!(c, Command::SetEffect(s) if s.params.get("offset") == Some(&75.0)))
    );
    assert!(commands_of(&outcome).iter().any(
        |c| matches!(c, Command::ImportMedia(i) if i.assets[0].path == "/banque/impact.opus")
    ));
    // Le modèle a vu les repères numérotés, pas des instants à recopier.
    let sent = transport.requests.borrow()[0].body.to_string();
    assert!(sent.contains("h2 12.50 sound hit"), "{sent}");
    assert!(sent.contains("w1 1.00 Bonjour"), "{sent}");
}

#[test]
fn the_person_on_the_left_is_chosen_from_the_words() {
    let people: Vec<Person> = [0.7, 0.3]
        .iter()
        .enumerate()
        .map(|(i, x)| Person {
            id: format!("p{}", i + 1),
            person: i,
            x: *x,
            w: 0.1,
            presence: 1.0,
            talk: if *x > 0.5 { 0.05 } else { 0.01 },
        })
        .collect();
    assert_eq!(
        subject_from_words("la personne de gauche", &people),
        Some(1)
    );
    assert_eq!(subject_from_words("celle de droite", &people), Some(0));
    assert_eq!(
        subject_from_words("la personne qui parle", &people),
        Some(0)
    );
    assert_eq!(subject_from_words("un beau titre", &people), None);

    // De bout en bout : le modèle ne cite aucun sujet, les mots désignent celle de gauche.
    let host = host();
    let transport = recorded(vec![choose(json!([
        {"template": "name_tag_tracked", "params": {"name": "Rose"}, "message": "Étiquette."}
    ]))]);
    let outcome = effects::propose(
        &config(),
        &request(
            "étiquette de nom lumineuse qui suit la personne de gauche",
            0,
        ),
        &host,
        &transport,
    )
    .unwrap();
    let asked = host.tracked.borrow().unwrap();
    assert!((asked.region.x - 0.3).abs() < 1e-6, "{asked:?}");
    let sent = transport.requests.borrow()[0].body.to_string();
    assert!(sent.contains("The request's words point to p1"), "{sent}");
    // Les calques posés suivent le nul du suivi.
    assert!(
        commands_of(&outcome)
            .iter()
            .any(|c| matches!(c, Command::SetParent(_)))
    );
}

#[test]
fn without_reliable_tracking_the_effect_stays_fixed_and_says_so() {
    let mut host = host();
    host.tracking = false;
    let transport = recorded(vec![choose(json!([
        {"template": "subject_glow", "subject": "p2", "message": "Contour posé."}
    ]))]);
    let outcome = effects::propose(
        &config(),
        &request("lueur autour de lui", 0),
        &host,
        &transport,
    )
    .unwrap();
    assert!(
        !commands_of(&outcome)
            .iter()
            .any(|c| matches!(c, Command::SetParent(_)))
    );
    assert!(
        outcome.message.contains("reste fixe"),
        "{}",
        outcome.message
    );
}

#[test]
fn a_path_outside_the_library_is_never_imported() {
    let host = host();
    // D'abord un numéro qui n'existe pas (refusé et renvoyé au modèle), puis un chemin écrit
    // à la main (ignoré : seul le numéro compte).
    let transport = recorded(vec![
        choose(json!([{"template": "library_sound", "params": {"item": "L9"}, "message": "x"}])),
        choose(json!([{"template": "library_sound",
            "params": {"item": "L1", "path": "/etc/passwd"}, "message": "Son posé."}])),
    ]);
    let outcome =
        effects::propose(&config(), &request("mon whoosh", 0), &host, &transport).unwrap();
    let refusal = transport.requests.borrow()[1].body.to_string();
    assert!(refusal.contains("no library item L9"), "{refusal}");
    let imported: Vec<String> = commands_of(&outcome)
        .iter()
        .filter_map(|c| match c {
            Command::ImportMedia(i) => Some(i.assets[0].path.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(imported, vec![library_file()]);

    // Deux refus de suite : rien n'est proposé, et le modèle n'a été appelé que deux fois.
    let transport = recorded(vec![
        choose(
            json!([{"template": "library_sound", "params": {"item": "/etc/passwd"}, "message": "x"}]),
        ),
        choose(json!([{"template": "library_sound", "params": {"item": "L7"}, "message": "x"}])),
        choose(json!([{"template": "library_sound", "params": {"item": "L1"}, "message": "x"}])),
    ]);
    assert!(effects::propose(&config(), &request("mon whoosh", 0), &host, &transport).is_err());
    assert_eq!(transport.requests.borrow().len(), 2);
}

#[test]
fn rebase_succeeds_after_an_edit_elsewhere_and_fails_clearly_when_the_target_is_deleted() {
    let host = host();
    let transport = recorded(vec![choose(json!([
        {"template": "impact_zoom", "cue": "h1", "message": "Zoom."}
    ]))]);
    let outcome =
        effects::propose(&config(), &request("zoom impact", 0), &host, &transport).unwrap();
    let before = host.project.clone();

    // L'utilisateur a ajouté un clip ailleurs : la proposition se rejoue.
    let elsewhere = apply_transaction(
        &before,
        &transaction(vec![json!({"type": "AddClip", "id": "c3", "media": "rush",
            "track": "s.v1", "at": 25 * SECOND, "duration": 2 * SECOND})]),
    )
    .unwrap()
    .project;
    let rebased = effects::rebase(&before, &elsewhere, &outcome.proposal).unwrap();
    assert!(apply_transaction(&elsewhere, &rebased.transaction).is_ok());

    // Le clip visé a été supprimé : un message clair, en français.
    let deleted = apply_transaction(
        &before,
        &transaction(vec![
            json!({"type": "DeleteClips", "clips": ["c1"], "ripple": false}),
        ]),
    )
    .unwrap()
    .project;
    let error = effects::rebase(&before, &deleted, &outcome.proposal).unwrap_err();
    assert!(
        error.contains("« c1 »") && error.contains("supprimé"),
        "{error}"
    );
}

#[test]
fn another_version_never_gives_the_same_template() {
    let reply = || {
        choose(json!([
            {"template": "impact_zoom", "cue": "h1", "message": "Zoom impact."},
            {"template": "impact_zoom", "cue": "h1", "message": "Le même, écarté."},
            {"template": "glitch_hit", "cue": "h1", "message": "Glitch."}
        ]))
    };
    let host = host();
    let first = effects::propose(
        &config(),
        &request("zoom impact sur le kill", 0),
        &host,
        &recorded(vec![reply()]),
    )
    .unwrap();
    let second = effects::propose(
        &config(),
        &request("zoom impact sur le kill", 1),
        &host,
        &recorded(vec![reply()]),
    )
    .unwrap();
    assert_eq!(first.template, "impact_zoom");
    assert_ne!(second.template, first.template);

    // Une seule option pour une autre version : refusée et renvoyée au modèle.
    let transport = recorded(vec![
        choose(json!([{"template": "impact_zoom", "cue": "h1", "message": "x"}])),
        reply(),
    ]);
    let again = effects::propose(&config(), &request("zoom", 1), &host, &transport).unwrap();
    assert_eq!(again.template, "glitch_hit");
}

#[test]
fn an_empty_selection_is_refused_in_the_interface_language() {
    let host = host();
    let mut ask = request("titre", 0);
    ask.clips.clear();
    let error = effects::propose(&config(), &ask, &host, &recorded(vec![])).unwrap_err();
    assert!(error.contains("Sélectionne"), "{error}");
    ask.language = "en".into();
    let error = effects::propose(&config(), &ask, &host, &recorded(vec![])).unwrap_err();
    assert!(error.contains("Select at least one clip"), "{error}");
}

#[test]
fn the_estimate_is_a_few_cents() {
    let cost = effects::estimate(&request("zoom impact sur le kill avec un flash", 0));
    assert!(cost > 0.005 && cost < 0.05, "{cost}");
}

/// Les visages d'un média de 30 s à 5 i/s, du début du média : `at(seconde)` donne ceux d'une image.
fn faces_over_media(at: impl Fn(f64) -> Vec<Face>) -> Faces {
    Faces {
        version: faces::VERSION,
        rate: 5.0,
        start: 0,
        frames: (0..150).map(|n| at(f64::from(n) / 5.0)).collect(),
    }
}

/// Le projet de test passé en 9:16 (1080 × 1920) : les clips gardent leur cadre entier, avec
/// des bandes (image montrée en 1080 × 607,5 au centre).
fn vertical_project() -> Project {
    let tx = transaction(vec![json!({"type": "SetSequenceSettings", "width": 1080,
        "height": 1920, "auto_settings": false, "conform": "fit"})]);
    apply_transaction(&project(), &tx).unwrap().project
}

/// Boîte `[gauche, haut, droite, bas]` estimée d'un texte (0,6 corps par signe, retour à la
/// ligne à `max_width`, fond compris), pixels depuis le centre du cadre.
fn text_box(project: &Project, id: &str) -> [f64; 4] {
    let clip = project
        .active()
        .unwrap()
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.id.0 == id)
        .unwrap();
    let editor_core::model::ClipSource::Text(text) = &clip.source else {
        panic!("{id} is not a text");
    };
    let style = &text.style;
    let size = f64::from(style.font_size);
    let mut width = text.text.chars().count() as f64 * size * 0.6;
    let mut lines = 1.0;
    let wrap = f64::from(style.max_width);
    if wrap > 0.0 && width > wrap {
        lines = (width / wrap).ceil();
        width = wrap;
    }
    let pad = if style.background.enabled {
        f64::from(style.background.padding)
    } else {
        0.0
    };
    let (w, h) = (
        width + 2.0 * pad,
        lines * size * f64::from(style.line_height) + 2.0 * pad,
    );
    let p = clip.props.transform.position.value_at(Flicks::ZERO);
    let (x, y) = (f64::from(p.x), f64::from(p.y));
    [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0]
}

#[test]
fn in_a_vertical_frame_a_title_never_covers_a_face_and_stays_in_the_safe_zone() {
    let mut host = host();
    host.project = vertical_project();
    let transport = recorded(vec![choose(json!([
        {"template": "hook_title", "params": {"text": "Trente assureurs comparés"},
            "message": "Titre posé."}
    ]))]);
    let outcome = effects::propose(&config(), &request("un titre", 0), &host, &transport).unwrap();
    let after = apply_transaction(&host.project, &outcome.proposal.transaction)
        .unwrap()
        .project;
    let title = text_box(&after, "ai-7-fx-p1-hook");
    // Visages du test (x 0,3 et 0,7, y 0,35, 0,1 × 0,18 du média) dans l'image montrée
    // en 1080 × 607,5 au centre du cadre.
    for x in [0.3, 0.7] {
        let face = [
            (x - 0.05 - 0.5) * 1080.0,
            (0.35 - 0.09 - 0.5) * 607.5,
            (x + 0.05 - 0.5) * 1080.0,
            (0.35 + 0.09 - 0.5) * 607.5,
        ];
        let apart = title[2] <= face[0]
            || face[2] <= title[0]
            || title[3] <= face[1]
            || face[3] <= title[1];
        assert!(apart, "title {title:?} on face {face:?}");
    }
    // Zone sûre 9:16 : 6 % sur les côtés, 8 % en haut, 20 % en bas.
    assert!(
        title[0] >= -540.0 + 0.06 * 1080.0 && title[2] <= 540.0 - 0.06 * 1080.0,
        "{title:?}"
    );
    assert!(
        title[1] >= -960.0 + 0.08 * 1920.0 && title[3] <= 960.0 - 0.20 * 1920.0,
        "{title:?}"
    );
}

#[test]
fn people_are_counted_in_the_selection_only_even_if_the_host_returns_the_whole_media() {
    // Le cache du média entier : de 20 à 30 s (hors des clips), une autre personne tout à
    // gauche ; dans la sélection, les deux personnes du test.
    let mut host = host();
    host.whole_faces = Some(faces_over_media(|s| {
        if s >= 20.0 {
            vec![face(0.05, 0.02)]
        } else {
            vec![face(0.3, 0.01), face(0.7, 0.05)]
        }
    }));
    let transport = recorded(vec![choose(json!([
        {"template": "name_tag_tracked", "subject": "p1", "params": {"name": "Rose"},
            "message": "Étiquette."}
    ]))]);
    effects::propose(
        &config(),
        &request("étiquette qui suit", 0),
        &host,
        &transport,
    )
    .unwrap();
    let asked = host.tracked.borrow().unwrap();
    // p1 = la personne de gauche DANS la sélection, pas celle d'un autre moment du média.
    assert!((asked.region.x - 0.3).abs() < 1e-6, "{asked:?}");
    let sent = transport.requests.borrow()[0].body.to_string();
    assert!(!sent.contains("p3"), "{sent}");
}

#[test]
fn tracking_a_person_starts_on_their_face_box_at_an_instant_where_it_is_detected() {
    // La personne de gauche n'entre qu'à 6 s ; le repère (début du clip) est à 0 s.
    let mut host = host();
    host.whole_faces = Some(faces_over_media(|s| {
        if s >= 6.0 {
            vec![face(0.3, 0.01), face(0.7, 0.05)]
        } else {
            vec![face(0.7, 0.05)]
        }
    }));
    let transport = recorded(vec![choose(json!([
        {"template": "name_tag_tracked", "subject": "p1", "cue": "c1", "params": {"name": "Rose"},
            "message": "Étiquette."}
    ]))]);
    effects::propose(
        &config(),
        &request("étiquette qui suit", 0),
        &host,
        &transport,
    )
    .unwrap();
    let asked = host.tracked.borrow().unwrap();
    // Départ à 6 s du média (la première image où le visage se voit), pas au repère.
    assert_eq!(asked.at, 6 * SECOND, "{asked:?}");
    // Le cadre de départ contient la boîte du visage (0,25 à 0,35 en x, 0,26 à 0,44 en y),
    // agrandie raisonnablement (moins du double).
    let r = asked.region;
    assert!(
        (r.x - 0.3).abs() < 1e-6 && (r.y - 0.35).abs() < 1e-6,
        "{r:?}"
    );
    assert!(
        r.w >= 0.1 && r.w < 0.2 && r.h >= 0.18 && r.h < 0.36,
        "{r:?}"
    );
}
