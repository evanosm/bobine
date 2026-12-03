//! Effets sur la sélection (docs/ia/derush-et-effets-v1.md, partie B, lots E2 à E4) :
//! l'utilisateur sélectionne des clips et décrit un style ; en UN appel au modèle (coût fixe, ni
//! conversation ni boucle d'outils), le modèle choisit un GABARIT (`presets/effects/*.json`) et
//! le règle ; Rust construit la transaction avec des clips, keyframes et effets NATIFS,
//! retouchables à la main, sous un nom lisible (« Effet : zoom impact »).
//!
//! - `templates` : les gabarits (données), leurs réglages relus et bornés ;
//! - `context` : les repères MESURÉS (mots, phrases, attaques, pics, battements), les personnes,
//!   des zones du cadre et la bibliothèque, chacun numéroté : le modèle cite un numéro, jamais un
//!   instant ni des coordonnées ;
//! - `build` : les briques d'une recette → commandes (`presets`, `draw`, `sfx`, `track_null`).
//!
//! Sécurité : seuls `sfx` (banque embarquée) et un élément de `AgentHost::library` (liste rendue
//! par l'hôte, citée par son numéro) sont importés, par des commandes construites ici ; tout le
//! reste passe la barrière de `validate_proposal`.

mod build;
pub mod context;
mod fit;
pub mod templates;

use crate::agent::{self, AgentHost, SkillPrompt, ValidProposal};
use crate::llm::{self, LlmConfig, ToolDef, ToolResult, Transport, Turn, Usage};
use context::{Context, Subject};
use editor_core::command::Command;
use editor_core::editor::diff;
use editor_core::model::Project;
use editor_core::{Origin, Transaction, apply_transaction};
use serde_json::{Value, json};
use templates::SubjectNeed;

/// Nom de l'outil que le modèle doit appeler.
pub const CHOOSE_EFFECT: &str = "choose_effect";
/// Appels au plus : le premier, et un seul retour d'erreur au modèle.
const ATTEMPTS: usize = 2;
/// Modèle et tokens supposés pour `estimate` (le prix de Sonnet, celui de ce mode).
const ESTIMATE_MODEL: &str = "claude-sonnet-5-5";
const BASE_INPUT_TOKENS: u32 = 3_400;
const TOKENS_PER_CLIP: u32 = 400;
const OUTPUT_TOKENS: u32 = 700;

/// La demande de l'interface.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectRequest {
    /// Le style décrit par l'utilisateur.
    pub prompt: String,
    /// Les clips sélectionnés (ids).
    pub clips: Vec<String>,
    /// Langue de l'interface (`fr`, `en`) : message, textes par défaut, noms.
    pub language: String,
    /// Préfixe des ids créés (unique par demande).
    pub id_prefix: String,
    /// 0 = première proposition ; 1, 2… = « Autre version » (un autre gabarit ou d'autres
    /// réglages, jamais la même chose).
    pub variant: u32,
    /// Skills cochés.
    pub skills: Vec<SkillPrompt>,
}

/// Ce que rend `propose`.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectOutcome {
    pub proposal: ValidProposal,
    /// Court, dans la langue de l'interface.
    pub message: String,
    pub usage: Usage,
    /// Id du gabarit construit.
    pub template: String,
}

/// Un fichier d'une bibliothèque de l'utilisateur (dossiers déclarés dans les réglages).
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryItem {
    /// Chemin absolu, donné par l'hôte (jamais par le modèle).
    pub path: String,
    pub name: String,
    /// `video`, `audio` ou `image`.
    pub kind: String,
    pub duration_s: Option<f64>,
}

/// Un texte dans la langue de l'interface.
pub(crate) fn say(language: &str, fr: &str, en: &str) -> String {
    if language.starts_with("fr") {
        fr.to_string()
    } else {
        en.to_string()
    }
}

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: CHOOSE_EFFECT.into(),
        description: "Choose the effect for the selection: 2 or 3 options, best first, each with \
            a DIFFERENT template. Bobine builds the chosen one."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "options": {"type": "array", "minItems": 1, "maxItems": 3, "items": {
                    "type": "object",
                    "properties": {
                        "template": {"type": "string"},
                        "params": {"type": "object", "description": "Only the params to change \
                            from their defaults; texts in the user's language."},
                        "cue": {"type": "string", "description": "Id of a cue (c1, s2, w5, h1, l1, b3)."},
                        "subject": {"type": "string", "description": "p1… (person) or r1… (area), \
                            empty when the template needs none."},
                        "message": {"type": "string", "description": "One short sentence for the \
                            user, in the interface language: what this option does."}
                    },
                    "required": ["template", "message"]
                }}
            },
            "required": ["options"]
        }),
    }
}

