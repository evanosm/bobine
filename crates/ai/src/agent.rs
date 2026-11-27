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

use crate::context::{self, ContextRef};
use crate::llm::{
    LlmConfig, LlmError, ProviderKind, StopReason, ToolDef, ToolImage, ToolResult, Transport, Turn,
    Usage, build_request, estimate_cost_eur, parse_response, without_image_data,
};
use crate::look::{self, LOOK_SEQUENCE};
use crate::queries::{self, ClipFilter};
use crate::silences::{SilenceParams, SilencePlan};
use crate::transcript::Transcript;
use editor_core::ids::ClipId;
use editor_core::model::Project;
use editor_core::{
    Command, Flicks, Origin, PreviewDiff, Transaction, apply_transaction, editor::diff,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;
use std::collections::BTreeSet;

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
    /// Images composées de la séquence active au début de chacune de ces images, le plus grand
    /// côté à `size` pixels (PNG), rendues en local par le compositing de l'export
    /// (`look_sequence`). Par défaut : pas de rendu (hôtes de test sans GPU).
    fn render_sequence(&self, times: &[Flicks], size: u32) -> Result<Vec<ToolImage>, String> {
        let _ = (times, size);
        Err("rendering is not available here".into())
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
        let project = host.project();
        let sequence = project.active().ok_or("no active sequence")?;
        let request = look::parse(sequence, input)?;
        let images = host.render_sequence(&request.times, request.size)?;
        return Ok(ToolOutput {
            text: look::describe(sequence, &request, &images).to_string(),
            images,
        });
    }
    run_query(host, name, input).map(|value| ToolOutput {
        text: value.to_string(),
        images: Vec::new(),
    })
}

/// Nom de l'outil qui propose la transaction.
pub const PROPOSE: &str = "propose_transaction";

/// Les outils exposés au modèle : requêtes en lecture seule + `propose_transaction`, dont le
/// schéma est généré depuis `schema/commands.json` (le schéma des commandes du core).
pub fn tool_definitions() -> Vec<ToolDef> {
    let object = |properties: Value, required: &[&str]| json!({"type": "object", "properties": properties, "required": required});
    vec![
        ToolDef {
            name: "get_sequence_summary".into(),
            description: "Compact summary of the active sequence: tracks (id, kind, index), clips \
                (id, source file name, start, duration, props) and imported media. Times are \
                given in seconds (`*_s`) and in flicks."
                .into(),
            input_schema: object(json!({}), &[]),
        },
        ToolDef {
            name: "get_selection".into(),
            description: "Ids of the clips selected on the timeline and of the media selected \
                in the Media panel."
                .into(),
            input_schema: object(json!({}), &[]),
        },
        ToolDef {
            name: "get_playhead".into(),
            description: "Current playhead position on the timeline.".into(),
            input_schema: object(json!({}), &[]),
        },
        ToolDef {
            name: "get_clips_in_range".into(),
            description: "Clips overlapping a timeline range, on all tracks.".into(),
            input_schema: object(
                json!({
                    "start_s": {"type": "number", "description": "Range start, in seconds."},
                    "end_s": {"type": "number", "description": "Range end, in seconds."}
                }),
                &["start_s", "end_s"],
            ),
        },
        ToolDef {
            name: "find_clips".into(),
            description: "Find clips by source file name (case-insensitive substring), track \
                id, media id, kind (`video`/`audio`) or enabled state. Every filter is optional."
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
            name: "get_transcript".into(),
            description: "Word-level transcript of a media (if it was transcribed), with the \
                timeline position of each word for every clip that shows it. Word timings are \
                approximate (about 0.1 s)."
                .into(),
            input_schema: object(json!({"media": {"type": "string"}}), &["media"]),
        },
        ToolDef {
            name: "search_transcripts".into(),
            description: "Search a phrase in the transcripts of ALL transcribed media (rushes), \
                case, accents and punctuation ignored. Returns the passages found, in MEDIA time \
                (seconds and flicks), with the sentence around them. Use it for \"find the parts \
                where I talk about X\", then propose `SetMediaRange` commands (kind `favorite`) \
                on those passages, or clips built from them."
                .into(),
            input_schema: object(
                json!({
                    "query": {"type": "string", "description": "Words to find, e.g. \"price\"."}
                }),
                &["query"],
            ),
        },
        ToolDef {
            name: "get_silences".into(),
            description: "Detect silences (voice activity detection) in the given clips and \
                return the ready-made commands that remove them (ripple delete, linked clips \
                included) plus the removed timeline ranges. Read-only: propose the returned \
                commands with propose_transaction to apply them."
                .into(),
            input_schema: object(
                json!({
                    "clips": {"type": "array", "items": {"type": "string"},
                        "description": "Clip ids (audio or linked video clips)."},
                    "min_silence_s": {"type": "number",
                        "description": "Minimum silence length to remove. Default 0.5."},
                    "margin_s": {"type": "number",
                        "description": "Kept before and after speech. Default 0.15."},
                    "failed_takes": {"type": "boolean",
                        "description": "Also remove failed takes (false starts) found in the \
                            transcript. Default false."}
                }),
                &["clips"],
            ),
        },
        ToolDef {
            name: "get_retakes".into(),
            description: "Find failed takes (false starts) in the transcript of the given clips: \
                a sentence the speaker abandoned and started again. Returns each one with the \
                removed and the kept take (text and media time) and the ready-made commands that \
                remove the abandoned takes (ripple delete, linked clips included). Read-only: \
                propose the returned commands with propose_transaction. Needs a transcript."
                .into(),
            input_schema: object(
                json!({
                    "clips": {"type": "array", "items": {"type": "string"},
                        "description": "Clip ids (audio or linked video clips)."}
                }),
                &["clips"],
            ),
        },
        look::tool_definition(),
        ToolDef {
            name: PROPOSE.into(),
            description: "Propose ONE transaction (label + commands) answering the request. It \
                is validated on a copy of the project; if invalid, the error is returned and you \
                can fix it. If valid, it is shown to the user as a preview and applied only if \
                they click Apply. Call it once you know the exact commands."
                .into(),
            input_schema: proposal_schema(),
        },
    ]
}

