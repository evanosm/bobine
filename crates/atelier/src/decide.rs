//! DÉCIDER : la demande devient un brief (référence fixe du projet, §4.1), puis un plan
//! éditorial (§4.2 et §4.3) : des passages datés, chacun avec son rôle, les événements qui le
//! justifient et la raison du choix. Aucun outil de montage ici : la réflexion éditoriale
//! reste séparée de la manipulation de la timeline.

use crate::call::Model;
use crate::critic::Defect;
use crate::index::Index;
use editor_ai::llm::ToolDef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Le brief : ce que la demande attend, écrit une fois.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Brief {
    pub project_type: String,
    /// L'intention en une phrase.
    pub goal: String,
    pub duration_target_s: Option<f64>,
    pub duration_max_s: Option<f64>,
    /// `keep`, `9:16`, `16:9`, `1:1`.
    pub aspect: String,
    /// `calm`, `natural`, `fast`.
    pub pacing: String,
    pub dialogue_priority: String,
    pub preserve_authenticity: bool,
    pub captions: bool,
    pub hook_title: bool,
    #[serde(default)]
    pub must_include: Vec<String>,
    #[serde(default)]
    pub avoid: Vec<String>,
    /// Ce que l'agent suppose faute d'information.
    #[serde(default)]
    pub assumptions: Vec<String>,
}

/// Un passage retenu, dans l'ordre du montage. Le modèle ne donne que deux ids d'événements de
/// l'index (`from`, `to`) : jamais un instant. Rust en déduit le média et les bornes mesurées.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    /// Événement où le passage commence (son début).
    pub from: String,
    /// Événement où il finit (sa fin), du même média.
    pub to: String,
    #[serde(default)]
    pub media: String,
    #[serde(default)]
    pub from_s: f64,
    #[serde(default)]
    pub to_s: f64,
    /// hook, setup, development, climax, resolution, call_to_action, broll, reaction.
    pub role: String,
    #[serde(default)]
    pub events: Vec<String>,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub decision: String,
    pub why: String,
}

/// Le plan éditorial, traduit en commandes par `act`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// Libellé court de la proposition (langue de l'utilisateur).
    pub label: String,
    /// La structure : une partie et son intention par ligne.
    pub story: Vec<String>,
    pub segments: Vec<Segment>,
    #[serde(default)]
    pub decisions: Vec<Decision>,
    /// Texte du titre d'accroche (seulement si le brief en demande un).
    #[serde(default)]
    pub hook_text: Option<String>,
    /// Ce qui est dit à l'utilisateur : ce qui a été fait et les choix, une à trois phrases.
    pub message: String,
    /// La suite proposée sans la faire (effets, textes animés, illustrations).
    #[serde(default)]
    pub suggestions: Vec<String>,
}

const SYSTEM: &str = "You are the editorial brain of Atelier, an automatic video editor inside the \
Bobine editing app. You never touch the timeline yourself: you write structured decisions that \
the app turns into edits. Principles: understand the intention before cutting; build a structure \
(chronological or not) that a viewer follows; every choice is justified by events of the index; \
keep what works (minimum effective editing); never cut inside a sentence nor keep a failed take, a \
stutter or a hesitation at the start; prefer the final take of a line said several times; keep \
real human reactions; do not repeat an information; respect the asked length. Inferred emotions \
are guesses. Never add what nobody asked for (format change, captions, titles, music, effects): \
offer it as a suggestion instead. Speech is only one kind of event: footage without speech \
(gameplay, music, sport) is edited on actions, reactions, shots, beats and loud moments. Write \
user-facing text in the user's language.";

