//! Bob de la v1 (docs/ia/derush-et-effets-v1.md, « Tranché » 5, décision de l'utilisateur du
//! 2026-12-03) : deux tâches et des réponses, rien d'autre. Ce module donne la liste des outils
//! proposés à Bob et ses trois outils propres :
//!
//! - `derush` : `derush::run` sur des médias, avec l'intention de l'utilisateur ;
//! - `make_selection` : `derush::selection`, la séquence « Sélection » des moments gardés ;
//! - `style_selection` : `effects::propose` sur les clips sélectionnés.
//!
//! Les outils de montage complet (`assemble`, `cut_list`, `apply_preset`, `propose_transaction`,
//! `draw`, `place_sound`…) restent dans `agent::tool_definitions` pour le serveur MCP et les
//! tests, mais Bob ne les reçoit plus.

use crate::agent::{self, AgentHost, AgentRequest, GET_OUTLINE, ValidProposal};
use crate::derush::{self, DerushRequest};
use crate::effects::{self, EffectRequest};
use crate::llm::{LlmConfig, ToolDef, Transport};
use crate::look::LOOK_SEQUENCE;
use crate::look_media::LOOK_MEDIA;
use crate::{questions, watch};
use editor_core::ids::MediaId;
use editor_core::model::{MediaKind, MediaRangeKind};
use serde_json::{Value, json};

pub const DERUSH: &str = "derush";
pub const MAKE_SELECTION: &str = "make_selection";
pub const STYLE_SELECTION: &str = "style_selection";

/// Outils en lecture seule gardés pour Bob : répondre aux questions et trouver les ids.
const READ_TOOLS: [&str; 10] = [
    "get_sequence_summary",
    "get_selection",
    "get_playhead",
    "get_clips_in_range",
    "find_clips",
    GET_OUTLINE,
    "get_transcript",
    "search_transcripts",
    LOOK_SEQUENCE,
    LOOK_MEDIA,
];

/// Les trois outils de Bob qui proposent (dérush, sélection, habillage).
pub fn is_task_tool(name: &str) -> bool {
    matches!(name, DERUSH | MAKE_SELECTION | STYLE_SELECTION)
}

/// Les outils que Bob reçoit, dans un ordre fixe (préfixe relu depuis le cache de prompt).
/// `watch` : seulement si l'utilisateur l'a permis pour cette demande.
pub fn bob_tools(watch: bool) -> Vec<ToolDef> {
    let mut tools: Vec<ToolDef> = agent::tool_definitions()
        .into_iter()
        .filter(|t| READ_TOOLS.contains(&t.name.as_str()))
        .map(|mut t| {
            // La description partagée avec le MCP propose d'en faire des plages ou des clips :
            // Bob ne monte plus.
            if t.name == "search_transcripts" {
                t.description = "Search a phrase in ALL transcripts (case, accents, punctuation \
                    ignored): passages in MEDIA frames (`media_f`) with their sentence."
                    .into();
            }
            t
        })
        .collect();
    tools.push(derush_definition());
    tools.push(selection_definition());
    tools.push(style_definition());
    tools.push(questions::tool_definition());
    if watch {
        tools.push(watch::tool_definition());
    }
    tools
}

fn derush_definition() -> ToolDef {
    ToolDef {
        name: DERUSH.into(),
        description: "Derush rushes of any kind (speech, podcast, gameplay, wedding, vlog, \
            sport): split them into moments, group the takes of a same moment, and mark each \
            moment kept, to review or rejected on its media, with a short reason. Nothing is \
            deleted, ranges set by hand are never touched. ONE call for all the media."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "media": {"type": "array", "items": {"type": "string"},
                    "description": "Media ids. Default: the selected media, else every video \
                        and audio media."},
                "intent": {"type": "string",
                    "description": "What the moments are for, in the user's words (\"30 s ad\", \
                        \"the best actions\"); empty if not said."}
            }
        }),
    }
}

fn selection_definition() -> ToolDef {
    ToolDef {
        name: MAKE_SELECTION.into(),
        description: "New sequence with the KEPT moments of these media end to end (media \
            order, then time), one range marker per moment with its reason: the starting point \
            of the edit by hand."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "media": {"type": "array", "items": {"type": "string"},
                    "description": "Media ids. Default: every media with kept moments."}
            }
        }),
    }
}

fn style_definition() -> ToolDef {
    ToolDef {
        name: STYLE_SELECTION.into(),
        description: "Dress the selected clips in the style the user describes: titles, name \
            labels, banners, drawn graphics, zooms, flashes, sounds, an effect that follows a \
            person. Built as normal editable layers. ONE call per request."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "prompt": {"type": "string",
                    "description": "The style asked, in the user's words."},
                "clips": {"type": "array", "items": {"type": "string"},
                    "description": "Clip ids. Default: the selected clips."},
                "variant": {"type": "integer", "minimum": 0,
                    "description": "0 = first version; 1, 2… = another version of the same request."}
            },
            "required": ["prompt"]
        }),
    }
}

