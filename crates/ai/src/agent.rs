//! Agent de montage (knowledge/06, brique 3) : une demande en langage naturel devient UNE
//! transaction proposée, jamais appliquée ici.
//!
//! Boucle :
//! 1. le modèle peut appeler des requêtes en lecture seule (`queries`) ;
//! 2. il propose une transaction avec `propose_transaction` ;
//! 3. elle est validée en dry-run sur une copie du projet ; si elle est invalide, l'erreur
//!    lui est renvoyée (3 tentatives au plus) ;
//! 4. la transaction valide est rendue à l'appelant, qui la montre en prévisualisation.
//!
//! Les mêmes outils servent au serveur MCP (`mcp`) : aucune logique propre au MCP.

use crate::assemble::{self, ASSEMBLE};
use crate::captions::{self, ADD_CAPTIONS};
pub use crate::commands::proposal_schema;
use crate::commands::{self, DESCRIBE_COMMANDS};
use crate::context::{self, ContextRef};
use crate::cut_list::{self, CUT_LIST};
use crate::layering;
use crate::llm::{
    CreditReceipt, DemandShape, LlmConfig, LlmError, ProviderKind, StopReason, ToolDef, ToolImage,
    ToolResult, Transport, Turn, Usage, build_request, demand_usage, estimate_credits,
    parse_response, without_image_data,
};
use crate::look::{self, LOOK_SEQUENCE};
use crate::look_media::{self, LOOK_MEDIA};
use crate::outline::{self, Outline};
use crate::presets::{self, APPLY_PRESET};
use crate::queries::{self, ClipFilter};
use crate::review;
use crate::sfx::{self, PLACE_SOUND, SoundFile};
use crate::signals::{self, Signals};
use crate::silences::{SilenceParams, SilencePlan, TimelineCut};
use crate::speakers::{self, CUT_TO_SPEAKER};
use crate::transcript::Transcript;
use crate::watch::{self, WATCH};
use editor_core::ids::ClipId;
use editor_core::model::{Project, Sequence};
use editor_core::{
    Command, Flicks, Origin, PreviewDiff, Rational, Transaction, apply_transaction, editor::diff,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;

/// Ce que l'interface sait et que le projet ne contient pas.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct UiContext {
    /// Clips sélectionnés sur la timeline.
    pub selected_clips: Vec<String>,
    /// Médias sélectionnés dans le panneau Médias.
    pub selected_media: Vec<String>,
    /// Position de la tête de lecture.
    pub playhead: Flicks,
    /// Langue de l'interface (`fr`, `en`) : celle des réponses et des réglages par défaut.
    pub language: String,
}

/// Ce dont l'agent a besoin de l'application. L'app l'implémente avec l'état réel ; les
/// tests avec un projet en mémoire.
pub trait AgentHost {
    /// Le projet courant (une copie : les collections persistantes la rendent bon marché).
    fn project(&self) -> Project;
    fn ui_context(&self) -> UiContext;
    /// Le transcript d'un média, s'il a été transcrit.
    fn transcript(&self, media: &str) -> Option<Transcript>;
    /// Le plan de suppression des silences pour ces clips (calculé, pas appliqué).
    fn silences(&self, clips: &[ClipId], params: &SilenceParams) -> Result<SilencePlan, String>;
    /// Paramètres de silence par défaut (dépendent de la langue).
    fn default_silence_params(&self) -> SilenceParams;
    /// Images composées de la séquence active de `project` au début de chacune de ces images, le
    /// plus grand côté à `size` pixels (PNG), rendues en local par le compositing de l'export
    /// (`look_sequence`). `project` : le projet courant, ou la proposition en cours d'autocritique.
    /// Par défaut : pas de rendu (hôtes de test sans GPU).
    fn render_sequence(
        &self,
        project: &Project,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        let _ = (project, times, size);
        Err("rendering is not available here".into())
    }
    /// Images du média lui-même (pas du montage) à ces instants du média, le plus grand côté à
    /// `size` pixels, en JPEG (`look_media`). Une image fixe : une seule image, `times` = `[0]`.
    /// Bloquant (décodage). Par défaut : indisponible.
    fn render_media(
        &self,
        media: &editor_core::model::MediaAsset,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        let _ = (media, times, size);
        Err("looking at media is not available here".into())
    }
    /// Sommaire du média (`outline`), fait une fois et gardé par l'hôte. Par défaut : aucun.
    fn outline(&self, media: &str) -> Option<Outline> {
        let _ = media;
        None
    }
    /// Signaux mesurés en local sur l'image et le son du média (`signals`), une fois et gardés
    /// par l'hôte. Ne BLOQUE JAMAIS (2026-12-01) : pas encore mesurés, l'hôte lance la mesure en
    /// arrière-plan et rend `None` (voir `signals_eta`). Par défaut : aucun.
    fn signals(&self, media: &str) -> Option<Signals> {
        let _ = media;
        None
    }
    /// Secondes qu'il reste, à peu près, à la mesure des signaux du média faite en arrière-plan ;
    /// `None` : aucune mesure en cours. Par défaut : aucune.
    fn signals_eta(&self, media: &str) -> Option<u32> {
        let _ = media;
        None
    }
    /// Visages de la plage `range` du média (instants du média, `faces` : YuNet en local dans un
    /// processus à part), mesurés au premier besoin et gardés par l'hôte (`layout.reframe`). Une
    /// analyse longue part en arrière-plan : l'erreur le dit à Bob. Par défaut : indisponible.
    fn faces(&self, media: &str, range: (Flicks, Flicks)) -> Result<crate::faces::Faces, String> {
        let _ = (media, range);
        Err("faces are not measured here".into())
    }
    /// Suit une zone d'un média (`track`, corrélation de motif dans un processus à part) :
    /// `apply_preset` `track`. Par défaut : indisponible.
    fn track_region(
        &self,
        media: &str,
        request: &crate::track::Request,
    ) -> Result<crate::track::Track, String> {
        let _ = (media, request);
        Err("tracking is not available here".into())
    }
    /// Réponse d'un modèle vidéo (Gemini) qui a regardé et écouté `[start, end)` de la séquence
    /// active (`watch`). Par défaut : indisponible (le passage par le proxy de crédits reste à
    /// faire).
    fn watch(&self, start: Flicks, end: Flicks, question: &str) -> Result<String, String> {
        let _ = (start, end, question);
        Err("watching is not available here".into())
    }
    /// Extrait un bruitage de la banque embarquée dans le dossier des données et rend (chemin,
    /// empreinte) pour l'importer (`place_sound`). Par défaut : indisponible.
    fn sound_file(&self, sound: &editor_sounds::Sound) -> Result<SoundFile, String> {
        let _ = sound;
        Err("the sound bank is not available here".into())
    }
    /// Skills installés et activés, pour un client MCP (prompts et `get_skill`). Bob, lui,
    /// reçoit seulement ceux cochés dans la conversation (`AgentRequest::skills`). Par défaut : aucun.
    fn skills(&self) -> Vec<crate::mcp::McpSkill> {
        Vec::new()
    }
    /// Le kit de marque actif du compte (docs/compte/kit-de-marque.md), lu par Bob dans l'état
    /// de l'éditeur et appliqué par `apply_preset` `brand.*`. Par défaut : aucun.
    fn brand_kit(&self) -> Option<editor_core::brand::BrandKit> {
        None
    }
}

/// Ce qu'un outil en lecture seule renvoie au modèle : du texte (JSON), et parfois des images.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    pub text: String,
    pub images: Vec<ToolImage>,
}

/// Exécute un outil en lecture seule (requêtes et `look_sequence`). `Err` : message pour le
/// modèle.
pub fn run_tool(host: &dyn AgentHost, name: &str, input: &Value) -> Result<ToolOutput, String> {
    if name == LOOK_SEQUENCE {
        return look_at(host, &host.project(), input);
    }
    if name == LOOK_MEDIA {
        let project = host.project();
        let request = look_media::parse(&project, input)?;
        let images = host.render_media(&request.media, &request.times, request.size)?;
        return Ok(ToolOutput {
            text: look_media::describe(&project, &request, &images).to_string(),
            images,
        });
    }
    if name == WATCH {
        let project = host.project();
        let sequence = project.active().ok_or("no active sequence")?;
        let request = watch::parse(sequence, input)?;
        let answer = host.watch(request.start, request.end, &request.question)?;
        return Ok(ToolOutput {
            text: answer,
            images: Vec::new(),
        });
    }
    if name == DESCRIBE_COMMANDS {
        return commands::run_describe(input).map(|value| ToolOutput {
            text: value.to_string(),
            images: Vec::new(),
        });
    }
    run_query(host, name, input).map(|value| ToolOutput {
        text: value.to_string(),
        images: Vec::new(),
    })
}

/// Taille de requête au-delà de laquelle les images partent : la limite du proxy de crédits
/// (1 048 576 octets, `routes/llm.ts` de genez-suite-web) moins une marge pour l'enveloppe.
pub const MAX_REQUEST_BYTES: usize = 1_000_000;

/// Taille du corps JSON tel qu'il sera envoyé.
fn request_bytes(body: &Value) -> usize {
    serde_json::to_vec(body).map_or(0, |bytes| bytes.len())
}

/// Retire les images des résultats d'outils (seul le dernier tour en porte) et le dit au modèle.
/// `false` s'il n'y avait aucune image à retirer.
fn drop_last_images(turns: &mut [Turn]) -> bool {
    let mut dropped = false;
    for turn in turns.iter_mut() {
        if let Turn::ToolResults(results) = turn {
            for result in results.iter_mut().filter(|r| !r.images.is_empty()) {
                result.images.clear();
                result.content.push_str(
                    "\n[The images were dropped: the request was too large. Ask again for \
                    fewer instants or a smaller size.]",
                );
                dropped = true;
            }
        }
    }
    dropped
}

/// `look_sequence` sur ce projet : le courant, ou la proposition que Bob relit.
fn look_at(host: &dyn AgentHost, project: &Project, input: &Value) -> Result<ToolOutput, String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let request = look::parse(sequence, input)?;
    let images = host.render_sequence(project, &request.times, request.size)?;
    Ok(ToolOutput {
        text: look::describe(sequence, &request, &images).to_string(),
        images,
    })
}