fn brief_tool() -> ToolDef {
    ToolDef {
        name: "submit_brief".into(),
        description: "The structured brief of the request, the fixed reference of the edit.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "project_type": {"type": "string", "description": "promo, tiktok, podcast_clip, gaming_highlight, interview, documentary, vlog, tutorial…"},
                "goal": {"type": "string", "description": "The intention in one sentence."},
                "duration_target_s": {"type": ["number", "null"]},
                "duration_max_s": {"type": ["number", "null"], "description": "Only when the user gives a maximum."},
                "aspect": {"type": "string", "enum": ["keep", "9:16", "16:9", "1:1"], "description": "keep unless the request or a style guide asks for a format or a network that needs one."},
                "pacing": {"type": "string", "enum": ["calm", "natural", "fast"]},
                "dialogue_priority": {"type": "string", "enum": ["high", "medium", "low"]},
                "preserve_authenticity": {"type": "boolean"},
                "captions": {"type": "boolean", "description": "Only if asked, or required by a checked style guide for speech."},
                "hook_title": {"type": "boolean", "description": "Only if asked, or required by a checked style guide."},
                "must_include": {"type": "array", "items": {"type": "string"}},
                "avoid": {"type": "array", "items": {"type": "string"}},
                "assumptions": {"type": "array", "items": {"type": "string"}}
            },
            "required": ["project_type", "goal", "duration_target_s", "duration_max_s", "aspect", "pacing", "dialogue_priority", "preserve_authenticity", "captions", "hook_title"]
        }),
    }
}

fn plan_tool() -> ToolDef {
    ToolDef {
        name: "submit_plan".into(),
        description: "The editorial plan: passages in edit order, each justified.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string"},
                "story": {"type": "array", "items": {"type": "string"}, "description": "Parts of the structure and their intention."},
                "segments": {"type": "array", "items": {
                    "type": "object",
                    "properties": {
                        "from": {"type": "string", "description": "Id of the event where the passage starts (its start), e.g. e12."},
                        "to": {"type": "string", "description": "Id of the event where it ends (its end), same media; the same id for one event."},
                        "role": {"type": "string", "enum": ["hook", "setup", "development", "climax", "resolution", "call_to_action", "broll", "reaction"]},
                        "events": {"type": "array", "items": {"type": "string"}},
                        "why": {"type": "string"}
                    },
                    "required": ["from", "to", "role", "events", "why"]
                }},
                "decisions": {"type": "array", "items": {"type": "object", "properties": {"decision": {"type": "string"}, "why": {"type": "string"}}, "required": ["decision", "why"]}},
                "hook_text": {"type": ["string", "null"]},
                "message": {"type": "string", "description": "To the user: what you made and your main choices, 1 to 3 sentences, first person."},
                "suggestions": {"type": "array", "items": {"type": "string"}, "description": "What could come next (effects, animated texts, illustrations), offered, not done."}
            },
            "required": ["label", "story", "segments", "decisions", "message", "suggestions"]
        }),
    }
}

fn request_text(prompt: &str, skills: &[editor_ai::agent::SkillPrompt]) -> String {
    let mut text = format!("REQUEST (from the user): «{prompt}»\n");
    for s in skills {
        text += &format!(
            "\nSTYLE GUIDE checked by the user, «{}»:\n{}\n",
            s.name, s.instructions
        );
    }
    text + "\n" + &quality_grid() + "\n"
}