fn system_prompt(request: &EffectRequest) -> String {
    format!(
        "You dress the clips the user selected in Bobine, a video editor. The user describes a \
style; you pick the template that fits best and set it. Bobine builds native, editable layers \
from it: you never write commands, times or coordinates.

Rules:
- Answer with `{CHOOSE_EFFECT}` only, once: 2 or 3 options, best first, each a different template.
- Timing: cite a cue id from the list (a word, a sentence, a hit, a loud peak, a beat, a clip \
start). Pick the cue the request points at (\"the kill\" = a hit or loud peak; \"the first \
sentence\" = s1).
- Subject: cite a person (p1…) or an area of the frame (r1…). Words like \"left\", \"who speaks\" \
are already resolved when the list says so.
- Library items: cite their number (L1…) in the `item` param, nothing else.
- Texts (titles, names, words) in the interface language, short, spelled as said; never invent \
a name or a figure that is not in the request or the words.
- `message`: one plain sentence in the interface language ({}), no emoji.

Templates:
{}{}",
        request.language,
        templates::catalog(),
        agent::skills_section(&request.skills)
    )
}

/// Propose l'effet décrit sur les clips sélectionnés : UN appel au modèle (plus un seul retour
/// d'erreur), construction en Rust, validation sur une copie du projet. `Err` : message pour
/// l'utilisateur, dans sa langue.
pub fn propose(
    config: &LlmConfig,
    request: &EffectRequest,
    host: &dyn AgentHost,
    transport: &dyn Transport,
) -> Result<EffectOutcome, String> {
    let lang = request.language.as_str();
    let project = host.project();
    let ctx = context::gather(&project, request, host)?;
    let system = system_prompt(request);
    let tool = tool_definition();
    let mut turns = vec![Turn::User(format!(
        "{}\nAnswer by calling `{CHOOSE_EFFECT}` once.",
        ctx.render(&project, request)
    ))];
    let mut usage = Usage::default();
    let mut last = String::from("no answer");
    for _ in 0..ATTEMPTS {
        let http = llm::build_request(config, &system, std::slice::from_ref(&tool), &turns)
            .map_err(|e| e.to_string())?;
        let body = transport.send(&http).map_err(|e| e.to_string())?;
        let reply = llm::parse_response(config.provider, &body).map_err(|e| e.to_string())?;
        usage.add(reply.usage);
        let Some(call) = reply
            .calls
            .iter()
            .find(|c| c.name == CHOOSE_EFFECT)
            .cloned()
        else {
            last = format!("`{CHOOSE_EFFECT}` was not called");
            turns.push(Turn::Assistant { raw: reply.raw });
            turns.push(Turn::User(format!("Call `{CHOOSE_EFFECT}` now.")));
            continue;
        };
        match realize(&project, &ctx, request, host, &call.input) {
            Ok((proposal, message, template)) => {
                return Ok(EffectOutcome {
                    proposal,
                    message,
                    usage,
                    template,
                });
            }
            Err(e) => {
                last = e.clone();
                turns.push(Turn::Assistant { raw: reply.raw });
                turns.push(Turn::ToolResults(vec![ToolResult {
                    id: call.id,
                    content: format!("Refused: {e}. Call `{CHOOSE_EFFECT}` again, fixed."),
                    is_error: true,
                    images: Vec::new(),
                }]));
            }
        }
    }
    Err(say(
        lang,
        &format!("L'effet n'a pas pu être construit : {last}"),
        &format!("The effect could not be built: {last}"),
    ))
}

/// L'option choisie par le modèle (selon `variant`), construite et validée.
fn realize(
    project: &Project,
    ctx: &Context,
    request: &EffectRequest,
    host: &dyn AgentHost,
    input: &Value,
) -> Result<(ValidProposal, String, String), String> {
    let mut options: Vec<&Value> = Vec::new();
    for option in input
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = option.get("template").and_then(Value::as_str).unwrap_or("");
        if !options
            .iter()
            .any(|o| o.get("template").and_then(Value::as_str) == Some(id))
        {
            options.push(option);
        }
    }
    if options.is_empty() {
        return Err("`options` is empty".into());
    }
    if request.variant > 0 && options.len() < 2 {
        return Err("this is another version: give 2 or 3 options with different templates".into());
    }
    let option = options[request.variant as usize % options.len()];
    let id = option.get("template").and_then(Value::as_str).unwrap_or("");
    let template = templates::find(id).ok_or_else(|| format!("unknown template `{id}`"))?;
    let cue = match option
        .get("cue")
        .and_then(Value::as_str)
        .filter(|c| !c.trim().is_empty())
    {
        Some(c) => ctx
            .cue(c.trim())
            .ok_or_else(|| format!("unknown cue `{c}`: cite an id of the list"))?,
        None => ctx
            .default_cue(&template.cue)
            .ok_or("the selection has no cue")?,
    }
    .clone();
    let given = option.get("params").cloned().unwrap_or(Value::Null);
    let params = templates::resolve(template, &given, cue.text.as_deref(), &ctx.library_kinds())?;
    let subject = pick_subject(
        ctx,
        option.get("subject").and_then(Value::as_str),
        template.subject,
    )?;
    let plan = build::Plan {
        template,
        params,
        cue,
        subject,
    };
    let built = build::build(project, ctx, &plan, request, host)?;
    let proposal = finish(project, &built.label, built.trusted, built.commands)?;
    let mut message = option
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| built.label.clone());
    for note in &built.notes {
        message.push(' ');
        message.push_str(note);
    }
    Ok((proposal, message, template.id.clone()))
}