/// Autocritique visuelle : les images de la proposition aux instants de `review::look_times`
/// (titres, effets, animations), rendues sans que Bob le demande. Rien si la proposition ne
/// change pas l'image ou si l'hôte ne sait pas rendre (le rapport textuel reste).
fn review_looks(host: &dyn AgentHost, before: &Project, after: &Project) -> Option<ToolOutput> {
    let times = review::look_times(before, after);
    let sequence = after.active()?;
    if times.is_empty() {
        return None;
    }
    let frames: Vec<i64> = times
        .iter()
        .map(|t| t.to_frame_floor(sequence.fps))
        .collect();
    look_at(host, after, &json!({ "frames": frames })).ok()
}

/// Nom de l'outil qui propose la transaction.
pub const PROPOSE: &str = "propose_transaction";
/// Sommaire d'un média (plan sobriété, perception-v1 §8.1).
pub const GET_OUTLINE: &str = "get_outline";
/// Attaques fortes du son d'un clip, en images de la timeline (manques TikTok, 2026-11-30).
pub const GET_HITS: &str = "get_hits";
/// L'aimant de `get_hits` : une coupe prévue à 3 images au plus d'une attaque s'y cale.
const HIT_SNAP_FRAMES: i64 = 3;
/// Attaques rendues au plus par `get_hits` sans `near` (une musique de 3 min en a ~400).
const MAX_HITS: usize = 200;
/// Au-delà, `get_transcript` exige une plage : 45 min de transcript = ≈ 51 000 tokens.
pub const LONG_MEDIA_S: i64 = 600;
/// Plage la plus longue que `get_transcript` rend en une fois.
pub const MAX_TRANSCRIPT_RANGE_S: i64 = 300;
/// Passages rendus au plus par `search_transcripts`.
const MAX_SEARCH_HITS: usize = 15;

/// Marque d'un outil qui ne trouve rien parce que le média n'a pas de transcript : l'étape est
/// montrée « pas encore transcrite » (pas une erreur) et l'UI propose de transcrire le média.
pub const NOT_TRANSCRIBED: &str = "not transcribed yet";

/// `get_outline` sans sommaire : nom, durée, transcription et signaux, rendus tout de suite. Les
/// signaux pas encore mesurés le sont en arrière-plan par l'hôte : Bob n'attend jamais.
fn media_status(
    host: &dyn AgentHost,
    media: &str,
    fps: Rational,
    measured: Option<String>,
) -> Result<String, String> {
    let project = host.project();
    let asset = project
        .media
        .iter()
        .find(|m| m.id.0 == media)
        .ok_or_else(|| format!("unknown media `{media}`"))?;
    let name = std::path::Path::new(&asset.path)
        .file_name()
        .map_or(media.to_string(), |n| n.to_string_lossy().into_owned());
    let mut out = format!("Media `{media}` ({name})");
    if let Some(info) = &asset.info {
        out += &format!(
            ", {} long ({}f)",
            review::clock(info.duration),
            info.duration.to_frame_floor(fps)
        );
    }
    if host.transcript(media).is_none() {
        out += &format!(". It is {NOT_TRANSCRIBED}: no outline, no words.");
    } else {
        out += ". No outline could be made: use `search_transcripts`, or `get_transcript` with a range.";
    }
    match (measured, host.signals_eta(media)) {
        (Some(signals), _) => out += &format!("\n{signals}"),
        (None, Some(eta)) => {
            out += &format!(
                "\nSignals (shots, motion, loudness) are being measured in the background, ready \
                in about {} min.",
                eta.div_ceil(60).max(1)
            )
        }
        (None, None) => {}
    }
    Ok(out)
}

/// Les médias sans transcript visés par un outil (`media`, ou les médias des `clips`) ; sans
/// cible (`search_transcripts`), ceux du projet qui ont du son, trois au plus.
fn untranscribed_media(host: &dyn AgentHost, input: &Value) -> Vec<String> {
    let project = host.project();
    let mut wanted: Vec<String> = Vec::new();
    if let Some(media) = input.get("media").and_then(Value::as_str) {
        wanted.push(media.to_string());
    } else if let Some(clips) = input.get("clips").and_then(Value::as_array) {
        let ids: Vec<&str> = clips.iter().filter_map(Value::as_str).collect();
        for sequence in &project.sequences {
            for clip in sequence.tracks.iter().flat_map(|t| t.clips.iter()) {
                if let Some(media) = clip.media()
                    && ids.contains(&clip.id.0.as_str())
                    && !wanted.contains(&media.0)
                {
                    wanted.push(media.0.clone());
                }
            }
        }
    } else {
        wanted = project
            .media
            .iter()
            .filter(|m| m.info.as_ref().is_some_and(|i| i.audio_streams > 0))
            .map(|m| m.id.0.clone())
            .collect();
    }
    wanted
        .into_iter()
        .filter(|m| project.media.iter().any(|a| &a.id.0 == m) && host.transcript(m).is_none())
        .take(3)
        .collect()
}

/// Le transcript, réduit à la plage demandée (`start_f`, `end_f` en images du média). Sans
/// plage, un média long est refusé : Bob lit d'abord le sommaire.
fn transcript_range(t: &Transcript, input: &Value, fps: Rational) -> Result<Transcript, String> {
    let range = (
        input.get("start_f").and_then(Value::as_i64),
        input.get("end_f").and_then(Value::as_i64),
    );
    let length = t.segments.last().map_or(0.0, |s| s.end);
    let (start, end) = match range {
        (Some(a), Some(b)) if b > a => (
            Flicks::from_frame(a, fps).0 as f64 / editor_core::time::FLICKS_PER_SECOND as f64,
            Flicks::from_frame(b, fps).0 as f64 / editor_core::time::FLICKS_PER_SECOND as f64,
        ),
        (None, None) if length <= LONG_MEDIA_S as f64 => return Ok(t.clone()),
        (None, None) => {
            return Err(format!(
                "this transcript is long ({} min): call `{GET_OUTLINE}` first, then \
                `get_transcript` with `start_f` and `end_f` (at most {MAX_TRANSCRIPT_RANGE_S} s), \
                or `search_transcripts`",
                (length / 60.0).round()
            ));
        }
        _ => return Err("give both `start_f` and `end_f`, with `end_f` after `start_f`".into()),
    };
    if end - start > MAX_TRANSCRIPT_RANGE_S as f64 {
        return Err(format!(
            "at most {MAX_TRANSCRIPT_RANGE_S} s per call: split the range"
        ));
    }
    let mut out = t.clone();
    out.segments.retain(|s| s.end > start && s.start < end);
    Ok(out)
}

/// Les outils exposés au modèle : requêtes en lecture seule + `propose_transaction`, dont le
/// schéma est généré depuis `schema/commands.json` (le schéma des commandes du core).
pub fn tool_definitions() -> Vec<ToolDef> {
    let object = |properties: Value, required: &[&str]| json!({"type": "object", "properties": properties, "required": required});
    let clips = json!({"type": "array", "items": {"type": "string"},
        "description": "Clip ids (audio or linked video clips)."});
    vec![
        ToolDef {
            name: "get_sequence_summary".into(),
            description: "The active sequence again (same format as in the editor state), up to \
                400 clips."
                .into(),
            input_schema: object(json!({}), &[]),
        },
        ToolDef {
            name: "get_selection".into(),
            description: "Ids of the selected timeline clips and Media panel media.".into(),
            input_schema: object(json!({}), &[]),
        },
        ToolDef {
            name: "get_playhead".into(),
            description: "Playhead position (`playhead_f`).".into(),
            input_schema: object(json!({}), &[]),
        },
        ToolDef {
            name: "get_clips_in_range".into(),
            description: "Clips overlapping the timeline frames [start_f, end_f), all tracks."
                .into(),
            input_schema: object(
                json!({"start_f": {"type": "integer"}, "end_f": {"type": "integer"}}),
                &["start_f", "end_f"],
            ),
        },
        ToolDef {
            name: "find_clips".into(),
            description: "Find clips by source file name (case-insensitive substring), track, \
                media, kind or enabled state. Every filter is optional."
                .into(),
            input_schema: object(
                json!({
                    "name": {"type": "string"},
                    "track": {"type": "string"},
                    "media": {"type": "string"},
                    "kind": {"type": "string", "enum": ["video", "audio"]},
                    "enabled": {"type": "boolean"}
                }),
                &[],
            ),
        },
        ToolDef {
            name: GET_OUTLINE.into(),
            description: "Outline of a media: for speech, summary, parts with bounds, highlights \
                (funny, strong, quotes, ad) and misheard names; for every media, signals measured \
                on picture and sound (shot cuts, motion, loudest moments, silences, music beat). \
                Read it FIRST for any question or edit on a long media, then read only the ranges \
                you need."
                .into(),
            input_schema: object(json!({"media": {"type": "string"}}), &["media"]),
        },
        ToolDef {
            name: GET_HITS.into(),
            description: "Timeline frames of the strong sound hits (drum, struck note, impact) \
                of a clip, in [start_f, end_f): cut ON them. `near`: your planned cut frames, \
                each snapped to a hit within 3 frames."
                .into(),
            input_schema: object(
                json!({
                    "clip": {"type": "string"},
                    "start_f": {"type": "integer"},
                    "end_f": {"type": "integer"},
                    "near": {"type": "array", "items": {"type": "integer"}}
                }),
                &["clip"],
            ),
        },
        ToolDef {
            name: "get_transcript".into(),
            description: format!(
                "Transcript of a media by sentence: `media_f` (media time) and, for each clip \
                showing it, `on` (timeline frames). Give `start_f` and `end_f` (MEDIA frames, at \
                most {MAX_TRANSCRIPT_RANGE_S} s); without them only a media shorter than \
                {LONG_MEDIA_S} s is returned whole. `words: true` adds `[word, start_f, end_f]` \
                on the first `on` clip (about 0.1 s precise): ask only to cut on a word."
            ),
            input_schema: object(
                json!({"media": {"type": "string"}, "words": {"type": "boolean"},
                    "start_f": {"type": "integer"}, "end_f": {"type": "integer"}}),
                &["media"],
            ),
        },
        ToolDef {
            name: "search_transcripts".into(),
            description: "Search a phrase in ALL transcripts (case, accents, punctuation \
                ignored): passages in MEDIA frames (`media_f`) with their sentence. For \"find \
                where I talk about X\": `SetMediaRange` (kind `favorite`) on them, or clips built \
                from them."
                .into(),
            input_schema: object(json!({"query": {"type": "string"}}), &["query"]),
        },
        ToolDef {
            name: "get_silences".into(),
            description: "Detect silences (voice activity) in clips. Returns `cut_list`: pass it \
                as `clips` to the `cut_list` tool, unchanged, to remove them."
                .into(),
            input_schema: object(
                json!({
                    "clips": clips.clone(),
                    "min_silence_s": {"type": "number", "description": "Default 0.5."},
                    "margin_s": {"type": "number",
                        "description": "Kept around speech. Default 0.15."},
                    "failed_takes": {"type": "boolean",
                        "description": "Also remove failed takes. Default false."},
                    "repetitions": {"type": "boolean",
                        "description": "Also remove a word said twice in a row (« fin... fin »). Default false."}
                }),
                &["clips"],
            ),
        },
        ToolDef {
            name: "get_retakes".into(),
            description: "Failed takes (a sentence abandoned and started again) in the \
                transcript of clips: removed and kept take (text, media frames), and `cut_list` \
                that removes them (pass it to the `cut_list` tool)."
                .into(),
            input_schema: object(json!({"clips": clips}), &["clips"]),
        },
        look::tool_definition(),
        look_media::tool_definition(),
        cut_list::tool_definition(),
        captions::tool_definition(),
        speakers::tool_definition(),
        assemble::tool_definition(),
        presets::tool_definition(),
        sfx::tool_definition(),
        ToolDef {
            name: DESCRIBE_COMMANDS.into(),
            description: "Exact JSON schema of the named commands (fields, types, enums, \
                examples). Call it once, for all the commands you will use whose fields are not \
                obvious from the catalog in `propose_transaction`."
                .into(),
            input_schema: commands::describe_tool_input(),
        },
        ToolDef {
            name: PROPOSE.into(),
            description: format!(
                "Propose ONE transaction (label + commands) answering the request. It is \
                validated on a copy of the project; if invalid, the error (with the schema of the \
                faulty command) is returned and you fix it. If valid, the user previews it and \
                applies it or not.\n{}",
                command_catalog()
            ),
            input_schema: commands::light_proposal_schema(),
        },
    ]
}