/// Le brief de la demande (un appel).
pub fn brief(
    model: &Model<'_>,
    prompt: &str,
    skills: &[editor_ai::agent::SkillPrompt],
    index: &Index,
) -> Result<Brief, String> {
    let media: Vec<String> = index
        .media
        .iter()
        .map(|m| {
            format!(
                "`{}` {} {:.0} s {}x{} {}",
                m.id,
                m.kind,
                m.duration,
                m.width,
                m.height,
                if m.speech { "speech" } else { "no speech" }
            )
        })
        .collect();
    let user = format!(
        "{}\nMEDIA IN THE PROJECT: {}\nWrite the brief of this request.",
        request_text(prompt, skills),
        media.join("; ")
    );
    let check = |v: &Value| {
        serde_json::from_value::<Brief>(v.clone())
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    let value = model.submit(SYSTEM, &user, &brief_tool(), &check)?;
    serde_json::from_value(value).map_err(|e| e.to_string())
}

/// Part de la durée visée qu'un plan doit couvrir au moins : l'assemblage retire encore les
/// hésitations et les blancs, un plan plus court donne une vidéo trop courte.
const MIN_PLANNED: f64 = 0.9;
/// Dépassement toléré du maximum dans le plan (l'assemblage rogne au maximum demandé).
const MAX_PLANNED: f64 = 1.3;

/// Écart au plus (secondes) entre une borne d'un passage sans parole et le changement de plan
/// mesuré où elle se cale.
const SNAP_S: f64 = 1.0;

/// Le changement de plan mesuré le plus proche de `t`, à `SNAP_S` au plus, sinon `t`.
fn snap(t: f64, cuts: &[f64]) -> f64 {
    cuts.iter()
        .copied()
        .filter(|c| (c - t).abs() <= SNAP_S)
        .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
        .unwrap_or(t)
}

/// Lit un plan et traduit les ids d'événements de chaque passage en média et en bornes
/// mesurées : début du premier événement, fin du dernier. Sans parole, les bornes se calent sur
/// les changements de plan mesurés (avec parole, `assemble` les cale sur les phrases entières).
pub fn resolve(value: &Value, index: &Index) -> Result<Plan, String> {
    let mut plan: Plan = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    if plan.segments.is_empty() {
        return Err("no segment".into());
    }
    let event = |n: usize, id: &str| {
        index
            .events
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| format!("segment {n}: unknown event `{id}` (use ids of the index)"))
    };
    for (n, s) in plan.segments.iter_mut().enumerate() {
        let (from, to) = (event(n, &s.from)?, event(n, &s.to)?);
        if from.media != to.media {
            return Err(format!(
                "segment {n}: `{}` and `{}` are in different media; one passage is one media",
                s.from, s.to
            ));
        }
        let media = index
            .media
            .iter()
            .find(|m| m.id == from.media)
            .ok_or_else(|| format!("segment {n}: unknown media `{}`", from.media))?;
        let (mut a, mut b) = (from.start, to.end);
        if !media.speech {
            (a, b) = (snap(a, &media.cuts), snap(b, &media.cuts));
        }
        let (a, b) = (a.max(0.0), b.min(media.duration));
        if b - a < 0.2 {
            return Err(format!(
                "segment {n}: `{}` to `{}` is empty ({a:.2}-{b:.2} s): `to` must end after \
                `from` starts",
                s.from, s.to
            ));
        }
        s.media = from.media.clone();
        s.from_s = a;
        s.to_s = b;
    }
    Ok(plan)
}

/// Vérifie un plan contre l'index (`resolve`) et, avec le brief, une durée totale qui tient la
/// durée visée.
pub fn check_plan(value: &Value, index: &Index, brief: Option<&Brief>) -> Result<(), String> {
    let plan = resolve(value, index)?;
    let total: f64 = plan.segments.iter().map(|s| s.to_s - s.from_s).sum();
    if let Some(target) = brief.and_then(|b| b.duration_target_s.or(b.duration_max_s))
        && total < target * MIN_PLANNED
    {
        return Err(format!(
            "the segments add up to {total:.1} s for a target of {target:.0} s: add passages \
            (the app still removes hesitations and gaps)"
        ));
    }
    if let Some(max) = brief.and_then(|b| b.duration_max_s)
        && total > max * MAX_PLANNED
    {
        return Err(format!(
            "the segments add up to {total:.1} s for a maximum of {max:.0} s: keep fewer passages"
        ));
    }
    Ok(())
}

/// Ce que l'app applique d'office d'après le brief : jamais à proposer comme « la suite ».
fn applied(brief: &Brief) -> String {
    let mut done = Vec::new();
    if brief.aspect != "keep" {
        done.push(format!("format {} with face reframing", brief.aspect));
    }
    if brief.captions {
        done.push("captions".to_string());
    }
    if brief.hook_title {
        done.push("the hook title (your `hook_text`)".to_string());
    }
    if done.is_empty() {
        "nothing beyond the cut".into()
    } else {
        done.join(", ")
    }
}

const PLAN_RULES: &str = "The app snaps speech segments to word boundaries and removes \
hesitations and gaps, so plan a little more than the target length. Never write a duration or a \
number of seconds in `message`: the app adds the measured length itself. Your only levers are \
the segments (which, in what order, their bounds) and `hook_text`: the app places and styles the \
title, captions and framing, so never claim in `message` to have moved, restyled or reframed \
anything.";