/// Commandes réservées à l'application : l'agent n'importe aucun fichier.
const FORBIDDEN: [&str; 3] = ["ImportMedia", "SetMediaInfo", "ImportFonts"];

/// Schéma de `propose_transaction` : celui de `Transaction` (core), sans `origin` (toujours
/// `ai`) ni les commandes réservées, et sans les définitions devenues inutiles.
pub fn proposal_schema() -> Value {
    let mut schema: Value =
        serde_json::from_str(&editor_core::command_schema_json()).unwrap_or(Value::Null);
    if let Some(root) = schema.as_object_mut() {
        root.remove("$schema");
        root.remove("title");
    }
    if let Some(props) = schema["properties"].as_object_mut() {
        props.remove("origin");
    }
    schema["required"] = json!(["label", "commands"]);
    if let Some(variants) = schema
        .pointer_mut("/$defs/Command/oneOf")
        .and_then(Value::as_array_mut)
    {
        variants.retain(|v| {
            let name = v.pointer("/properties/type/const").and_then(Value::as_str);
            !name.is_some_and(|n| FORBIDDEN.contains(&n))
        });
    }
    prune_definitions(&mut schema);
    schema
}

/// Retire de `$defs` les définitions qui ne sont plus référencées.
fn prune_definitions(schema: &mut Value) {
    let defs = schema["$defs"].clone();
    let mut used = BTreeSet::new();
    let mut pending = Vec::new();
    // On part de tout sauf `$defs`, puis on suit les `$ref` de proche en proche.
    let mut root = schema.clone();
    if let Some(map) = root.as_object_mut() {
        map.remove("$defs");
    }
    collect_refs(&root, &mut pending);
    while let Some(name) = pending.pop() {
        if used.insert(name.clone())
            && let Some(def) = defs.get(&name)
        {
            collect_refs(def, &mut pending);
        }
    }
    if let Some(map) = schema["$defs"].as_object_mut() {
        map.retain(|name, _| used.contains(name));
    }
}

fn collect_refs(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, v) in map {
                if key == "$ref"
                    && let Some(name) = v.as_str().and_then(|r| r.strip_prefix("#/$defs/"))
                {
                    out.push(name.to_string());
                }
                collect_refs(v, out);
            }
        }
        Value::Array(items) => items.iter().for_each(|v| collect_refs(v, out)),
        _ => {}
    }
}