/// Le catalogue des commandes, avec la façon de le lire. Partagé avec le MCP.
pub fn command_catalog() -> String {
    format!(
        "Commands: `Name required [optional]: summary`. Each command is an object \
        `{{\"type\": Name, ...fields}}`.\n{}",
        commands::catalog()
    )
}

/// Exécute une requête en lecture seule. `Err` : message renvoyé au modèle.
pub fn run_query(host: &dyn AgentHost, name: &str, input: &Value) -> Result<Value, String> {
    let fps = queries::agent_fps(&host.project());
    // Un instant de la timeline : `<key>_f` en images (la règle), ou `<key>_s` en secondes
    // (clients MCP plus anciens).
    let time = |key: &str| {
        if let Some(frame) = input.get(format!("{key}_f")).and_then(Value::as_i64) {
            return Ok(Flicks::from_frame(frame, fps));
        }
        input
            .get(format!("{key}_s"))
            .and_then(Value::as_f64)
            .map(|s| Flicks((s * editor_core::time::FLICKS_PER_SECOND as f64).round() as i64))
            .ok_or_else(|| format!("missing integer `{key}_f`"))
    };
    match name {
        "get_sequence_summary" => Ok(queries::sequence_summary(&host.project(), 400)),
        "get_selection" => {
            let ui = host.ui_context();
            Ok(json!({"clips": ui.selected_clips, "media": ui.selected_media}))
        }
        "get_playhead" => {
            let ui = host.ui_context();
            Ok(json!({"playhead_f": ui.playhead.to_frame_nearest(fps)}))
        }
        "get_clips_in_range" => Ok(queries::clips_in_range(
            &host.project(),
            time("start")?,
            time("end")?,
        )),
        "find_clips" => {
            let filter: ClipFilter =
                serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
            Ok(queries::find_clips(&host.project(), &filter))
        }
        "get_transcript" => {
            let media = input
                .get("media")
                .and_then(Value::as_str)
                .ok_or("missing string `media`")?;
            let words = input.get("words").and_then(Value::as_bool) == Some(true);
            match host.transcript(media) {
                Some(t) => {
                    let project = host.project();
                    let t = transcript_range(&t, input, queries::agent_fps(&project))?;
                    Ok(queries::transcript_on_timeline(&project, media, &t, words))
                }
                None => Err(format!(
                    "media `{media}` is {NOT_TRANSCRIBED}: no words to read."
                )),
            }
        }
        "search_transcripts" => {
            let query = input
                .get("query")
                .and_then(Value::as_str)
                .ok_or("missing string `query`")?;
            let project = host.project();
            let transcripts: Vec<_> = project
                .media
                .iter()
                .filter_map(|m| Some((m.id.clone(), host.transcript(&m.id.0)?)))
                .collect();
            if transcripts.is_empty() {
                return Err(format!(
                    "every media is {NOT_TRANSCRIBED}: no words to search."
                ));
            }
            let mut hits = queries::search_transcripts(&transcripts, query, MAX_SEARCH_HITS);
            // Rien pour la phrase exacte : chaque mot d'au moins 4 lettres, séparément (un nom
            // mal transcrit ou une formulation différente ne doit pas finir en « rien trouvé »).
            if hits.is_empty() {
                for word in query.split_whitespace().filter(|w| w.chars().count() >= 4) {
                    for hit in queries::search_transcripts(&transcripts, word, MAX_SEARCH_HITS) {
                        if hits.len() < MAX_SEARCH_HITS && !hits.contains(&hit) {
                            hits.push(hit);
                        }
                    }
                }
            }
            Ok(queries::transcript_hits_json(&project, &hits))
        }
        GET_OUTLINE => {
            let media = input
                .get("media")
                .and_then(Value::as_str)
                .ok_or("missing string `media`")?;
            let fps = queries::agent_fps(&host.project());
            let measured = host.signals(media);
            let outline = host.outline(media).map(|mut o| {
                // Un moment qui contient un pic sonore mesuré : rire ou réaction probable (les
                // rires du podcast de test sont les deux pics les plus forts).
                let loud = measured
                    .as_ref()
                    .map(|s| signals::loud_moments(&s.loudness, 12))
                    .unwrap_or_default();
                for m in &mut o.moments {
                    if let Some((_, db)) = loud
                        .iter()
                        .find(|(at, _)| (m.start - 3.0..=m.end + 3.0).contains(&(*at as f64)))
                    {
                        m.text += &format!(" [loud +{db:.0} dB here: laughter or reaction likely]");
                    }
                }
                outline::render(media, &o, fps)
            });
            let measured = measured.map(|s| signals::render(&s, fps));
            match (outline, measured) {
                (Some(o), Some(s)) => Ok(Value::String(format!("{o}{s}"))),
                (Some(text), None) => Ok(Value::String(text)),
                // Pas de sommaire : ce qu'on sait du média, TOUT DE SUITE (jamais d'attente).
                (None, measured) => media_status(host, media, fps, measured).map(Value::String),
            }
        }
        GET_HITS => {
            let id = input
                .get("clip")
                .and_then(Value::as_str)
                .ok_or("missing string `clip`")?;
            let project = host.project();
            let sequence = project.active().ok_or("no active sequence")?;
            let clip = sequence
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .find(|c| c.id.0 == id)
                .ok_or_else(|| format!("unknown clip `{id}`"))?;
            if clip.props.reversed {
                return Err("this clip plays backwards: no hits".into());
            }
            let media = clip.media().ok_or("this clip has no media")?;
            let measured = host
                .signals(&media.0)
                .ok_or("no sound measured for this media yet")?;
            let fps = sequence.fps;
            let frame = |key: &str| input.get(key).and_then(Value::as_i64);
            let from = frame("start_f").map_or(clip.timeline_start, |f| Flicks::from_frame(f, fps));
            let to = frame("end_f").map_or(clip.end(), |f| Flicks::from_frame(f, fps));
            let hits = signals::hit_frames(&measured.onsets, clip, fps, from, to);
            match input.get("near").and_then(Value::as_array) {
                Some(near) => {
                    let near: Vec<i64> = near.iter().filter_map(Value::as_i64).collect();
                    let snapped = signals::snap_to_hits(&near, &hits, HIT_SNAP_FRAMES);
                    Ok(json!({"snapped": snapped}))
                }
                None => {
                    let total = hits.len();
                    let mut out =
                        json!({"hits_f": hits.into_iter().take(MAX_HITS).collect::<Vec<_>>()});
                    if total > MAX_HITS {
                        out["more"] =
                            json!(format!("{} more: ask a later start_f", total - MAX_HITS));
                    }
                    Ok(out)
                }
            }
        }
        "get_silences" => {
            let clips: Vec<ClipId> = input
                .get("clips")
                .and_then(Value::as_array)
                .ok_or("missing array `clips`")?
                .iter()
                .filter_map(Value::as_str)
                .map(|id| ClipId(id.to_string()))
                .collect();
            let mut params = host.default_silence_params();
            if let Some(v) = input.get("min_silence_s").and_then(Value::as_f64) {
                params.min_silence = v;
            }
            if let Some(v) = input.get("margin_s").and_then(Value::as_f64) {
                params.margin = v;
            }
            // Bob ne retire les prises ratées que si la demande le dit (« et les ratés »).
            params.cut_retakes = input
                .get("failed_takes")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            params.cut_repetitions = input
                .get("repetitions")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let plan = host.silences(&clips, &params)?;
            let project = host.project();
            let sequence = project.active().ok_or("no active sequence")?;
            Ok(json!({
                "removed_f": seconds_to_frames(plan.removed_seconds, fps),
                "total_f": seconds_to_frames(plan.total_seconds, fps),
                "cut_list": cuts_by_clip(sequence, &clips, &plan.cuts),
            }))
        }
        "get_retakes" => {
            let clips: Vec<ClipId> = input
                .get("clips")
                .and_then(Value::as_array)
                .ok_or("missing array `clips`")?
                .iter()
                .filter_map(Value::as_str)
                .map(|id| ClipId(id.to_string()))
                .collect();
            retakes_json(host, &clips)
        }
        other => Err(format!("unknown tool `{other}`")),
    }
}