/// La grille de qualité commune (`review::ACTIONS`) : la même que Bob relit et que le juge note,
/// pour qu'Atelier vise ce que les autres mesurent (une pub sans appel à l'action ratait « story »).
fn quality_grid() -> String {
    let lines: Vec<String> = editor_ai::review::ACTIONS
        .iter()
        .map(|(k, what)| format!("- {k}: {what}"))
        .collect();
    format!("QUALITY GRID of a finished edit:\n{}", lines.join("\n"))
}

/// Le plan éditorial (un appel).
pub fn plan(
    model: &Model<'_>,
    prompt: &str,
    skills: &[editor_ai::agent::SkillPrompt],
    brief: &Brief,
    index: &Index,
) -> Result<Plan, String> {
    let user = format!(
        "{}\nBRIEF (fixed reference, do not reinterpret):\n{}\n\n{}\nWrite the editorial plan. \
        A passage goes from the START of event `from` to the END of event `to` (same media): give \
        ids, never seconds (for speech the app snaps them to whole sentences; without speech to the \
        measured shot changes). To trim inside a long event, pick finer events (sentences, 
        shots). Order the segments as they will play. {PLAN_RULES} The app already \
        applies: {}; never offer those in `suggestions`.",
        request_text(prompt, skills),
        serde_json::to_string_pretty(brief).unwrap_or_default(),
        crate::index::render(index),
        applied(brief)
    );
    let value = model.submit(SYSTEM, &user, &plan_tool(), &|v| {
        check_plan(v, index, Some(brief))
    })?;
    resolve(&value, index)
}