/// Les ids d'une liste de l'entrée (`media`, `clips`), vides et doublons retirés.
fn ids(input: &Value, key: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in input
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        if !out.iter().any(|o| o == id) {
            out.push(id.to_string());
        }
    }
    out
}

/// Ce que rend un outil de Bob qui propose : la proposition, le texte pour Bob.
type Proposed = Result<(ValidProposal, String), String>;

/// `derush` : les médias donnés, sinon ceux sélectionnés, sinon tous les médias vidéo et son.
/// `watch` : le modèle vidéo peut regarder un média sans dossier (accord de la demande).
pub fn propose_derush(
    config: &LlmConfig,
    request: &AgentRequest,
    host: &dyn AgentHost,
    transport: &dyn Transport,
    input: &Value,
    id_prefix: &str,
    progress: &mut dyn FnMut(f32),
) -> Proposed {
    let project = host.project();
    let mut media = ids(input, "media");
    if media.is_empty() {
        media = host.ui_context().selected_media;
    }
    if media.is_empty() {
        media = project
            .media
            .iter()
            .filter(|m| {
                m.info
                    .as_ref()
                    .is_some_and(|i| matches!(i.kind, MediaKind::Video | MediaKind::Audio))
            })
            .map(|m| m.id.0.clone())
            .collect();
    }
    if media.is_empty() {
        return Err("no video or audio media in the project".into());
    }
    let derush_request = DerushRequest {
        media,
        intent: input
            .get("intent")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        language: request.language.clone(),
        id_prefix: id_prefix.to_string(),
        watch: request.watch,
    };
    // Étapes du dérush ramenées à l'avancement de l'étape de Bob.
    let mut on_stage = |stage: &str| {
        let fraction = match stage {
            "measure" => 0.1,
            "watch" => 0.3,
            "moments" => 0.6,
            _ => 0.8,
        };
        progress(fraction);
    };
    let out = derush::run(config, &derush_request, host, transport, &mut on_stage)?;
    let text = format!(
        "Done and shown to the user, who checks the moments. {} Recommend `{MAKE_SELECTION}` as \
        the next step; call it now only if the request asked for the selection too.",
        out.summary
    );
    Ok((out.proposal, text))
}

/// `make_selection` : les médias donnés, sinon tous ceux qui ont des moments gardés.
pub fn propose_selection(
    request: &AgentRequest,
    host: &dyn AgentHost,
    input: &Value,
    id_prefix: &str,
) -> Proposed {
    let project = host.project();
    let mut media = ids(input, "media");
    if media.is_empty() {
        media = project
            .media
            .iter()
            .filter(|m| m.ranges.iter().any(|r| r.kind == MediaRangeKind::Favorite))
            .map(|m| m.id.0.clone())
            .collect();
    }
    let name = if request.language.starts_with("fr") {
        "Sélection"
    } else {
        "Selection"
    };
    let proposal = derush::selection(&project, &media, id_prefix, name)?;
    let kept: usize = media
        .iter()
        .filter_map(|m| project.asset(&MediaId(m.clone())))
        .map(|a| {
            a.ranges
                .iter()
                .filter(|r| r.kind == MediaRangeKind::Favorite)
                .count()
        })
        .sum();
    let text = format!(
        "Sequence \"{name}\" made with {kept} kept moment(s), a range marker on each. The user \
        edits it by hand; dressing selected clips (`{STYLE_SELECTION}`) can follow."
    );
    Ok((proposal, text))
}

/// `style_selection` : les clips donnés, sinon ceux sélectionnés sur la timeline.
pub fn propose_style(
    config: &LlmConfig,
    request: &AgentRequest,
    host: &dyn AgentHost,
    transport: &dyn Transport,
    input: &Value,
    id_prefix: &str,
) -> Proposed {
    let mut clips = ids(input, "clips");
    if clips.is_empty() {
        clips = host.ui_context().selected_clips;
    }
    if clips.is_empty() {
        return Err("no clip selected: ask the user to select the clips to dress".into());
    }
    let effect_request = EffectRequest {
        prompt: input
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or(&request.prompt)
            .to_string(),
        clips,
        language: request.language.clone(),
        id_prefix: id_prefix.to_string(),
        variant: input
            .get("variant")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0),
        skills: request.skills.clone(),
    };
    let out = effects::propose(config, &effect_request, host, transport)?;
    let text = format!(
        "Done (template `{}`), shown to the user. What it does: {}",
        out.template, out.message
    );
    Ok((out.proposal, text))
}