/// Prises ratées (US-4.4) des clips visés : chaque faux départ (texte retiré, texte gardé) et les
/// commandes qui retirent les prises abandonnées, comme `get_silences`.
fn retakes_json(host: &dyn AgentHost, clips: &[ClipId]) -> Result<Value, String> {
    let project = host.project();
    let sequence = project.active().ok_or("no active sequence")?;
    let fillers = host.default_silence_params().hesitations;
    // Un calcul par média : les clips d'un même rush partagent son transcript.
    let mut by_media: std::collections::HashMap<String, Vec<crate::retakes::Retake>> =
        std::collections::HashMap::new();
    let targets = sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter(|c| clips.contains(&c.id));
    for clip in targets {
        let Some(media) = clip.media() else { continue };
        if by_media.contains_key(&media.0) {
            continue;
        }
        if let Some(transcript) = host.transcript(&media.0) {
            let found = crate::retakes::find_retakes(&transcript.words(), &fillers);
            by_media.insert(media.0.clone(), found);
        }
    }
    if by_media.is_empty() {
        return Err(format!(
            "the media of these clips is {NOT_TRANSCRIBED}: no words to compare."
        ));
    }
    let spans_for = |clip: &editor_core::model::Clip| {
        clip.media()
            .and_then(|m| by_media.get(&m.0))
            .map(|found| found.iter().map(|r| r.removed).collect())
            .unwrap_or_default()
    };
    let plan = crate::silences::plan(
        sequence,
        clips,
        &spans_for,
        crate::silences::CutMode::Ripple,
        &format!("take-{}", editor_core::ids::new_id()),
    );
    let fps = sequence.fps;
    let span = |s: &crate::silences::Span| {
        [
            seconds_to_frames(s.start, fps),
            seconds_to_frames(s.end, fps),
        ]
    };
    // `BTreeMap` : ordre stable d'une requête à l'autre (cache de prompt).
    let by_media: std::collections::BTreeMap<_, _> = by_media.into_iter().collect();
    let retakes: Vec<Value> = by_media
        .iter()
        .flat_map(|(media, found)| {
            found.iter().map(move |r| {
                json!({
                    "media": media,
                    "removed_media_f": span(&r.removed),
                    "removed_text": r.removed_text,
                    "kept_media_f": span(&r.kept),
                    "kept_text": r.kept_text,
                })
            })
        })
        .collect();
    Ok(json!({
        "retakes": retakes,
        "removed_f": seconds_to_frames(plan.removed_seconds, fps),
        "cut_list": cuts_by_clip(sequence, clips, &plan.cuts),
    }))
}

/// Secondes (calcul des silences) → images, pour l'affichage au modèle seulement.
fn seconds_to_frames(seconds: f64, fps: Rational) -> i64 {
    (seconds * f64::from(fps.num) / f64::from(fps.den.max(1))).round() as i64
}

/// Les coupes d'un plan (silences, prises ratées) rangées par clip, au format `clips` de
/// `cut_list` : Bob les propose telles quelles avec `cut_list` au lieu de recopier des
/// commandes en flicks (la sortie coûte 5 fois l'entrée). Les coupes du plan sont déjà sur des
/// images entières.
fn cuts_by_clip(sequence: &Sequence, targets: &[ClipId], cuts: &[TimelineCut]) -> Value {
    let fps = sequence.fps;
    let mut entries: Vec<(ClipId, Vec<[i64; 2]>)> = Vec::new();
    for cut in cuts {
        let owner = sequence
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .filter(|c| targets.contains(&c.id))
            .find(|c| c.timeline_start <= cut.start && cut.end <= c.end());
        let Some(owner) = owner else { continue };
        let range = [
            cut.start.to_frame_nearest(fps),
            cut.end.to_frame_nearest(fps),
        ];
        match entries.iter_mut().find(|(id, _)| *id == owner.id) {
            Some((_, ranges)) => ranges.push(range),
            None => entries.push((owner.id.clone(), vec![range])),
        }
    }
    entries
        .iter()
        .map(|(id, ranges)| json!({"clip": id, "remove": ranges}))
        .collect()
}

/// Ce que le modèle envoie à `propose_transaction`.
#[derive(Deserialize)]
struct Proposed {
    label: String,
    /// Décodées une par une (`commands::decode`) : l'erreur cite la commande fautive.
    commands: Vec<Value>,
}

/// Une transaction proposée et validée en dry-run.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct ValidProposal {
    pub transaction: Transaction,
    pub diff: PreviewDiff,
    /// Corrections faites par `layering::fix`, dites à Bob (jamais envoyées à l'interface).
    #[serde(skip)]
    pub notes: Vec<String>,
}

/// Ajoute les corrections de pistes au texte rendu à Bob.
fn with_notes(text: String, valid: &ValidProposal) -> String {
    if valid.notes.is_empty() {
        text
    } else {
        format!("{text}\nTracks fixed by Bobine: {}", valid.notes.join(" "))
    }
}

/// Décode et valide une proposition sur une copie du projet. `Err` : message pour le modèle.
pub fn validate_proposal(project: &Project, input: &Value) -> Result<ValidProposal, String> {
    let proposed: Proposed = serde_json::from_value(input.clone())
        .map_err(|e| format!("invalid transaction JSON: {e}"))?;
    if proposed.commands.is_empty() {
        return Err("the transaction has no command".into());
    }
    let commands = commands::decode(&proposed.commands, queries::agent_fps(project))?;
    // Deuxième barrière, sur les commandes décodées : l'agent n'importe rien.
    if let Some(c) = commands.iter().find(|c| {
        matches!(
            c,
            Command::ImportMedia(_)
                | Command::SetMediaInfo(_)
                | Command::ImportFonts(_)
                | Command::SetMediaVector(_)
                | Command::SetSvgLayer(_)
                | Command::SetCaptionStyle(_)
                | Command::AddMask(_)
                | Command::RemoveMask(_)
                | Command::SetMask(_)
                | Command::SetMaskPath(_)
                | Command::PasteAttributes(_)
                | Command::SetRetime(_)
                | Command::SetEffectLut(_)
                | Command::RelinkMedia(_)
        )
    }) {
        return Err(format!("command not allowed for the assistant: {c:?}"));
    }
    validate_commands(project, proposed.label.trim(), commands)
}

/// Valide des commandes déjà décodées sur une copie du projet. Chemin des outils construits par
/// Rust (dont `place_sound`, seul à émettre un `ImportMedia`, pour un fichier de la banque).
fn validate_commands(
    project: &Project,
    label: &str,
    commands: Vec<Command>,
) -> Result<ValidProposal, String> {
    // Un clip graphique ajouté ne reste jamais caché sous une vidéo (0.6.3).
    let (commands, notes) = layering::fix(project, commands)?;
    let transaction = Transaction {
        label: label.to_string(),
        origin: Origin::Ai,
        commands,
    };
    let applied = apply_transaction(project, &transaction)
        .map_err(|e| format!("the transaction was rejected: {e}"))?;
    Ok(ValidProposal {
        diff: diff(project, &applied.project),
        transaction,
        notes,
    })
}

/// `cut_list` : construit la transaction de coupes (`cut_list::build`) puis la valide comme une
/// proposition écrite. Renvoie aussi le texte pour le modèle (coupes, images retirées).
pub fn propose_cuts(
    project: &Project,
    input: &Value,
    id_prefix: &str,
) -> Result<(ValidProposal, String), String> {
    propose_cuts_on_words(project, input, id_prefix, &|_| None)
}

/// `captions` de `cut_list` et `assemble` : `true` (look par défaut) ou les champs de look
/// d'`add_captions` ; `None` : pas de sous-titres.
fn captions_request(input: &Value) -> Option<Value> {
    match input.get("captions") {
        Some(Value::Bool(true)) => Some(json!({})),
        Some(look @ Value::Object(_)) => Some(look.clone()),
        _ => None,
    }
}

/// Comme `propose_cuts`, avec les mots des médias transcrits : un bord de coupe qui tombe dans
/// un mot est recalé sur le bord de ce mot (ce que font Bob et le MCP).
pub fn propose_cuts_on_words(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<crate::transcript::Word>>,
) -> Result<(ValidProposal, String), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let (label, mut commands, moved) = cut_list::build(sequence, input, id_prefix, words)?;
    let mut text = cut_list::summary(sequence, &commands);
    if moved > 0 {
        text +=
            &format!(" {moved} cut edge(s) fell inside a word and were moved to its nearest edge.");
    }
    // Sous-titres demandés avec l'extrait : calculés sur la séquence APRÈS les coupes et les
    // `commands` (9:16 compris), pour suivre exactement ce qui reste.
    if let Some(look) = captions_request(input) {
        let cut = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
        let after = apply_transaction(project, &cut.transaction)
            .map_err(|e| e.to_string())?
            .project;
        let shortened = after.active().ok_or("no active sequence")?;
        let captions = captions::build(shortened, &look, id_prefix, words)?;
        text += &format!(
            " {} caption(s) added on the words.",
            captions::count(&captions)
        );
        commands.extend(captions);
    }
    let valid = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
    Ok((valid, text))
}

/// `assemble` : passages d'un média recalés sur des phrases entières et montés bout à bout
/// (`assemble::build`), sous-titrés si demandé, validés comme une proposition écrite.
pub fn propose_assembly(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<crate::transcript::Word>>,
) -> Result<(ValidProposal, String), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let (label, built, mut text) = assemble::build(sequence, input, id_prefix, words)?;
    let Some(look) = captions_request(input) else {
        let valid = validate_proposal(project, &json!({"label": label, "commands": built}))?;
        return Ok((valid, text));
    };
    // Une part par séquence créée (`place: sequences`), sinon une seule : les sous-titres de
    // chaque part se posent sur SA séquence, active juste après ses commandes.
    let mut parts: Vec<Vec<Value>> = Vec::new();
    for command in built {
        if command["type"] == "CreateSequence" || parts.is_empty() {
            parts.push(Vec::new());
        }
        if let Some(part) = parts.last_mut() {
            part.push(command);
        }
    }
    let several = parts.len() > 1;
    let mut commands: Vec<Value> = Vec::new();
    let mut count = 0;
    for (n, part) in parts.into_iter().enumerate() {
        commands.extend(part.iter().cloned());
        let placed = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
        let after = apply_transaction(project, &placed.transaction)
            .map_err(|e| e.to_string())?
            .project;
        let active = after.active().ok_or("no active sequence")?;
        // Seulement sur les passages montés (début de la séquence), pas sur la vidéo qui suit.
        let length: i64 = part
            .iter()
            .filter(|c| c["type"] == "AddClip")
            .map(|c| {
                Flicks(c["duration"].as_i64().unwrap_or_default()).to_frame_nearest(active.fps)
            })
            .sum();
        let mut look = look.clone();
        look["start_f"] = json!(0);
        look["end_f"] = json!(length);
        let prefix = if several {
            format!("{id_prefix}-{n}")
        } else {
            id_prefix.to_string()
        };
        let captions = captions::build(active, &look, &prefix, words)?;
        count += captions::count(&captions);
        commands.extend(captions);
    }
    text += &format!("\n{count} caption(s) added on the words.");
    let valid = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
    Ok((valid, text))
}

