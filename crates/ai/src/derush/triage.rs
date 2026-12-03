//! Le TRI : un appel au modèle de langage lit la liste compacte des groupes (ids, notes, textes)
//! et l'intention, et rend pour chaque groupe un état, la variante choisie et une raison. Le
//! modèle ne donne jamais d'instant, seulement des ids. Un groupe oublié est « à voir », un
//! moment fort mesuré n'est jamais écarté : ne jamais perdre un bon moment.

use super::moments::Moment;
use crate::llm::{self, LlmConfig, ToolDef, ToolResult, Transport, Turn, Usage};
use serde_json::{Value, json};
use std::fmt::Write as _;

pub const SUBMIT: &str = "submit_derush";
/// Essais au plus pour obtenir un tri valide (le refus d'un essai revient au modèle).
const ATTEMPTS: usize = 3;
/// Groupes triés par appel au plus : la réponse tient dans la sortie du modèle (un très long
/// rush se trie en quelques appels, un par tranche).
pub const BATCH: usize = 150;
/// Longueur d'une raison (caractères).
pub const MAX_REASON: usize = 80;
/// Longueur d'un texte de moment dans la liste (caractères).
const MAX_TEXT: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Keep,
    Maybe,
    Reject,
}

/// La décision pour un groupe : état, indice (dans `moments`) de la variante choisie, raison.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub state: State,
    pub pick: usize,
    pub reason: String,
}

const SYSTEM: &str = "You sort the moments of video rushes for a video editor, before the edit. \
Rushes can be anything: takes of a script, a filmed podcast, a gameplay stream, a wedding, a vlog, \
sport, b-roll. Never assume the video is spoken.\n\
Each GROUP is one moment. Its variants are takes of the same line, the same instant seen by \
several cameras, a false start and its retake, or near identical shots.\n\
For EVERY group decide:\n\
- state: `keep` (useful for the edit), `maybe` (unsure: the user will review it), `reject` \
(unusable: failed or abandoned take, false start, dead time, blurry or empty shot, off topic);\n\
- pick: the id of the best variant (the most fluent complete take, looking at the camera, not \
read, clean picture). A group with one variant: pick it;\n\
- reason: why, concrete (what is said or seen), in the user's language, 80 characters at most.\n\
Absolute priority: never lose a good moment. When unsure, `maybe`, never `reject`.\n\
Measures, 0 to 1: flu = speech fluency, en = sound energy, mo = motion, face = faces visible, \
cam = looks at the camera, seen = rating by a video model, len = useful length. Tags are \
measured facts. The intent of the user tells what is useful.";

pub fn tool() -> ToolDef {
    ToolDef {
        name: SUBMIT.into(),
        description: "Give the decision for every group of the list.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "decisions": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "group": {"type": "string", "description": "Group id, e.g. g3."},
                            "state": {"type": "string", "enum": ["keep", "maybe", "reject"]},
                            "pick": {"type": "string", "description": "Id of the chosen variant, e.g. m12."},
                            "reason": {"type": "string", "description": "80 characters at most, in the user's language."}
                        },
                        "required": ["group", "state", "pick", "reason"]
                    }
                }
            },
            "required": ["decisions"]
        }),
    }
}

fn short(text: &str, max: usize) -> String {
    let text = text.trim().replace(['\n', '"'], " ");
    match text.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text,
    }
}

/// La liste des groupes `groups` (indices dans `moments`), un moment par ligne.
pub fn render(groups: &[(String, Vec<usize>)], moments: &[Moment]) -> String {
    let mut out = String::from(
        "GROUPS (moment id, media, start-end seconds of the media, kind, measures, [tags], text)\n",
    );
    for (id, members) in groups {
        let _ = writeln!(
            out,
            "{id}{}",
            if members.len() > 1 {
                format!(" ({} variants)", members.len())
            } else {
                String::new()
            }
        );
        for &i in members {
            let m = &moments[i];
            let _ = writeln!(
                out,
                "  {} {} {:.1}-{:.1} {} {}{}{}",
                m.id,
                m.media,
                m.start,
                m.end,
                m.kind,
                m.score.render(),
                if m.tags.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", short(&m.tags.join(", "), MAX_TEXT))
                },
                if m.text.is_empty() {
                    String::new()
                } else {
                    format!(" \"{}\"", short(&m.text, MAX_TEXT))
                }
            );
        }
    }
    out
}