/// Exécute une requête en lecture seule. `Err` : message renvoyé au modèle.
pub fn run_query(host: &dyn AgentHost, name: &str, input: &Value) -> Result<Value, String> {
    let seconds = |key: &str| {
        input
            .get(key)
            .and_then(Value::as_f64)
            .map(|s| Flicks((s * editor_core::time::FLICKS_PER_SECOND as f64).round() as i64))
            .ok_or_else(|| format!("missing number `{key}`"))
    };
    match name {
        "get_sequence_summary" => Ok(queries::sequence_summary(&host.project(), 400)),
        "get_selection" => {
            let ui = host.ui_context();
            Ok(json!({"clips": ui.selected_clips, "media": ui.selected_media}))
        }
        "get_playhead" => {
            let ui = host.ui_context();
            Ok(json!({"playhead": ui.playhead, "playhead_s": ui.playhead.as_seconds_f64()}))
        }
        "get_clips_in_range" => Ok(queries::clips_in_range(
            &host.project(),
            seconds("start_s")?,
            seconds("end_s")?,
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
            match host.transcript(media) {
                Some(t) => Ok(queries::transcript_on_timeline(&host.project(), media, &t)),
                None => Err(format!(
                    "media `{media}` has no transcript. Tell the user to transcribe it first \
                     (right click on the media > Transcribe)."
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
                return Err(
                    "no media has a transcript yet. Tell the user to transcribe the \
                    rushes first (right click on a media > Transcribe)."
                        .into(),
                );
            }
            let hits = queries::search_transcripts(&transcripts, query, 50);
            Ok(queries::transcript_hits_json(&project, &hits))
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
            let plan = host.silences(&clips, &params)?;
            Ok(json!({
                "removed_s": plan.removed_seconds,
                "total_s": plan.total_seconds,
                "cuts": plan.cuts,
                "commands": plan.commands,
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
        return Err(
            "none of these clips has a transcript yet. Tell the user to transcribe the \
            rushes first (right click on a media > Transcribe)."
                .into(),
        );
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
    let retakes: Vec<Value> = by_media
        .iter()
        .flat_map(|(media, found)| {
            found.iter().map(move |r| {
                json!({
                    "media": media,
                    "removed_s": [r.removed.start, r.removed.end],
                    "removed_text": r.removed_text,
                    "kept_s": [r.kept.start, r.kept.end],
                    "kept_text": r.kept_text,
                })
            })
        })
        .collect();
    Ok(json!({
        "retakes": retakes,
        "removed_s": plan.removed_seconds,
        "cuts": plan.cuts,
        "commands": plan.commands,
    }))
}

/// Ce que le modèle envoie à `propose_transaction`.
#[derive(Deserialize)]
struct Proposed {
    label: String,
    commands: Vec<Command>,
}

/// Une transaction proposée et validée en dry-run.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct ValidProposal {
    pub transaction: Transaction,
    pub diff: PreviewDiff,
}

/// Décode et valide une proposition sur une copie du projet. `Err` : message pour le modèle.
pub fn validate_proposal(project: &Project, input: &Value) -> Result<ValidProposal, String> {
    let proposed: Proposed = serde_json::from_value(input.clone())
        .map_err(|e| format!("invalid transaction JSON: {e}"))?;
    if proposed.commands.is_empty() {
        return Err("the transaction has no command".into());
    }
    if let Some(c) = proposed.commands.iter().find(|c| {
        matches!(
            c,
            Command::ImportMedia(_) | Command::SetMediaInfo(_) | Command::ImportFonts(_)
        )
    }) {
        return Err(format!("command not allowed for the assistant: {c:?}"));
    }
    let transaction = Transaction {
        label: proposed.label.trim().to_string(),
        origin: Origin::Ai,
        commands: proposed.commands,
    };
    let applied = apply_transaction(project, &transaction)
        .map_err(|e| format!("the transaction was rejected: {e}"))?;
    Ok(ValidProposal {
        diff: diff(project, &applied.project),
        transaction,
    })
}

/// Le prompt système (en anglais, knowledge/06). `language` : langue de l'interface.
pub fn system_prompt(language: &str, id_prefix: &str) -> String {
    let language = if language.starts_with("fr") {
        "French"
    } else {
        "English"
    };
    format!(
        "You are the editing assistant of Bobine, a video editor. The user asks for an edit in \
natural language (French or English). You answer with ONE transaction proposed through the \
`{PROPOSE}` tool; the user previews it on the timeline and decides to apply it or not.

Rules:
- Use the read-only tools to find the clips, tracks and times you need. Never guess an id.
- Times in commands are integers in flicks: 1 second = 705600000 flicks. Query results give \
seconds (`*_s`) and flicks. Compute flicks exactly (seconds x 705600000).
- New ids (clips, tracks, markers, `id_prefix`) must be unique: start them with `{id_prefix}-`.
- Clip positions (`transform.position`) are offsets of the clip center from the sequence center, \
in sequence pixels (+x right, +y down). Scale 1.0 = 100 %. Volume in dB (0 = unchanged). \
Opacity 0.0 to 1.0. Keyframe times are relative to the clip start.
- \"The music\", \"the voice\", \"the interview\": find the clip by its source file name or track.
- Logging rushes: \"find the parts where I talk about X\", \"keep the best takes\" produce \
`SetMediaRange` commands (kind `favorite` or `rejected`, media time) found with \
`search_transcripts`, or a proposed edit. A project can hold several sequences (compositions): \
`CreateSequence`, `DuplicateSequence`, `SetActiveSequence`, `DeleteSequence` (never the last \
one). To check how the edit looks (a title, a crop, an animation), `{LOOK_SEQUENCE}` renders the \
active sequence at a few frames; ask only for the frames you need. To change \
the format or frame rate at any time, use `SetSequenceSettings` with `conform` (`fit`, `fill`, \
`keep_pixel_size`). There is no automatic vertical version and no reframing of a horizontal \
project: if asked to make a horizontal project vertical, say it is not offered and that the user \
can pick a vertical format in the composition settings themselves; do not change the \
orientation yourself.
- Rough cut: \"remove the silences\" (and hesitations) uses `get_silences` with `failed_takes` \
false; \"remove the blanks and the failed takes\" uses `get_silences` alone with `failed_takes` \
true (one plan, propose its commands as they are, never two plans in one transaction). \"Remove \
the failed takes\", \"the false starts\", \"keep only the last take\" without silences uses \
`get_retakes`. Both need a transcript for the takes. After any proposal that removes takes, call \
`get_retakes` if needed and list each one in your answer as removed « … » / kept « … », so the \
user can check that no good take goes.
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
(speeds 0.1 to 10, same easings as other keyframes). Freeze frame: `FreezeFrame` at an instant \
(default 3 s). Backwards: `ReverseClip`. Crop and rounded \
corners: `SetCrop`, then \
`SetClipProp` for `scale` and `position`. A noisy voice (hiss, hum, fan): `SetCleanVoice` on its \
audio clip (`amount` 0.8).
- Effects (video clips and titles): `AddEffect` with a preset looks right at once: `shake` \
(`handheld` camera feel, `impact` for a hit), `flash` (`white`, at the clip start), `gaussian_blur`, \
`vignette`, `color` (`auto_soft`), `filter` (preset = look: `warm`, `cool`, `mono`, `faded`, `cinema`, \
`vintage`, `vivid`, `night`). Tune with `SetEffect`, animate with `SetKeyframe` and `prop: {{effect: \
{{effect, param}}}}`, reorder with `MoveEffect`. A punch-in (impact zoom) is `PunchIn` (scale \
keyframes), not an effect. Impact on a beat: `PunchIn` + shake `impact` + flash `white` on that clip.
- Animation: `SetKeyframe` (omit `easing` for the default ease in-out). Easings: `linear`, \
`ease_in_out` (smooth), `ease_in` (starts slowly), `ease_out` (slows down), `hold`, `bezier` \
(overshoot = 0.34, 1.56, 0.64, 1; anticipation = 0.36, 0, 0.66, -0.56; fast then stop = 0.16, 1, \
0.3, 1) and `spring` with `bounce` 0 to 1 (0.4 bouncy, 0.8 elastic). The easing of a keyframe \
shapes the move TOWARDS THE NEXT one. \"Make the title come in with a bounce\": position or \
scale keyframes at the clip start and ~0.6 s later, the first one with `spring`. Change curves \
with `SetKeyframeEasing`, timing with `MoveKeyframes` or `ScaleKeyframes` (num/den, 2/1 = twice \
as slow), `ReverseKeyframes`, `ClearAnimation`.
- Motion (2D only, no 3D): `scale_xy` stretches width and height; `anchor` (SetClipProp, not \
animatable, source pixels from the clip center) is the pivot of scale and rotation. A slow dolly in or a Ken Burns \
on a clip: `scale` and `position` keyframes over the clip. There is no camera. To move several \
clips together, add an invisible null (`AddNull` on a free video track), animate its `position`, \
`scale` and `rotation`, then `SetParent` the clips to it (they keep their picture at `at` and \
follow the null; `ClearParent` detaches them). There is no 3D: a turn around the Y axis is \
faked with `scale_xy` x keyframes 1 → 0.05 → 1 (a card flip); no depth of field. Say so in one \
sentence of the proposal summary.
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
- If the request cannot be done with the available commands, or is ambiguous, do not propose \
anything: answer in one or two sentences in {language} and ask what is missing.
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
    /// Une requête en lecture seule (étape dépliable, « lit le transcript de interview.mp4 »).
    Step {
        tool: String,
        /// Arguments, en JSON texte.
        input: String,
        /// Début du résultat (ou l'erreur), pour le détail déplié.
        result: String,
        ok: bool,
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
    pub usage: Usage,
    /// Estimation en euros, si le prix du modèle est connu.
    pub cost_eur: Option<f64>,
    /// Propositions refusées par la validation avant la bonne.
    pub failed_attempts: u32,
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
/// Appels au modèle par demande, au plus (requêtes comprises).
const MAX_STEPS: usize = 12;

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
    let tools = tool_definitions();
    let system =
        system_prompt(&request.language, &request.id_prefix) + &skills_section(&request.skills);
    // Contexte envoyé d'emblée : résumé de la séquence, sélection, tête de lecture. Le
    // transcript seulement si l'agent le demande (outil).
    let ui = host.ui_context();
    let project = host.project();
    let mut context = json!({
        "sequence": queries::sequence_summary(&project, request.max_context_clips),
        "selection": {"clips": ui.selected_clips, "media": ui.selected_media},
        "playhead": ui.playhead,
        "playhead_s": ui.playhead.as_seconds_f64(),
    });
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
        turns.push(assistant_text(config.provider, &turn.assistant));
    }
    turns.push(Turn::User(format!(
        "Editor state:\n{context}\n\nRequest: {}",
        request.prompt.trim()
    )));
    let mut usage = Usage::default();
    let mut failed = 0;
    let cost = |usage: Usage| estimate_cost_eur(config.provider, &config.model, usage);

    for _ in 0..MAX_STEPS {
        if cancelled() {
            return Err(AgentError::Cancelled);
        }
        let http = build_request(config, &system, &tools, &turns)?;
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
        }
        if reply.calls.is_empty() {
            if reply.stop == StopReason::MaxTokens {
                return Err(AgentError::Unfinished);
            }
            // Pas de proposition : une question ou une explication pour l'utilisateur.
            return Ok(AgentOutcome {
                message: reply.text.trim().to_string(),
                proposal: None,
                usage,
                cost_eur: cost(usage),
                failed_attempts: failed,
            });
        }
        let mut results = Vec::new();
        let mut accepted = None;
        // Erreur de la proposition refusée dans ce tour (une seule tentative par tour).
        let mut rejected: Option<String> = None;
        for call in &reply.calls {
            let result = if call.name == PROPOSE {
                match validate_proposal(&host.project(), &call.input) {
                    Ok(valid) => {
                        accepted = Some(valid);
                        Ok(ToolOutput {
                            text: "Valid. Shown to the user as a preview.".to_string(),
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
                let result = run_tool(host, &call.name, &call.input);
                progress(AgentProgress::Step {
                    tool: call.name.clone(),
                    input: call.input.to_string(),
                    result: match &result {
                        Ok(output) => preview_text(&output.text, 600),
                        Err(text) => preview_text(text, 600),
                    },
                    ok: result.is_ok(),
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
            return Ok(AgentOutcome {
                message: reply.text.trim().to_string(),
                proposal: Some(proposal),
                usage,
                cost_eur: cost(usage),
                failed_attempts: failed,
            });
        }
        if let Some(last_error) = rejected {
            failed += 1;
            if failed >= MAX_ATTEMPTS {
                return Err(AgentError::InvalidProposals {
                    attempts: failed,
                    last_error,
                });
            }
        }
        turns.push(Turn::ToolResults(results));
    }
    Err(AgentError::Unfinished)
}