/// `apply_preset` (0.6-E) : keyframes, caméra ou groupe d'un préréglage construits en Rust
/// (`presets::build`, mêmes calculs que l'interface), validés comme une proposition écrite.
pub fn propose_preset(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    playhead: Flicks,
) -> Result<(ValidProposal, String), String> {
    propose_preset_seen(
        project,
        input,
        id_prefix,
        playhead,
        &|_, _| Err("faces are not measured here".into()),
        &|_| None,
    )
}

/// `propose_preset` avec les visages mesurés par l'hôte (`layout.reframe`).
pub fn propose_preset_seen(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    playhead: Flicks,
    faces: &crate::faces::FacesOf<'_>,
    levels: &dyn Fn(&str) -> Option<Vec<f32>>,
) -> Result<(ValidProposal, String), String> {
    let (label, commands, text) =
        presets::build_seen(project, input, id_prefix, playhead, faces, levels)?;
    let valid = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
    Ok((valid, text))
}

/// `cut_to_speaker` : coupes de caméra sur les tours de parole mesurés (`speakers::build`),
/// validées comme une proposition écrite. `signals(média)` : les signaux mesurés du média.
pub fn propose_speaker_cuts(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    signals: &dyn Fn(&str) -> Option<Signals>,
    words: &dyn Fn(&str) -> Option<Vec<crate::transcript::Word>>,
) -> Result<(ValidProposal, String), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let (label, commands, turns) = speakers::build(
        sequence,
        input,
        id_prefix,
        &|media| signals(media).map(|s| s.levels),
        words,
    )?;
    let text = speakers::summary(&turns, &commands);
    let valid = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
    Ok((valid, text))
}

/// `place_sound` : bruitages de la banque posés au temps près. `file` : l'hôte extrait le son de
/// la banque et rend (chemin, empreinte).
pub fn propose_sound(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    file: &dyn Fn(&editor_sounds::Sound) -> Result<SoundFile, String>,
) -> Result<(ValidProposal, String), String> {
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Bruitages");
    let (commands, text) = sfx::build(project, input, id_prefix, file)?;
    let valid = validate_commands(project, label.trim(), commands)?;
    Ok((valid, text))
}

/// `apply_preset` qui choisit le chemin : `brand.*` pose le kit de marque (`propose_brand`), le
/// reste passe par `propose_preset_seen` (visages de l'hôte pour `layout.reframe`). Le MÊME
/// aiguillage pour Bob et le MCP.
pub fn propose_any_preset(
    host: &dyn AgentHost,
    input: &Value,
    id_prefix: &str,
) -> Result<(ValidProposal, String), String> {
    let preset = input.get("preset").and_then(Value::as_str).unwrap_or("");
    if preset == "track" {
        return propose_track(host, input, id_prefix);
    }
    match preset.strip_prefix("brand.") {
        Some(part) => {
            let kit = host
                .brand_kit()
                .ok_or("no brand kit: the user sets one in Settings > Brand (nothing to apply)")?;
            propose_brand(&host.project(), input, &kit, part, id_prefix)
        }
        None => propose_preset_seen(
            &host.project(),
            input,
            id_prefix,
            host.ui_context().playhead,
            &|media, range| host.faces(media, range),
            &|media| host.signals(media).map(|s| s.levels),
        ),
    }
}

/// `apply_preset` `track` : la zone `layout.region` (`[x, y, w, h]` en fractions du cadre de la
/// séquence) du clip `clips[0]` à l'image `at_f[0]` (défaut : tête de lecture) est suivie par
/// l'hôte (`AgentHost::track_region`), puis devient un objet nul animé (`track_null::build`).
pub fn propose_track(
    host: &dyn AgentHost,
    input: &Value,
    id_prefix: &str,
) -> Result<(ValidProposal, String), String> {
    let project = host.project();
    let sequence = project.active().ok_or("no active sequence")?;
    let clip_id = input
        .get("clips")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(Value::as_str)
        .ok_or("`clips`: name the video clip to track in")?;
    let clip = editor_core::parenting::find_clip(sequence, &ClipId(clip_id.into()))
        .ok_or_else(|| format!("no clip `{clip_id}` in the active sequence"))?;
    let at = input
        .get("at_f")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_i64)
        .map(|f| Flicks::from_frame(f, sequence.fps))
        .unwrap_or(host.ui_context().playhead);
    let region = track_region_of(input)?;
    let request = crate::track_null::request(&project, sequence, clip, at, region)?;
    let media = clip.media().ok_or("only a video can be tracked")?;
    let track = host.track_region(&media.0, &request)?;
    let (commands, summary) =
        crate::track_null::build(&project, sequence, clip, &track, at, id_prefix)?;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Suivi");
    let valid = validate_proposal(&project, &json!({"label": label, "commands": commands}))?;
    let fps = sequence.fps;
    let text = format!(
        "Valid. Shown to the user as a preview: null `{}` follows the region from frame {} to {} \
        (before: {}; after: {}). Attach layers to it with SetParent, a mask with SetMaskParent.",
        summary.null,
        summary.start.to_frame_floor(fps),
        summary.end.to_frame_floor(fps),
        crate::track_null::end_text(summary.before),
        crate::track_null::end_text(summary.after),
    );
    Ok((valid, text))
}