/// Révision minimale du plan après la critique (§7.3) : seuls les défauts qui gênent changent
/// quelque chose, le reste du plan est gardé tel quel.
#[allow(clippy::too_many_arguments)] // tout ce que relit la révision, sans struct de plus
pub fn revise(
    model: &Model<'_>,
    prompt: &str,
    skills: &[editor_ai::agent::SkillPrompt],
    brief: &Brief,
    index: &Index,
    plan: &Plan,
    defects: &[Defect],
    checks: &str,
) -> Result<Plan, String> {
    let listed: Vec<String> = defects
        .iter()
        .map(|d| {
            format!(
                "- {} at {:.1} s of the edit{} ({}): {}. Suggested fix: {}",
                d.severity,
                d.at_s,
                d.segment
                    .map_or(String::new(), |n| format!(", segment {n}")),
                d.criterion,
                d.what,
                d.fix
            )
        })
        .collect();
    let user = format!(
        "{}\nBRIEF:\n{}\n\n{}\nYOUR CURRENT PLAN (segments numbered from 0):\n{}\n\nAn independent \
        critic watched the real export of this plan:\n{}\n\nMeasured checks of the app:\n{}\n\nRevise the \
        plan with MINIMUM EFFECTIVE EDITING: fix the blocking and major defects, ignore a minor or \
        arguable one, and keep every segment that works exactly as it is. Keep the length of the \
        brief: a dropped passage is replaced. {PLAN_RULES} The app already applies: {}; never \
        offer those in `suggestions`. Submit the whole revised plan.",
        request_text(prompt, skills),
        serde_json::to_string_pretty(brief).unwrap_or_default(),
        crate::index::render(index),
        serde_json::to_string_pretty(plan).unwrap_or_default(),
        if listed.is_empty() {
            "it did not watch: fix only what the measured checks warn about (⚠)".to_string()
        } else {
            listed.join("\n")
        },
        if checks.trim().is_empty() {
            "nothing to report"
        } else {
            checks
        },
        applied(brief)
    );
    let value = model.submit(SYSTEM, &user, &plan_tool(), &|v| {
        check_plan(v, index, Some(brief))
    })?;
    resolve(&value, index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{Event, MediaCard};

    fn card(id: &str, duration: f64, speech: bool, cuts: Vec<f64>) -> MediaCard {
        MediaCard {
            id: id.into(),
            name: format!("{id}.mp4"),
            kind: "video".into(),
            duration,
            width: 1920,
            height: 1080,
            speech,
            language: speech.then(|| "fr".into()),
            summary: String::new(),
            cuts,
        }
    }

    fn event(id: &str, media: &str, start: f64, end: f64) -> Event {
        Event {
            id: id.into(),
            media: media.into(),
            start,
            end,
            modality: "video",
            kind: "moment".into(),
            text: String::new(),
            confidence: 0.8,
            quality: String::new(),
        }
    }

    /// `m1` parlé (30 s, quatre phrases), `m2` sans parole (60 s, plans coupés à 10.3 et 20 s,
    /// deux moments datés à l'œil par un modèle).
    fn index() -> Index {
        Index {
            media: vec![
                card("m1", 30.0, true, vec![]),
                card("m2", 60.0, false, vec![10.3, 20.0]),
            ],
            events: vec![
                event("e1", "m1", 0.0, 2.0),
                event("e2", "m1", 2.0, 8.0),
                event("e3", "m1", 8.0, 22.0),
                event("e4", "m1", 22.0, 29.0),
                event("e5", "m2", 9.6, 9.6),
                event("e6", "m2", 19.5, 19.8),
                event("e7", "m2", 40.0, 45.0),
            ],
            video_usd: 0.0,
        }
    }

    fn plan_with(from: &str, to: &str) -> Value {
        json!({"label": "x", "story": [], "decisions": [], "message": "m", "suggestions": [],
            "segments": [{"from": from, "to": to, "role": "hook", "events": [], "why": "w"}]})
    }

    #[test]
    fn a_passage_runs_from_the_start_of_its_first_event_to_the_end_of_its_last() {
        let plan = resolve(&plan_with("e2", "e3"), &index()).unwrap();
        let s = &plan.segments[0];
        assert_eq!((s.media.as_str(), s.from_s, s.to_s), ("m1", 2.0, 22.0));
    }

    #[test]
    fn without_speech_the_bounds_snap_to_the_measured_shot_changes_within_one_second() {
        let plan = resolve(&plan_with("e5", "e6"), &index()).unwrap();
        let s = &plan.segments[0];
        assert_eq!((s.from_s, s.to_s), (10.3, 20.0));
        // Aucun changement de plan à moins d'une seconde : la borne reste celle de l'événement.
        let far = resolve(&plan_with("e7", "e7"), &index()).unwrap();
        assert_eq!((far.segments[0].from_s, far.segments[0].to_s), (40.0, 45.0));
    }

    #[test]
    fn an_unknown_event_a_passage_across_two_media_or_an_empty_one_is_refused_with_the_reason() {
        let err = |from: &str, to: &str| resolve(&plan_with(from, to), &index()).unwrap_err();
        assert!(err("e9", "e2").contains("unknown event `e9`"));
        assert!(err("e2", "e6").contains("different media"));
        assert!(err("e3", "e1").contains("empty"));
    }

    fn brief(target: Option<f64>, max: Option<f64>) -> Brief {
        serde_json::from_value(json!({"project_type": "promo", "goal": "g",
            "duration_target_s": target, "duration_max_s": max, "aspect": "keep",
            "pacing": "natural", "dialogue_priority": "high", "preserve_authenticity": true,
            "captions": false, "hook_title": false}))
        .unwrap()
    }

    #[test]
    fn a_plan_too_short_or_far_too_long_for_the_brief_is_refused_with_its_length() {
        let thirty = brief(Some(30.0), Some(30.0));
        let short = check_plan(&plan_with("e2", "e3"), &index(), Some(&thirty)).unwrap_err();
        assert!(short.contains("20.0 s for a target of 30 s"), "{short}");
        assert!(check_plan(&plan_with("e1", "e4"), &index(), Some(&thirty)).is_ok());
        let ten = brief(None, Some(10.0));
        let long = check_plan(&plan_with("e1", "e3"), &index(), Some(&ten)).unwrap_err();
        assert!(long.contains("maximum of 10 s"), "{long}");
        assert!(check_plan(&plan_with("e2", "e2"), &index(), Some(&brief(None, None))).is_ok());
    }

    #[test]
    fn the_finishing_the_app_applies_is_named_so_it_is_never_offered_as_a_next_step() {
        let mut b = brief(None, None);
        assert_eq!(applied(&b), "nothing beyond the cut");
        b.aspect = "9:16".into();
        b.captions = true;
        assert!(applied(&b).contains("9:16") && applied(&b).contains("captions"));
    }
}
