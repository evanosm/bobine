//! Taille de la requête envoyée à Bob, par composant (perception-v1 §8 : « on mesure au lieu de
//! deviner »). Demande type : « monte une vidéo style YouTube gaming », skill YouTube gaming
//! coché, projet de quelques clips (gameplay, facecam, musique, titre).
//!
//! Aucun réseau : la requête est construite puis mesurée. Tokens ESTIMÉS (~3,5 caractères par
//! token pour du JSON, ~4 pour du texte), pas comptés par l'API.
//!
//! Rapport : `cargo test -p editor-ai --test request_size -- --nocapture`.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentHost, AgentRequest, SkillPrompt, UiContext};
use editor_ai::llm::{HttpRequest, HttpTransport, LlmConfig, LlmError, ProviderKind, Transport};
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::{Segment, Transcript, Word};
use editor_core::command::Command;
use editor_core::ids::{ClipId, ProjectId, SequenceId};
use editor_core::model::Project;
use editor_core::{Origin, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::cell::RefCell;

/// Projet de la demande type : gameplay 30 min (vidéo + son liés) en 3 clips, facecam en 2,
/// une musique, un titre.
fn gaming_project() -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let s = |v: f64| (v * 705_600_000.0) as i64;
    let media = |id: &str, path: &str, kind: &str, seconds: f64, w: u32, h: u32, audio: u32| {
        [
            json!({"type": "ImportMedia", "assets": [{"id": id, "path": path, "fingerprint": id}]}),
            json!({"type": "SetMediaInfo", "media": id, "info": {"kind": kind,
                "duration": s(seconds), "width": w, "height": h,
                "fps": {"num": 60, "den": 1}, "audio_streams": audio}}),
        ]
    };
    let clip = |id: &str, media: &str, track: &str, at: f64, source_in: f64, duration: f64| {
        json!({"type": "AddClip", "id": id, "media": media, "track": track, "at": s(at),
            "source_in": s(source_in), "duration": s(duration)})
    };
    let mut commands = vec![
        json!({"type": "AddTrack", "id": "s.v2", "kind": "video"}),
        json!({"type": "AddTrack", "id": "s.v3", "kind": "video"}),
        json!({"type": "AddTrack", "id": "s.a2", "kind": "audio"}),
        json!({"type": "AddTrack", "id": "s.a3", "kind": "audio"}),
    ];
    commands.extend(media(
        "game",
        "D:/rushes/session-elden-ring.mp4",
        "video",
        1800.0,
        1920,
        1080,
        1,
    ));
    commands.extend(media(
        "cam",
        "D:/rushes/facecam.mp4",
        "video",
        1800.0,
        1280,
        720,
        1,
    ));
    commands.extend(media(
        "music",
        "D:/sons/lofi-beat.mp3",
        "audio",
        180.0,
        0,
        0,
        1,
    ));
    commands.extend([
        clip("g1", "game", "s.v1", 0.0, 12.0, 95.0),
        clip("g2", "game", "s.v1", 95.0, 340.0, 120.0),
        clip("g3", "game", "s.v1", 215.0, 1210.0, 80.0),
        clip("c1", "cam", "s.v2", 0.0, 12.0, 95.0),
        clip("c2", "cam", "s.v2", 95.0, 340.0, 120.0),
        clip("mu", "music", "s.a3", 0.0, 0.0, 180.0),
        json!({"type": "AddTextClip", "id": "t1", "track": "s.v3", "at": 0, "duration": s(3.0),
            "text": "Elden Ring, épisode 4", "style": {"font_family": "Anton", "font_size": 140}}),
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

/// Commentaire de 5 min : 60 phrases de 12 mots.
fn commentary() -> Transcript {
    let segments = (0..60)
        .map(|n| {
            let start = 12.0 + f64::from(n) * 5.0;
            let words: Vec<Word> = (0..12)
                .map(|w| Word {
                    text: format!(" mot{w}"),
                    start: start + f64::from(w) * 0.35,
                    end: start + f64::from(w) * 0.35 + 0.3,
                    probability: 0.9,
                })
                .collect();
            Segment {
                text: words.iter().map(|w| w.text.as_str()).collect(),
                start,
                end: start + 4.2,
                words,
            }
        })
        .collect();
    Transcript {
        language: "fr".into(),
        model: "base".into(),
        segments,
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
        UiContext {
            language: "fr".into(),
            ..UiContext::default()
        }
    }
    fn transcript(&self, media: &str) -> Option<Transcript> {
        (media == "game").then(commentary)
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
}

/// Garde la première requête et répond par un texte (fin de la demande).
struct FirstRequest(RefCell<Option<HttpRequest>>);

impl Transport for FirstRequest {
    fn send(&self, request: &HttpRequest) -> Result<Value, LlmError> {
        self.0.borrow_mut().get_or_insert(request.clone());
        Ok(
            json!({"content": [{"type": "text", "text": "ok"}], "stop_reason": "end_turn",
            "usage": {}}),
        )
    }
}

fn gaming_request() -> HttpRequest {
    let config = LlmConfig {
        provider: ProviderKind::Anthropic,
        model: "bobine-agent".into(),
        base_url: "https://example.invalid/v1/llm".into(),
        api_key: Some("session".into()),
        demand_id: None,
    };
    let request = AgentRequest {
        prompt: "Monte une vidéo style YouTube gaming avec ces rushes".into(),
        language: "fr".into(),
        max_context_clips: 100,
        id_prefix: "ai-1".into(),
        skills: vec![SkillPrompt {
            name: "YouTube gaming".into(),
            instructions: include_str!("../../../extensions/skills/genez.gaming/skill.md").into(),
        }],
        ..AgentRequest::default()
    };
    let host = Host {
        project: gaming_project(),
    };
    let transport = FirstRequest(RefCell::new(None));
    agent::run(
        &config,
        &request,
        &host,
        &transport,
        &mut |_, _| {},
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    transport.0.into_inner().unwrap()
}

/// Tokens estimés d'un JSON (~3,5 caractères par token).
fn json_tokens(bytes: usize) -> usize {
    (bytes as f64 / 3.5).round() as usize
}

/// Tokens estimés d'un texte (~4 caractères par token).
fn text_tokens(bytes: usize) -> usize {
    (bytes as f64 / 4.0).round() as usize
}

/// Une ligne du rapport : composant, octets, tokens estimés.
struct Part {
    name: String,
    bytes: usize,
    tokens: usize,
}

fn measure(body: &Value) -> Vec<Part> {
    let mut parts = Vec::new();
    let system = body["system"][0]["text"].as_str().unwrap_or_default();
    let (rules, skills) = system
        .split_once("\n\nSkills the user chose")
        .map_or((system, ""), |(a, b)| (a, b));
    parts.push(Part {
        name: "system: rules".into(),
        bytes: rules.len(),
        tokens: text_tokens(rules.len()),
    });
    parts.push(Part {
        name: "system: skill YouTube gaming".into(),
        bytes: skills.len(),
        tokens: text_tokens(skills.len()),
    });
    for tool in body["tools"].as_array().unwrap() {
        let bytes = tool.to_string().len();
        // Une description est du texte, un schéma du JSON.
        let description = tool["description"].as_str().unwrap_or_default().len();
        parts.push(Part {
            name: format!("tool: {}", tool["name"].as_str().unwrap_or_default()),
            bytes,
            tokens: text_tokens(description) + json_tokens(bytes - description),
        });
    }
    let first = body["messages"][0]["content"]
        .as_str()
        .unwrap_or_default()
        .len();
    parts.push(Part {
        name: "message: editor state + request".into(),
        bytes: first,
        tokens: json_tokens(first),
    });
    parts
}

fn total(parts: &[Part]) -> usize {
    parts.iter().map(|p| p.tokens).sum()
}

#[test]
fn report_the_size_of_a_new_gaming_request() {
    let request = gaming_request();
    let parts = measure(&request.body);
    println!("\n| Composant | Octets | Tokens estimés |\n| --- | ---: | ---: |");
    for p in &parts {
        println!("| {} | {} | {} |", p.name, p.bytes, p.tokens);
    }
    let tools: usize = parts
        .iter()
        .filter(|p| p.name.starts_with("tool:"))
        .map(|p| p.tokens)
        .sum();
    println!("| **tools (all)** | | **{tools}** |");
    println!(
        "| **total** | {} | **{}** |",
        request.body.to_string().len(),
        total(&parts)
    );

    // Résultats d'outils courants, pour la même demande.
    let host = Host {
        project: gaming_project(),
    };
    for (tool, input) in [
        ("get_sequence_summary", json!({})),
        ("get_transcript", json!({"media": "game"})),
        ("get_transcript", json!({"media": "game", "words": true})),
        (
            "describe_commands",
            json!({"names": ["PunchIn", "SetTrackState", "SetCleanVoice", "AddTextClip"]}),
        ),
    ] {
        let text = agent::run_tool(&host, tool, &input).unwrap().text;
        println!(
            "| result: {tool} | {} | {} |",
            text.len(),
            json_tokens(text.len())
        );
    }
}

/// Tokens EXACTS d'une requête, comptés par l'API Anthropic (`count_tokens`, gratuit).
fn count_tokens(transport: &HttpTransport, key: &str, model: &str, body: &Value) -> u64 {
    let request = HttpRequest {
        url: "https://api.anthropic.com/v1/messages/count_tokens".into(),
        headers: vec![
            ("anthropic-version".into(), "2023-06-01".into()),
            ("x-api-key".into(), key.into()),
        ],
        body: json!({"model": model, "system": body["system"], "tools": body["tools"],
            "messages": body["messages"]}),
    };
    let reply = transport.send(&request).unwrap();
    reply["input_tokens"].as_u64().unwrap()
}

/// PE-0 (perception-v1 §1) : part de la demande type relue depuis le cache. Le préfixe
/// (système + outils) est identique d'une demande à l'autre ; le reste est hors cache.
/// Gratuit mais en réseau, donc ignoré par défaut :
/// `ANTHROPIC_API_KEY=… cargo test -p editor-ai --test request_size -- --ignored --nocapture`
#[test]
#[ignore = "réseau : appelle count_tokens avec ANTHROPIC_API_KEY"]
fn count_the_exact_tokens_of_a_new_gaming_request() {
    let key = std::env::var("ANTHROPIC_API_KEY").expect("ANTHROPIC_API_KEY");
    let model =
        std::env::var("BOBINE_LIVE_MODEL").unwrap_or_else(|_| "claude-sonnet-5-5".to_string());
    let transport = HttpTransport::new(std::time::Duration::from_secs(30));
    let body = gaming_request().body;
    let full = count_tokens(&transport, &key, &model, &body);
    // Préfixe seul : un message d'un caractère à la place de l'état de l'éditeur.
    let mut prefix_only = body.clone();
    prefix_only["messages"] = json!([{"role": "user", "content": "."}]);
    let prefix = count_tokens(&transport, &key, &model, &prefix_only);
    let fresh = full - prefix;
    println!("\n| Modèle | Total | Préfixe en cache | Hors cache | Part en cache |");
    println!("| --- | ---: | ---: | ---: | ---: |");
    println!(
        "| {model} | {full} | {prefix} | {fresh} | {:.0} % |",
        prefix as f64 * 100.0 / full as f64
    );
}

/// Plafond de la requête de base (conversation neuve, avant tout outil), en tokens estimés :
/// 7 311 le 2026-11-27 + 10 % (6 598 avant `get_outline`, `watch`, `add_captions` et `assemble`, qui
/// remplacent des commandes écrites à la main). Avant le schéma à la demande : 30 360.
/// 0.6-0 (2026-11-27) : 7 853 avec les 13 commandes de la fondation 0.6 (formes, comportements,
/// caméra, calques d'effets, effets de piste), plafond inchangé ; il reste ~190 tokens.
/// 0.6-G (2026-11-27) : 8 063 avec les 6 commandes des groupes (`AddGroup`, `SetAutoLayout`,
/// `SetGroupBackground`, `SetLayoutItem`, `ReorderLayoutItem`, `Ungroup`) : plafond relevé à 8 250
/// (~190 tokens de marge à nouveau).
/// 0.6-E (2026-11-27) : 8 243 avec `apply_preset` (314 tokens, préréglages listés depuis `presets/*.json`),
/// payés en resserrant le prompt (règle « Motion » réécrite : plus de « no camera », préréglages d'abord) et
/// la description de `cut_list` ; plafond inchangé, il reste ~7 tokens : le prochain ajout devra économiser
/// ailleurs ou relever le plafond après mesure.
/// 0.6.3 (2026-11-28) : 8 350 avec les 4 commandes des sous-titres (`AddCaptions`, `SplitCaption`, `MergeCaptions`,
/// `ShiftCaptions`, ~107 tokens de catalogue) : plafond relevé à 8 400 (~50 tokens de marge).
/// 0.6.5 (2026-11-29) : +~120 avec `PinSpeedFrame`, `UnpinSpeedFrame`, `StretchClip` et `keep_duration` (100 tokens de
/// catalogue mesurés, ~20 de prompt) : ~8 470, plafond relevé à 8 500.
/// 0.6.5, fusion (2026-11-29) : 8 834 avec les skills `genez.*` 1.1.0 (instructions de `genez.gaming` réécrites, ~+320
/// tokens, payés seulement quand l'utilisateur coche ce skill ; la demande type de ce test le coche) : plafond 8 850.
/// Refonte des effets (2026-11-29, FX-0 à FX-4) : 8 886 avec les 13 nouveaux types d'effets nommés dans la règle
/// « Effects » du prompt (~50 tokens ; `SetEffectLut` réservée à l'app, hors catalogue) : plafond relevé à 8 900.
/// Looks des sous-titres (2026-11-30, manques TikTok) : 9 003 avec `look` et `style` dans `add_captions`
/// (+98, retouches décrites en une phrase plutôt qu'une propriété par champ, qui coûtait +247) et `captions`
/// de `cut_list` / `assemble` qui accepte un look (+16) : plafond relevé à 9 050.
/// Attaques du son (2026-11-30) : 9 116 avec l'outil `get_hits` (113 tokens : liste ou aimant `near`) :
/// plafond relevé à 9 150.
/// Mises en page (2026-11-30) : 9 193 avec `layout.*` dans `apply_preset` (+77 : noms, `layout` et sa phrase) :
/// plafond relevé à 9 220.
/// Un dépassement veut dire qu'un outil, le prompt ou l'état de l'éditeur a grossi : le
/// mesurer (`report_the_size_of_a_new_gaming_request`) avant de relever le plafond.
/// Manques P2 (2026-11-30) : +80 environ (6 noms de préréglages en plus dans `apply_preset`, `SetBlendMode` au
/// catalogue, `blur_fill`). Fusion P1 + P2 : 9 284 mesurés, plafond 9 300.
/// Qui parle (2026-11-30) : 9 406 avec l'outil `cut_to_speaker` (+122 : nom, description d'une ligne, 5 champs) :
/// plafond relevé à 9 420.
/// Bruitages (2026-11-30) : 9 454 avec `place_sound` (+170 : 20 ids de la banque, `sounds` / `at_f` / `gain_db`),
/// plafond relevé à 9 470.
/// Recadrage sur le visage (2026-11-30) : 9 293 avec `layout.reframe` (+9 : le nom et quatre mots ; `layout.follow`
/// est dans les skills, pas dans le schéma : +18 mesurés avec), plafond inchangé.
/// Fusion des quatre chantiers (qui parle, bruitages, kit de marque, recadrage) : 9 596 mesurés, plafond 9 610.
/// Qui parle = bouche + voix (2026-11-30) : 9 609 mesurés avec `layout.mics` dans la phrase de `layout` d'`apply_preset`
/// (+13 : « mics (reframe: audio clips, left to right) » ; la règle complète est dans les skills), plafond 9 620.
/// Suivi d'une zone (2026-11-30) : +34 avec le préréglage `track` (une phrase dans `apply_preset`, `region` dans
/// `layout`), +18 avec `SetMaskParent` au catalogue. Fusion avec « qui parle » : 9 661 mesurés, plafond 9 680.
/// `look_media` (2026-12-01, voir un média hors de la timeline) : +144, 9 805 mesurés, plafond 9 820.
/// Bob agit au lieu de demander (2026-12-01) : règle « Act, don't ask » et ligne `look_media` du prompt, +74,
/// 9 879 mesurés, plafond 9 890.
/// Média pas encore transcrit (2026-12-01) : règle « A media not transcribed yet » (un bouton de l'app, jamais un
/// libellé de l'interface cité par Bob), +56, 9 935 mesurés, plafond 9 950.
/// Plusieurs séquences (`assemble` `place: sequences`, une ligne du prompt) et `look_media` en UN appel (+71) :
/// 10 006 mesurés, plafond 10 020.
/// Toujours une réponse écrite (2026-12-01, « ALWAYS end with 1 to 3 sentences ») : +3, 10 009 mesurés.
/// Temps m:ss dans les réponses, jamais de numéros d'image (2026-12-01) : +16, 10 025 mesurés, plafond 10 040.
/// `max_s` d'`assemble` (durée demandée tenue par Rust) : +26, 10 051 mesurés, plafond 10 060.
/// `title.hook` (carte d'accroche construite par Rust) dans `apply_preset` : +27, 10 078 mesurés, plafond 10 090.
/// Outil `draw` (SVG converti en formes et textes natifs, 2026-12-01) : +150, 10 228 mesurés, plafond 10 240.
/// Médias libres en ligne (2026-12-01) : `find_media` (106) et `use_media` (118) + une ligne du prompt, +251,
/// 10 329 mesurés, plafond 10 340.
/// Les deux ensemble (fusion du 2026-12-01) : 10 479 mesurés, plafond 10 490.
/// Rushes bruts (prises répétées, `style.spelling` des sous-titres, 2026-12-01) : +86, 10 576 mesurés,
/// plafond 10 590.
/// `remaining` de `get_retakes` (hors-texte des rushes bruts) : +26, 10 602 mesurés, plafond 10 610.
/// Brouillon par couches (`finish_edit` + consigne, 2026-12-01) : +163, 10 773 mesurés, plafond 10 780.
/// Bob v2 (`get_dossier` de toute la séquence, `keep_lines`, consigne des rushes bruts et des extraits, 2026-12-01) : 11 122 mesurés,
/// plafond 11 130.
/// Questions à choix (`ask_user`), `add_accents`, `study_style` (2026-12-02) : 11 544 mesurés, plafond 11 560.
/// Boîte à outils (`commands::TOOLBOX`, 59 commandes avancées citées par leur nom seul) et masques, ralenti,
/// tangentes, coller les attributs, style des sous-titres ouverts à Bob (2026-12-02) : 10 440 mesurés, plafond 10 460.
/// `svg.decompose` dans `apply_preset` (Bob décompose un SVG en calques, 2026-12-02) : +29, 10 469 mesurés, plafond 10 480.
/// Médias sans parole (gameplay, musique, sport) montés sur l'image et le son, jamais en attente de mots (2026-12-02) :
/// +69, 10 538 mesurés, plafond 10 550. Dérush de l'essai du 2026-12-02 (passages de plusieurs rushes par
/// `assemble`, dernière prise complète, contenu d'une promo, rien laissé à la main, transcription relancée par
/// l'app) : +106, 10 644 mesurés, plafond 10 660. Correction des transcripts par Haiku (`fix_transcripts`, outil
/// propre à Bob) et réponse écrite pour l'utilisateur (2026-12-02) : +211, 10 855 mesurés, plafond 10 870.
/// `compare_takes` (prises d'une même phrase arbitrées par le modèle vidéo) et correction des noms faite
/// d'office (consigne retirée) : +105, 10 960 mesurés, plafond 10 970. Formule de fin et prises face caméra
/// dans la consigne promo (essai 4) : +25, 10 985 mesurés, plafond 11 000. Essais 5 et 6 (assemble
/// compare les prises lui-même, rushes d'un texte = la vidéo finie) : +21, 11 006 mesurés, plafond 11 020.
/// Illustrations (2026-12-03 : photo ou vidéo du web au-dessus, chiffre qui défile `count_up`, dessin,
/// bruitages nommés ; « you cannot import media » corrigé) : +135, 11 365 mesurés, plafond 11 380.
/// Bob v1 (2026-12-03, décision de l'utilisateur : dérush, habillage de la sélection, questions) : outils de
/// lecture, `derush`, `make_selection`, `style_selection`, `ask_user` et prompt réécrit ; plus aucun outil de
/// montage ni catalogue des commandes : 4 085 mesurés (outils 1 682), plafond 4 100.
const BASE_REQUEST_CEILING: usize = 4_100;

#[test]
fn a_new_request_stays_under_its_token_ceiling() {
    let total = total(&measure(&gaming_request().body));
    assert!(
        total <= BASE_REQUEST_CEILING,
        "new request: {total} estimated tokens, ceiling {BASE_REQUEST_CEILING}"
    );
}