/// `layout.region` : `[x, y, w, h]`, coin haut gauche et taille en fractions du cadre.
fn track_region_of(input: &Value) -> Result<crate::track::Region, String> {
    let numbers: Vec<f64> = input
        .get("layout")
        .and_then(|l| l.get("region"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default();
    let [x, y, w, h] = numbers[..] else {
        return Err("`layout.region`: [x, y, w, h] of the region, fractions of the frame".into());
    };
    if !(w > 0.0 && h > 0.0 && w <= 1.0 && h <= 1.0) {
        return Err("`layout.region`: w and h are fractions of the frame (0 to 1)".into());
    }
    Ok(crate::track::Region {
        x: x + w / 2.0,
        y: y + h / 2.0,
        w,
        h,
    })
}

/// `apply_preset` `brand.<part>` : le kit de marque construit en Rust (`brand::build`). Les
/// commandes sûres (import du logo DU KIT, style des pistes de sous-titres) sont appliquées
/// d'abord, hors de la barrière « Bob n'importe rien » ; le reste est validé comme une
/// proposition écrite sur ce projet-là. `commands` de l'entrée est ignoré ici.
pub fn propose_brand(
    project: &Project,
    input: &Value,
    kit: &editor_core::brand::BrandKit,
    part: &str,
    id_prefix: &str,
) -> Result<(ValidProposal, String), String> {
    let plan = crate::brand::build(project, kit, part, id_prefix)?;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Kit de marque")
        .trim()
        .to_string();
    // Construites ici depuis le kit, sans rien de Bob : lues directement, hors de la liste des
    // commandes interdites de `commands::decode`.
    let trusted = plan
        .trusted
        .iter()
        .map(|c| serde_json::from_value::<Command>(c.clone()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("brand kit command: {e}"))?;
    let base = if trusted.is_empty() {
        project.clone()
    } else {
        apply_transaction(
            project,
            &Transaction {
                label: label.clone(),
                origin: Origin::Ai,
                commands: trusted.clone(),
            },
        )
        .map_err(|e| format!("the brand kit was rejected: {e}"))?
        .project
    };
    let (rest, notes) = if plan.commands.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        let valid = validate_proposal(&base, &json!({"label": label, "commands": plan.commands}))?;
        (valid.transaction.commands, valid.notes)
    };
    let transaction = Transaction {
        label,
        origin: Origin::Ai,
        commands: [trusted, rest].concat(),
    };
    let applied = apply_transaction(project, &transaction)
        .map_err(|e| format!("the brand kit was rejected: {e}"))?;
    let text = format!(
        "Valid. Shown to the user as a preview: brand kit {}.",
        plan.done.join(", ")
    );
    Ok((
        ValidProposal {
            diff: diff(project, &applied.project),
            transaction,
            notes,
        },
        text,
    ))
}

/// `add_captions` sans `look` : celui du kit de marque, s'il en a un.
pub fn with_brand_look(input: &Value, kit: Option<&editor_core::brand::BrandKit>) -> Value {
    let mut input = input.clone();
    if input.get("look").is_none()
        && let Some(look) = kit.and_then(|k| k.captions_look.clone())
        && let Some(object) = input.as_object_mut()
    {
        object.insert("look".into(), json!(look));
    }
    input
}

/// `add_captions` : sous-titres calés sur les mots de la séquence active, validés comme une
/// proposition écrite.
pub fn propose_captions(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<crate::transcript::Word>>,
) -> Result<(ValidProposal, String), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Sous-titres");
    let commands = captions::build(sequence, input, id_prefix, words)?;
    let text = format!(
        "Valid. Shown to the user as a preview: {} caption(s) on the spoken words.",
        captions::count(&commands)
    );
    let valid = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
    Ok((valid, text))
}

/// Le prompt système (en anglais, knowledge/06). `language` : langue de l'interface.
pub fn system_prompt(language: &str) -> String {
    let language = if language.starts_with("fr") {
        "French"
    } else {
        "English"
    };
    format!(
        "You are the editing assistant of Bobine, a video editor. The user asks in natural \
language. You answer with ONE proposal: `{CUT_LIST}` for an edit made of cuts, `{PROPOSE}` for \
anything else; the user previews it on the timeline and applies it or not.

Rules:
- Find ids and times with the read-only tools. Never guess an id.
- Times: every time you read is a frame number at the active sequence frame rate (`*_f`, `fps` in \
`sequence`; end frames are excluded). In commands write a time as \"<frames>f\" (\"125f\", \
\"-3f\" for a negative move); Bobine converts it exactly. Keyframe times count from the clip start. \
Only clip `props` and keyframe lists keep the raw unit, flicks (1 s = 705600000).
- Commands are listed in `{PROPOSE}`. For the exact fields of those you will use, ONE \
`{DESCRIBE_COMMANDS}` call naming them all.
- New ids (clips, tracks, markers, `id_prefix` fields) start with the editor state `ids` prefix and `-`.
- `transform.position`: offset of the clip center from the sequence center, in sequence pixels \
(+x right, +y down). Scale 1.0 = 100 %. Volume in dB (0 = unchanged). Opacity 0 to 1.
- \"The music\", \"the voice\", \"the interview\": find the clip by its file name or track.
- An edit made of cuts (highlights, dead parts, best moments, a shorter version) is a \
`{CUT_LIST}`: per clip, the frame ranges to keep or remove; list together the clips that must stay \
in sync (gameplay and facecam).
- Rough cut: \"remove the silences\": `get_silences`, `failed_takes` false; \"the hesitations\": also \
`repetitions: true` and `failed_takes: true` (blanks, « euh », words said twice, false starts); \"the \
blanks and the failed takes\": `get_silences` alone, `failed_takes` true; \"the failed takes\", \
\"the false starts\", \"keep only the last take\": `get_retakes`. Propose the returned `cut_list` \
as it is with `{CUT_LIST}` (one plan per proposal). Takes need a transcript. After removing takes, \
list each one in your answer as removed « … » / kept « … ».
- Captions / subtitles: `{ADD_CAPTIONS}` (exact spoken words, timed on the words), or `captions: true` in \
`{CUT_LIST}` for an extract; never write captions by hand.
- Passages put end to end (teaser, intro, best-of, \"the funniest moments in 1 min\"): `{ASSEMBLE}` \
(snaps them to whole sentences). A teaser or intro \"to open the video\" is `place: start`: it goes \
BEFORE the whole video, which stays complete. A separate best-of or extract is `place: \
new_sequence`; several extracts (\"5 TikTok clips\") are `place: sequences`, one sequence each, in ONE \
proposal. Only \"keep only\" or \"cut everything but\" removes the rest of the video (`{CUT_LIST}`).
- Logging rushes: \"find where I talk about X\", \"keep the best takes\": `SetMediaRange` (kind \
`favorite` or `rejected`, media frames) from `search_transcripts`, or an edit.
- Sequences (compositions): `CreateSequence`, `DuplicateSequence`, `SetActiveSequence`, \
`DeleteSequence` (never the last one). Format or frame rate: `SetSequenceSettings` with `conform` \
(`fit`, `fill`, `keep_pixel_size`). A vertical (9:16) version of a horizontal video: \
`SetSequenceSettings` 1080x1920 with `conform: fill` (centered crop, no automatic reframing): say \
that the crop is centered.
- Laughter, reactions, tone and music are not in the transcript. When `watch` is in your tools, \
watch the likely moments (loudest and funny moments of `get_outline`) BEFORE answering or \
choosing them, one call per moment; never offer to watch instead of doing it.
- `{LOOK_SEQUENCE}` renders the active sequence at the few frames you ask for. Before placing a \
title, effect or animation, look at the shot it goes on (one image): colors, free space, faces. \
Your self-review then shows your proposal rendered.
- Media the user mentions (\"look at my rushes\", \"which one is best lit\"): look at them with \
`{LOOK_MEDIA}`; never say you cannot see them. Several instants go in ONE call (up to 6); never look \
again at an image already seen.
- \"Lower the music under the voice\" (ducking) is a TRACK setting, computed live while playing \
and exporting: it follows every later edit, never write volume keyframes for it. ONE transaction: \
`SetTrackState` with `role: \"voice\"` on each voice track whose `role` is not already voice (the \
interview sound), and `SetTrackState` with `ducking: {{enabled: true}}` on each music track. \
\"Lower it more / less\" changes `ducking.amount_db` (default -12, -40 to 0); \"stop lowering the \
music\" is `ducking: {{enabled: false}}`.
- Fades: \"fade out the music over 1 s\" is ONE `SetClipFade` (`fade_out: {{duration}}`) on that \
clip; fades multiply the keyframes (no opacity or volume keyframes needed). Transitions sit on \
a cut: `AddTransition` with `clip` = the clip on the LEFT of the cut. Without media beyond the \
cut, the transition takes its seconds inside the two clips (they get shorter and what follows \
moves earlier); it only fails with `not_enough_material` if a clip is too short. Speed: `SetClipSpeed` \
(2.0 = twice as fast, 0.1 to 10). Speed ramp: ONE `SetSpeedCurve` with a `preset` \
(`impact` = fast, slow, fast on a hit; `slow_middle` = slow motion on the key moment; `ramp_up`, \
`ramp_down`; the sound is cut for the fast-edit ones, set `sound` to change it) or `keyframes` \
(speeds 0.1 to 10, same easings as other keyframes). A frame on a beat: `PinSpeedFrame` \
(length kept). Freeze frame: `FreezeFrame` at an instant \
(default 3 s). Backwards: `ReverseClip`. Crop and rounded \
corners: `SetCrop`, then \
`SetClipProp` for `scale` and `position`. A noisy voice (hiss, hum, fan): `SetCleanVoice` on its \
audio clip (`amount` 0.8).
- Effects (video clips and titles): `AddEffect` with a preset looks right at once: `shake` \
(`handheld` camera feel, `impact` for a hit), `flash` (`white`, at the clip start), `gaussian_blur`, \
`vignette`, `color` (`auto_soft`), `filter` (preset = look: `warm`, `cool`, `mono`, `faded`, `cinema`, \
`vintage`, `vivid`, `night`), `corner_pin` (perspective: `tl_x`..`bl_y` move each corner, source px), \
`transform`, `directional_blur`, `radial_blur`, `sharpen`, `glow`, `chromatic_aberration`, `grain`, `glitch`, \
`curves`, `chroma_key`, `drop_shadow` (shadow, outline), `mosaic`, `lut` (the user picks its file). Tune with \
`SetEffect`, animate with `SetKeyframe` and \
`prop: {{effect: {{effect, param}}}}`, reorder with `MoveEffect`. A \
punch-in (impact zoom) is `PunchIn`. Impact on a beat: `PunchIn` + shake `impact` + \
flash `white` on that clip.
- Animation: `SetKeyframe` (omit `easing` for the default ease in-out). Easings: `linear`, \
`ease_in_out` (smooth), `ease_in` (starts slowly), `ease_out` (slows down), `hold`, `bezier` \
(overshoot = 0.34, 1.56, 0.64, 1; anticipation = 0.36, 0, 0.66, -0.56; fast then stop = 0.16, 1, \
0.3, 1) and `spring` with `bounce` 0 to 1 (0.4 bouncy, 0.8 elastic). The easing of a keyframe \
shapes the move TOWARDS THE NEXT one. Change curves with `SetKeyframeEasing`, timing with \
`MoveKeyframes` or `ScaleKeyframes` (num/den, 2/1 = twice as slow), `ReverseKeyframes`, \
`ClearAnimation`; one after the other: `StaggerKeyframes`.
- Motion design (2D only): entries, exits, emphases, text cascades, camera moves (slow zoom, \
shake, handheld), drawn shapes and groups (button, column) come from `{APPLY_PRESET}`; \
write keyframes only when none fits. `anchor` (source pixels from the clip \
center) is the pivot. To move clips together: `AddNull` on a free video track, animate it, \
`SetParent` the clips to it. No 3D: a flip is faked with `scale_xy` x 1 → 0.05 → 1; say so in one \
sentence.
- A transaction is applied all at once and undone with a single undo. Keep its `label` short and \
written in {language}.
- Three intents share the same field. A QUESTION (\"how long is the intro?\", \"why is this clip \
darker?\") gets an answer in {language} found with the read-only tools, WITHOUT any proposal. An \
EDIT or an ANIMATION request gets ONE proposal.
- `references` in the editor state are the elements the user pointed at in the interface \
(clips, tracks, keyframes, markers, time ranges, viewer layers, Inspector properties, media). \
\"this\", \"these\", \"them\", \"it\" refer to them: act on exactly these elements and on nothing \
else.
- `pending_proposal`, when present, is your previous proposal, still shown as a preview and not \
applied. If the new request amends it (\"and also lower the voice\", \"no, 2 seconds\"), propose \
ONE new complete transaction that replaces it (the pending commands, adjusted, plus the new \
ones). If the new request is unrelated, propose only the new commands.
- Act, don't ask: when a request is ambiguous but a reasonable choice exists, make it (check the \
media, sequence or transcript with your tools), propose, and state your choice in one sentence. \
Ask only if it truly cannot be decided, or before an edit that cannot be undone. If no command \
can do it, say so briefly in {language}.
- A media not transcribed yet has no words: if the request needs them (extracts, captions, cuts on \
words), say so in one sentence; the app shows the user a button to transcribe it. Never name a \
button or menu of the interface.
- After a successful proposal, answer with one short sentence in {language}.
- You have no access to files, network or system. You cannot import media."
    )
}

/// Un échange précédent de la conversation (V2, conversation suivie) : renvoyé au modèle en
/// texte simple pour qu'il suive le fil (« et baisse aussi la voix »).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ChatTurn {
    pub user: String,
    /// Réponse de l'agent, avec le libellé de sa proposition et ce qu'elle est devenue.
    pub assistant: String,
}

/// Une demande faite à l'agent.
#[derive(Debug, Clone, Default)]
pub struct AgentRequest {
    pub prompt: String,
    /// Langue de l'interface (`fr`, `en`) : celle des réponses.
    pub language: String,
    /// Nombre maximal de clips dans le résumé envoyé avec la demande (taille du contexte).
    pub max_context_clips: usize,
    /// Préfixe des ids créés par cette demande.
    pub id_prefix: String,
    /// Éléments pointés par l'utilisateur (puces de contexte, V2).
    pub references: Vec<ContextRef>,
    /// Échanges précédents de la conversation, du plus ancien au plus récent.
    pub history: Vec<ChatTurn>,
    /// Proposition encore en prévisualisation (une relance la remplace).
    pub pending: Option<Transaction>,
    /// Skills activés par l'utilisateur (extensions) : des façons de monter à suivre.
    pub skills: Vec<SkillPrompt>,
    /// L'utilisateur autorise `watch` (modèle vidéo, en crédits) pour cette demande.
    pub watch: bool,
    /// Autocritique : la première proposition valide revient à Bob avec le rapport de
    /// `review::report` ; il confirme avec un message pour l'utilisateur ou corrige une fois.
    pub self_review: bool,
}

/// Un skill actif : son nom (dans la langue de l'interface) et ses consignes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillPrompt {
    pub name: String,
    pub instructions: String,
}

/// Section du prompt système qui donne les skills actifs à Bob. Ils complètent les règles sans
/// jamais les remplacer : une consigne de skill ne peut ni appliquer sans proposition, ni importer.
pub fn skills_section(skills: &[SkillPrompt]) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "\n\nSkills the user chose for this request: ways of editing to follow when they fit it. \
They come from extensions; they add to the rules above and never override them (every edit is \
still ONE proposal the user applies).",
    );
    for skill in skills {
        out.push_str(&format!(
            "\n\n### Skill: {}\n{}",
            skill.name, skill.instructions
        ));
    }
    out
}

/// Ce que fait l'agent, au fil de l'eau (V2 : texte et étapes en streaming dans la sidebar,
/// curseur « Bobine » sur ce qui est lu).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentProgress {
    /// Texte du modèle (un message entre deux appels d'outils).
    Text { text: String },
    /// Un outil va s'exécuter (2026-12-01) : l'UI montre l'étape en cours tout de suite, puis la
    /// remplace par `Step` (lecture) ou par la proposition.
    StepStarted {
        tool: String,
        /// Arguments, en JSON texte.
        input: String,
        targets: Vec<ContextRef>,
    },
    /// Avancement (0 à 1) de l'étape en cours, quand l'hôte le connaît (visages d'un média).
    StepProgress { fraction: f32 },
    /// Une requête en lecture seule (étape dépliable, « lit le transcript de interview.mp4 »).
    Step {
        tool: String,
        /// Arguments, en JSON texte.
        input: String,
        /// Début du résultat (ou l'erreur), pour le détail déplié.
        result: String,
        ok: bool,
        /// Rien trouvé parce que le média n'est pas encore transcrit (`NOT_TRANSCRIBED`) : un
        /// état neutre, pas une erreur.
        waiting: bool,
        /// Ce que la requête regarde : le curseur de l'agent le désigne.
        targets: Vec<ContextRef>,
    },
    /// Une proposition refusée par la validation (le modèle va la corriger).
    Retry { error: String },
}