/// Relit la réponse du modèle : une décision par groupe cité. Un groupe ou une variante inconnus
/// sont refusés (le modèle corrige) ; un groupe absent reste `None` (« à voir » plus loin).
pub fn parse(
    input: &Value,
    groups: &[(String, Vec<usize>)],
    moments: &[Moment],
) -> Result<Vec<Option<Decision>>, String> {
    let list = input
        .get("decisions")
        .and_then(Value::as_array)
        .ok_or("`decisions` must be a list")?;
    let mut out: Vec<Option<Decision>> = vec![None; groups.len()];
    for d in list {
        let text = |key: &str| {
            d.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
        };
        let group = text("group");
        let g = groups
            .iter()
            .position(|(id, _)| id == group)
            .ok_or_else(|| format!("unknown group `{group}`"))?;
        let state = match text("state") {
            "keep" => State::Keep,
            "maybe" => State::Maybe,
            "reject" => State::Reject,
            other => return Err(format!("group `{group}`: unknown state `{other}`")),
        };
        let pick = text("pick");
        let members = &groups[g].1;
        let chosen = match members.iter().copied().find(|&i| moments[i].id == pick) {
            Some(i) => i,
            // Un seul choix possible : l'id oublié ou mal écrit ne coûte pas un appel de plus.
            None if members.len() == 1 => members[0],
            None => {
                return Err(format!(
                    "group `{group}`: `{pick}` is not one of its variants ({})",
                    members
                        .iter()
                        .map(|&i| moments[i].id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        };
        if out[g].is_none() {
            out[g] = Some(Decision {
                state,
                pick: chosen,
                reason: short(text("reason"), MAX_REASON),
            });
        }
    }
    Ok(out)
}

/// Demande le tri d'une tranche de groupes. `context` : médias et intention, déjà écrits.
pub fn ask(
    config: &LlmConfig,
    transport: &dyn Transport,
    context: &str,
    groups: &[(String, Vec<usize>)],
    moments: &[Moment],
    usage: &mut Usage,
) -> Result<Vec<Option<Decision>>, String> {
    let tool = tool();
    let user = format!(
        "{context}\n{}\nAnswer by calling `{SUBMIT}` once, with a decision for each of the {} group(s).",
        render(groups, moments),
        groups.len()
    );
    let mut turns = vec![Turn::User(user)];
    let mut last_error = String::from("no answer");
    for _ in 0..ATTEMPTS {
        let request = llm::build_request(config, SYSTEM, std::slice::from_ref(&tool), &turns)
            .map_err(|e| e.to_string())?;
        let body = transport.send(&request).map_err(|e| e.to_string())?;
        let reply = llm::parse_response(config.provider, &body).map_err(|e| e.to_string())?;
        usage.add(reply.usage);
        let Some(call) = reply.calls.iter().find(|c| c.name == SUBMIT).cloned() else {
            last_error = format!("`{SUBMIT}` was not called");
            turns.push(Turn::Assistant { raw: reply.raw });
            turns.push(Turn::User(format!("Call `{SUBMIT}` now.")));
            continue;
        };
        match parse(&call.input, groups, moments) {
            Ok(decisions) => return Ok(decisions),
            Err(e) => {
                last_error = e.clone();
                turns.push(Turn::Assistant { raw: reply.raw });
                turns.push(Turn::ToolResults(vec![ToolResult {
                    id: call.id,
                    content: format!("Refused: {e}. Call `{SUBMIT}` again, fixed."),
                    is_error: true,
                    images: Vec::new(),
                }]));
            }
        }
    }
    Err(format!("`{SUBMIT}`: {last_error}"))
}

/// Ce que devient chaque groupe : la décision du modèle, ou « à voir » avec la meilleure variante
/// mesurée s'il l'a oublié ; un groupe écarté qui porte un moment fort mesuré passe « à voir ».
pub fn settle(
    decisions: &[Option<Decision>],
    groups: &[(String, Vec<usize>)],
    moments: &[Moment],
    forgotten_reason: &str,
    strong_reason: &str,
) -> Vec<Decision> {
    groups
        .iter()
        .zip(decisions)
        .map(|((_, members), decision)| match decision {
            Some(d) if d.state == State::Reject && members.iter().any(|&i| moments[i].strong) => {
                Decision {
                    state: State::Maybe,
                    pick: d.pick,
                    reason: strong_reason.to_string(),
                }
            }
            Some(d) => d.clone(),
            None => Decision {
                state: State::Maybe,
                pick: best_measured(members, moments),
                reason: forgotten_reason.to_string(),
            },
        })
        .collect()
}

/// La variante la mieux notée ; la plus tardive à égalité (on recommence jusqu'à la bonne).
pub fn best_measured(members: &[usize], moments: &[Moment]) -> usize {
    members
        .iter()
        .copied()
        .max_by(|&a, &b| {
            let (x, y) = (&moments[a], &moments[b]);
            x.score
                .total()
                .total_cmp(&y.score.total())
                .then(x.start.total_cmp(&y.start))
        })
        .unwrap_or(0)
}