/// Le sujet : celui que cite le modèle, sinon celui que désignent les mots, sinon la personne la
/// plus présente. `Err` (pour le modèle) si le gabarit en exige un et qu'aucun ne convient.
fn pick_subject(
    ctx: &Context,
    cited: Option<&str>,
    need: SubjectNeed,
) -> Result<Option<Subject>, String> {
    if need == SubjectNeed::None {
        return Ok(None);
    }
    if let Some(id) = cited.map(str::trim).filter(|c| !c.is_empty()) {
        if let Some(p) = ctx.people.iter().find(|p| p.id == id) {
            return Ok(Some(Subject::Person(p.clone())));
        }
        if let Some(area) = id
            .strip_prefix('r')
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(context::area)
        {
            return Ok(Some(Subject::Area {
                id: id.to_string(),
                area,
            }));
        }
        return Err(format!("unknown subject `{id}`: cite p1… or r1…"));
    }
    let from_words = ctx
        .from_words
        .as_ref()
        .and_then(|id| ctx.people.iter().find(|p| &p.id == id));
    let main = ctx
        .people
        .iter()
        .max_by(|a, b| (a.presence * a.w).total_cmp(&(b.presence * b.w)));
    match from_words.or(main) {
        Some(p) => Ok(Some(Subject::Person(p.clone()))),
        None if need == SubjectNeed::Required => Err(
            "this template needs a subject: cite a person (p1…) or an area of the frame (r1…)"
                .into(),
        ),
        None => Ok(None),
    }
}

/// Valide la proposition : les imports sûrs d'abord, hors de la barrière ; le reste par
/// `validate_proposal` (qui refuse tout import), sur le projet qui a déjà les imports.
fn finish(
    project: &Project,
    label: &str,
    trusted: Vec<Command>,
    commands: Vec<Value>,
) -> Result<ValidProposal, String> {
    let base = if trusted.is_empty() {
        project.clone()
    } else {
        apply_transaction(
            project,
            &Transaction {
                label: label.to_string(),
                origin: Origin::Ai,
                commands: trusted.clone(),
            },
        )
        .map_err(|e| format!("the import was rejected: {e}"))?
        .project
    };
    let valid = agent::validate_proposal(&base, &json!({"label": label, "commands": commands}))?;
    let transaction = Transaction {
        label: label.to_string(),
        origin: Origin::Ai,
        commands: [trusted, valid.transaction.commands].concat(),
    };
    let applied = apply_transaction(project, &transaction)
        .map_err(|e| format!("the transaction was rejected: {e}"))?;
    Ok(ValidProposal {
        diff: diff(project, &applied.project),
        transaction,
        notes: valid.notes,
    })
}

/// La langue d'une proposition, lue dans son nom (« Effet : … » ou « Effect: … »).
fn language_of(label: &str) -> &'static str {
    if label.starts_with("Effet") {
        "fr"
    } else {
        "en"
    }
}

/// Les clips d'avant la proposition qu'elle vise (`clip`, `clips`, `parent` de ses commandes).
fn targeted_clips(before: &Project, commands: &[Value]) -> Vec<String> {
    let Some(sequence) = before.active() else {
        return Vec::new();
    };
    let exists = |id: &str| {
        sequence
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .any(|c| c.id.0 == id)
    };
    let mut out: Vec<String> = Vec::new();
    for command in commands {
        for key in ["clip", "clips", "parent"] {
            let ids: Vec<&str> = match command.get(key) {
                Some(Value::String(s)) => vec![s.as_str()],
                Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
                _ => Vec::new(),
            };
            for id in ids {
                if exists(id) && !out.iter().any(|o| o == id) {
                    out.push(id.to_string());
                }
            }
        }
    }
    out
}