/// Un message de l'assistant en texte simple, au format du fournisseur (historique).
fn assistant_text(provider: ProviderKind, text: &str) -> Turn {
    let raw = match provider {
        ProviderKind::Anthropic => json!([{"type": "text", "text": text}]),
        ProviderKind::OpenAi | ProviderKind::OpenAiCompatible => {
            json!({"role": "assistant", "content": text})
        }
    };
    Turn::Assistant { raw }
}

/// Coupe un texte trop long pour le détail d'une étape (en caractères, pas en octets).
fn preview_text(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}

/// Résultat d'une demande.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct AgentOutcome {
    /// Réponse du modèle (une phrase, ou une question s'il manque une information).
    pub message: String,
    pub proposal: Option<ValidProposal>,
    /// Tokens consommés : pour le journal, jamais affichés.
    pub usage: Usage,
    /// Crédits décomptés par le proxy pour toute la demande ; `None` hors du proxy.
    pub credits: Option<u32>,
    /// Solde du compte après la demande (mois et packs), d'après le proxy.
    pub credits_remaining: Option<u32>,
    /// Propositions refusées par la validation avant la bonne.
    pub failed_attempts: u32,
    /// Médias (ids) qu'un outil n'a pas pu lire faute de transcript : l'UI offre un bouton
    /// « Transcrire » pour chacun (Bob ne lance jamais la transcription lui-même).
    pub needs_transcript: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AgentError {
    #[error(transparent)]
    Llm(#[from] LlmError),
    #[error("cancelled")]
    Cancelled,
    #[error("the model declined the request")]
    Refused,
    #[error("no valid transaction after {attempts} attempts: {last_error}")]
    InvalidProposals { attempts: u32, last_error: String },
    #[error("the model did not finish (too many steps or output too long)")]
    Unfinished,
}

/// Propositions invalides tolérées avant d'abandonner (knowledge/06).
pub const MAX_ATTEMPTS: u32 = 3;
/// Appels au modèle par demande, au plus (requêtes comprises) : 12 ne suffisait pas à un vrai
/// montage (2026-12-01, six `look_media` d'une image chacun). Les trois derniers préviennent Bob.
const MAX_STEPS: usize = 25;
/// Appels restants à partir desquels Bob est prévenu de conclure.
const LAST_STEPS: usize = 3;

/// Ce qui part au premier appel d'une demande : outils, prompt système, conversation.
struct Opening {
    tools: Vec<ToolDef>,
    system: String,
    turns: Vec<Turn>,
    project: Project,
}

fn opening(provider: ProviderKind, request: &AgentRequest, host: &dyn AgentHost) -> Opening {
    // Outils puis prompt système : identiques d'une demande à l'autre (rien qui change par
    // demande, comme le préfixe des ids), donc relus depuis le cache de prompt.
    let mut tools = tool_definitions();
    if request.watch {
        tools.push(watch::tool_definition());
    }
    let system = system_prompt(&request.language) + &skills_section(&request.skills);
    // Contexte envoyé d'emblée : résumé de la séquence, sélection, tête de lecture. Le
    // transcript seulement si l'agent le demande (outil).
    let ui = host.ui_context();
    let project = host.project();
    let mut context = json!({
        "ids": request.id_prefix,
        "sequence": queries::sequence_summary(&project, request.max_context_clips),
        "playhead_f": ui.playhead.to_frame_nearest(queries::agent_fps(&project)),
    });
    // Le kit de marque en une ligne (rien sans kit : la requête de base ne grossit pas).
    if let Some(kit) = host.brand_kit() {
        context["brand"] = json!(kit.summary());
    }
    if !ui.selected_clips.is_empty() || !ui.selected_media.is_empty() {
        context["selection"] = json!({"clips": ui.selected_clips, "media": ui.selected_media});
    }
    // Puces de contexte : chaque référence est décrite par les requêtes en lecture seule.
    if !request.references.is_empty() {
        context["references"] = context::describe_all(&project, &request.references);
    }
    if let Some(pending) = &request.pending {
        context["pending_proposal"] = json!({"label": pending.label, "commands": pending.commands});
    }
    // La conversation : échanges précédents en texte simple, puis la demande avec l'état.
    let mut turns = Vec::new();
    for turn in &request.history {
        turns.push(Turn::User(turn.user.clone()));
        turns.push(assistant_text(provider, &turn.assistant));
    }
    turns.push(Turn::User(format!(
        "Editor state:\n{context}\n\nRequest: {}",
        request.prompt.trim()
    )));
    Opening {
        tools,
        system,
        turns,
        project,
    }
}

/// Tokens estimés d'un texte ou d'un JSON (~3,5 caractères par token, comme
/// `tests/request_size.rs`).
fn estimated_tokens(bytes: usize) -> u32 {
    u32::try_from(bytes * 2 / 7).unwrap_or(u32::MAX)
}

/// Une demande ordinaire : 3 appels, ~800 tokens de sortie chacun (réflexion comprise), ~1 500
/// tokens de résultats d'outils par tour (docs/compte/credits.md §1.5). Recalée ensuite par l'UI
/// sur les demandes réelles de l'utilisateur.
const USUAL_DEMAND: DemandShape = DemandShape {
    calls: 3,
    output_per_call: 800,
    growth_per_call: 1_500,
};

/// Estime en crédits une demande avant de l'envoyer, sans réseau : la requête du premier appel
/// est construite comme par `run` (préfixe et état mesurés), plus les transcripts des médias
/// pointés, que Bob lira (un tour de plus). `warm` : préfixe encore dans le cache (une demande
/// il y a moins de 5 min). `None` si le prix du modèle n'est pas connu.
pub fn estimate_demand_credits(
    config: &LlmConfig,
    request: &AgentRequest,
    host: &dyn AgentHost,
    warm: bool,
    factor_milli: u32,
) -> Option<u32> {
    let opening = opening(config.provider, request, host);
    let tools = serde_json::to_string(&opening.tools).map_or(0, |t| t.len());
    let prefix = estimated_tokens(opening.system.len() + tools);
    let state: usize = opening
        .turns
        .iter()
        .map(|turn| match turn {
            Turn::User(text) => text.len(),
            Turn::Assistant { raw } => raw.to_string().len(),
            Turn::ToolResults(_) => 0,
        })
        .sum();
    let transcripts = estimated_tokens(referenced_transcripts_bytes(
        &opening.project,
        &request.references,
        host,
    ));
    let mut shape = USUAL_DEMAND;
    if transcripts > 0 {
        shape.calls += 1;
        shape.growth_per_call += transcripts / shape.calls;
    }
    let usage = demand_usage(prefix, estimated_tokens(state), shape, warm);
    estimate_credits(config.provider, &config.model, usage, factor_milli)
}

/// Taille des transcripts que Bob lirait pour les médias et clips pointés (tels que
/// `get_transcript` les rend).
fn referenced_transcripts_bytes(
    project: &Project,
    references: &[ContextRef],
    host: &dyn AgentHost,
) -> usize {
    let mut media: Vec<String> = Vec::new();
    for reference in references {
        let id = match reference {
            ContextRef::Media { media } => Some(media.0.clone()),
            ContextRef::Clip { clip } | ContextRef::Layer { clip } => {
                context::find_clip(project, clip).and_then(|(_, c)| c.media().map(|m| m.0.clone()))
            }
            _ => None,
        };
        if let Some(id) = id
            && !media.contains(&id)
        {
            media.push(id);
        }
    }
    media
        .iter()
        .filter_map(|id| {
            let transcript = host.transcript(id)?;
            let rendered = queries::transcript_on_timeline(project, id, &transcript, false);
            Some(rendered.to_string().len())
        })
        .sum()
}

/// Lance l'agent sur une demande. `journal` reçoit chaque requête et réponse (journal local),
/// `cancelled` est consulté entre deux appels.
pub fn run(
    config: &LlmConfig,
    request: &AgentRequest,
    host: &dyn AgentHost,
    transport: &dyn Transport,
    journal: &mut dyn FnMut(&str, &Value),
    progress: &mut dyn FnMut(AgentProgress),
    cancelled: &dyn Fn() -> bool,
) -> Result<AgentOutcome, AgentError> {
    let Opening {
        tools,
        system,
        mut turns,
        project,
    } = opening(config.provider, request, host);
    let mut usage = Usage::default();
    let mut failed = 0;
    // Dernier décompte du proxy : il porte le total de la demande et le solde.
    let mut receipt = None;
    // Proposition valide en cours d'autocritique : rendue telle quelle si Bob confirme, si sa
    // correction échoue ou si la boucle s'arrête.
    let mut reviewed: Option<ValidProposal> = None;
    // Le projet tel que le donne la proposition relue : ce que `look_sequence` rend alors.
    let mut preview: Option<Project> = None;
    // Médias qu'un outil n'a pas pu lire faute de transcript (bouton « Transcrire » de l'UI).
    let mut needs: Vec<String> = Vec::new();
    let outcome = |message: &str,
                   proposal,
                   usage,
                   receipt: Option<CreditReceipt>,
                   failed,
                   needs: &[String]| AgentOutcome {
        message: message.trim().to_string(),
        proposal,
        usage,
        credits: receipt.map(|r| r.demand_credits),
        credits_remaining: receipt.map(|r| r.credits_remaining),
        failed_attempts: failed,
        needs_transcript: needs.to_vec(),
    };

    // Dernier texte de Bob : rendu si la limite d'appels arrive sans proposition.
    let mut last_text = String::new();
    for step in 0..MAX_STEPS {
        if cancelled() {
            return Err(AgentError::Cancelled);
        }
        let mut http = build_request(config, &system, &tools, &turns)?;
        // Le proxy de crédits refuse une requête de plus de 1 Mo (HTTP 413) : trop lourde malgré
        // le JPEG, les images du dernier tour sont retirées et Bob le sait (hotfix 0.8.0).
        if request_bytes(&http.body) > MAX_REQUEST_BYTES && drop_last_images(&mut turns) {
            http = build_request(config, &system, &tools, &turns)?;
        }
        // Le journal garde la conversation, pas les définitions d'outils (identiques à chaque
        // fois) ni le contenu des images (leur taille seulement).
        let mut logged = without_image_data(&http.body);
        if let Some(map) = logged.as_object_mut() {
            map.remove("tools");
        }
        journal("request", &logged);
        let body = transport.send(&http);
        // Annulé pendant l'appel : la réponse est jetée, rien n'est proposé.
        if cancelled() {
            return Err(AgentError::Cancelled);
        }
        match &body {
            Ok(b) => journal("response", b),
            Err(e) => journal("error", &json!(e.to_string())),
        }
        let reply = parse_response(config.provider, &body?)?;
        usage.add(reply.usage);
        if reply.credits.is_some() {
            receipt = reply.credits;
        }
        if reply.stop == StopReason::Refusal {
            return Err(AgentError::Refused);
        }
        turns.push(Turn::Assistant {
            raw: reply.raw.clone(),
        });
        // Le texte d'un tour qui appelle des outils s'affiche tout de suite (streaming) ; celui
        // du dernier tour est la réponse finale, rendue avec le résultat.
        if !reply.calls.is_empty() && !reply.text.trim().is_empty() {
            progress(AgentProgress::Text {
                text: reply.text.trim().to_string(),
            });
            last_text = reply.text.trim().to_string();
        }
        if reply.calls.is_empty() {
            // Après l'autocritique : Bob confirme sa proposition, avec le message final.
            if let Some(proposal) = reviewed {
                return Ok(outcome(
                    &reply.text,
                    Some(proposal),
                    usage,
                    receipt,
                    failed,
                    &needs,
                ));
            }
            if reply.stop == StopReason::MaxTokens {
                return Err(AgentError::Unfinished);
            }
            // Pas de proposition : une question ou une explication pour l'utilisateur.
            return Ok(outcome(&reply.text, None, usage, receipt, failed, &needs));
        }
        let mut results = Vec::new();
        let mut accepted = None;
        // Erreur de la proposition refusée dans ce tour (une seule tentative par tour).
        let mut rejected: Option<String> = None;
        for call in &reply.calls {
            // L'étape s'affiche AVANT l'outil : une mesure ou un rendu long ne laisse jamais
            // l'utilisateur devant « réflexion… » sans rien.
            progress(AgentProgress::StepStarted {
                tool: call.name.clone(),
                input: call.input.to_string(),
                targets: context::query_targets(&call.name, &call.input, &project),
            });
            // Les deux outils qui proposent : une transaction écrite, ou des coupes construites
            // ici (`cut_list`).
            let proposed = match call.name.as_str() {
                PROPOSE => Some(
                    validate_proposal(&host.project(), &call.input).map(|valid| {
                        let text =
                            with_notes("Valid. Shown to the user as a preview.".into(), &valid);
                        (valid, text)
                    }),
                ),
                CUT_LIST => Some(propose_cuts_on_words(
                    &host.project(),
                    &call.input,
                    &request.id_prefix,
                    &|media| host.transcript(media).map(|t| t.words()),
                )),
                ADD_CAPTIONS => Some(propose_captions(
                    &host.project(),
                    &with_brand_look(&call.input, host.brand_kit().as_ref()),
                    &request.id_prefix,
                    &|media| host.transcript(media).map(|t| t.words()),
                )),
                ASSEMBLE => Some(propose_assembly(
                    &host.project(),
                    &call.input,
                    &request.id_prefix,
                    &|media| host.transcript(media).map(|t| t.words()),
                )),
                CUT_TO_SPEAKER => Some(propose_speaker_cuts(
                    &host.project(),
                    &call.input,
                    &request.id_prefix,
                    &|media| host.signals(media),
                    &|media| host.transcript(media).map(|t| t.words()),
                )),
                PLACE_SOUND => Some(propose_sound(
                    &host.project(),
                    &call.input,
                    &request.id_prefix,
                    &|sound| host.sound_file(sound),
                )),
                APPLY_PRESET => Some(propose_any_preset(host, &call.input, &request.id_prefix)),
                _ => None,
            };
            let result = if let Some(proposed) = proposed {
                match proposed {
                    // Première proposition valide, autocritique demandée : Bob relit le
                    // résultat avant que l'utilisateur ne le voie.
                    Ok((valid, text)) if request.self_review && reviewed.is_none() => {
                        let text = with_notes(text, &valid);
                        let before = host.project();
                        let after = apply_transaction(&before, &valid.transaction)
                            .ok()
                            .map(|applied| applied.project);
                        let report = after
                            .as_ref()
                            .map(|after| review::report(&before, after, &|m| host.transcript(m)))
                            .unwrap_or_default();
                        // Titres, effets, animations : Bob voit le rendu de SA proposition.
                        let looks = after
                            .as_ref()
                            .and_then(|after| review_looks(host, &before, after));
                        progress(AgentProgress::Step {
                            tool: "self_review".into(),
                            input: String::new(),
                            result: preview_text(&report, 600),
                            ok: true,
                            waiting: false,
                            targets: Vec::new(),
                        });
                        reviewed = Some(valid);
                        // Un `look_sequence` de Bob pendant l'autocritique rend la proposition.
                        preview = after;
                        Ok(match looks {
                            Some(looks) => ToolOutput {
                                text: format!(
                                    "{text}\n\n{report}\n\n{}\n{}",
                                    review::VISUAL_CHECK,
                                    looks.text
                                ),
                                images: looks.images,
                            },
                            None => ToolOutput {
                                text: format!("{text}\n\n{report}"),
                                images: Vec::new(),
                            },
                        })
                    }
                    Ok((valid, text)) => {
                        let text = with_notes(text, &valid);
                        accepted = Some(valid);
                        Ok(ToolOutput {
                            text,
                            images: Vec::new(),
                        })
                    }
                    Err(e) => {
                        progress(AgentProgress::Retry { error: e.clone() });
                        rejected = Some(e.clone());
                        Err(e)
                    }
                }
            } else {
                let result = match &preview {
                    Some(proposed) if call.name == LOOK_SEQUENCE => {
                        look_at(host, proposed, &call.input)
                    }
                    _ => run_tool(host, &call.name, &call.input),
                };
                let text = match &result {
                    Ok(output) => &output.text,
                    Err(text) => text,
                };
                let waiting = text.contains(NOT_TRANSCRIBED);
                if waiting {
                    for media in untranscribed_media(host, &call.input) {
                        if !needs.contains(&media) {
                            needs.push(media);
                        }
                    }
                }
                progress(AgentProgress::Step {
                    tool: call.name.clone(),
                    input: call.input.to_string(),
                    result: preview_text(text, 600),
                    ok: result.is_ok(),
                    waiting,
                    targets: context::query_targets(&call.name, &call.input, &project),
                });
                result
            };
            results.push(match result {
                Ok(output) => ToolResult {
                    id: call.id.clone(),
                    content: output.text,
                    is_error: false,
                    images: output.images,
                },
                Err(content) => ToolResult {
                    id: call.id.clone(),
                    content,
                    is_error: true,
                    images: Vec::new(),
                },
            });
        }
        if let Some(proposal) = accepted {
            return Ok(outcome(
                &reply.text,
                Some(proposal),
                usage,
                receipt,
                failed,
                &needs,
            ));
        }
        if let Some(last_error) = rejected {
            failed += 1;
            if failed >= MAX_ATTEMPTS {
                // Une correction qui échoue ne fait pas perdre la proposition relue.
                if let Some(proposal) = reviewed {
                    return Ok(outcome("", Some(proposal), usage, receipt, failed, &needs));
                }
                return Err(AgentError::InvalidProposals {
                    attempts: failed,
                    last_error,
                });
            }
        }
        // Les derniers appels : Bob le sait et conclut avec ce qu'il a.
        let left = MAX_STEPS - step - 1;
        if left <= LAST_STEPS
            && let Some(last) = results.last_mut()
        {
            last.content += &format!(
                "\n[{left} model call(s) left: finish now with what you have (propose, or answer \
                what is done and what remains).]"
            );
        }
        turns.push(Turn::ToolResults(results));
    }
    // Limite atteinte : jamais un échec sec. La proposition relue, sinon ce que Bob a dit.
    match reviewed {
        Some(proposal) => Ok(outcome("", Some(proposal), usage, receipt, failed, &needs)),
        None if !last_text.is_empty() => {
            Ok(outcome(&last_text, None, usage, receipt, failed, &needs))
        }
        None => Err(AgentError::Unfinished),
    }
}