/// Rejoue une proposition faite sur `before` sur le projet `now` modifié entre-temps (l'utilisateur
/// a continué de monter) : re-valide ; si un clip visé n'existe plus (ou a bougé : ses instants
/// ne tiennent plus), `Err` avec un message clair dans la langue de l'interface.
pub fn rebase(
    before: &Project,
    now: &Project,
    proposal: &ValidProposal,
) -> Result<ValidProposal, String> {
    let label = proposal.transaction.label.as_str();
    let lang = language_of(label);
    let mut trusted = Vec::new();
    let mut rest = Vec::new();
    for command in &proposal.transaction.commands {
        match command {
            Command::ImportMedia(import) => {
                // Déjà importé entre-temps (un autre effet) : pas deux fois.
                if !import
                    .assets
                    .iter()
                    .all(|a| now.media.iter().any(|m| m.id == a.id))
                {
                    trusted.push(command.clone());
                }
            }
            Command::SetMediaInfo(set) => {
                if !now
                    .media
                    .iter()
                    .any(|m| m.id == set.media && m.info.is_some())
                {
                    trusted.push(command.clone());
                }
            }
            other => rest.push(serde_json::to_value(other).map_err(|e| e.to_string())?),
        }
    }
    let (Some(old_seq), Some(new_seq)) = (before.active(), now.active()) else {
        return Err(say(
            lang,
            "Aucune séquence ouverte.",
            "No sequence is open.",
        ));
    };
    if old_seq.id != new_seq.id {
        return Err(say(
            lang,
            "La séquence a changé : relance l'effet sur la sélection.",
            "The sequence changed: run the effect again on the selection.",
        ));
    }
    let find = |seq: &editor_core::model::Sequence, id: &str| {
        seq.tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .find(|c| c.id.0 == id)
            .cloned()
    };
    for id in targeted_clips(before, &rest) {
        let Some(old) = find(old_seq, &id) else {
            continue;
        };
        match find(new_seq, &id) {
            None => {
                return Err(say(
                    lang,
                    &format!(
                        "Le clip « {id} » visé par l'effet a été supprimé : relance l'effet sur la sélection."
                    ),
                    &format!(
                        "The clip “{id}” the effect was made for was deleted: run the effect again on the selection."
                    ),
                ));
            }
            Some(new)
                if new.timeline_start != old.timeline_start
                    || new.source_in != old.source_in
                    || new.duration != old.duration =>
            {
                return Err(say(
                    lang,
                    &format!(
                        "Le clip « {id} » a bougé depuis la demande : relance l'effet pour qu'il tombe au bon moment."
                    ),
                    &format!(
                        "The clip “{id}” moved since the request: run the effect again so it lands on the right moment."
                    ),
                ));
            }
            Some(_) => {}
        }
    }
    finish(now, label, trusted, rest).map_err(|e| {
        say(
            lang,
            &format!("L'effet ne tient plus sur le montage modifié : {e}"),
            &format!("The effect no longer fits the changed edit: {e}"),
        )
    })
}

/// Prix probable d'une demande, en dollars : un appel (prompt, gabarits, repères des clips,
/// skills) au tarif de Sonnet.
pub fn estimate(request: &EffectRequest) -> f64 {
    estimate_with(request, ESTIMATE_MODEL)
}

/// `estimate` au tarif d'un autre modèle ou tier du proxy (`bobine-edit` = Opus, l'option
/// « soigné » de l'app). 0 si le prix du modèle n'est pas connu.
pub fn estimate_with(request: &EffectRequest, model: &str) -> f64 {
    let skills: usize = request
        .skills
        .iter()
        .map(|s| s.instructions.len() + s.name.len())
        .sum();
    let clips = u32::try_from(request.clips.len().min(50)).unwrap_or(50);
    let input = BASE_INPUT_TOKENS
        + clips * TOKENS_PER_CLIP
        + u32::try_from((request.prompt.len() + skills) / 4).unwrap_or(u32::MAX / 2);
    let usage = Usage {
        input_tokens: input,
        output_tokens: OUTPUT_TOKENS,
        ..Usage::default()
    };
    // Barème des crédits à un facteur de 1 000 : 1 « crédit » = 1/100 000 de dollar, pour garder
    // la précision (un crédit réel vaut un centime).
    llm::estimate_credits(
        llm::ProviderKind::Anthropic,
        model,
        usage,
        llm::DEFAULT_FACTOR_MILLI * 1_000,
    )
    .map_or(0.0, |units| f64::from(units) / 100_000.0)
}
