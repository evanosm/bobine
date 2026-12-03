//! Atelier : l'agent de montage à étages du document d'architecture (`docs/ia/atelier.md`),
//! construit avec les briques de Bob v2 pour lui être comparé au banc en duel
//! (`crates/app/tests/duel`). Hors de l'app : rien ici n'est compilé dans Bobine (gel de la v1).
//!
//! Quatre étages, chacun rend un objet lisible :
//! 1. PERCEVOIR (`index`) : un index d'événements datés de tous les médias.
//! 2. DÉCIDER (`decide`) : un brief fixe, puis un plan éditorial justifié.
//! 3. EXÉCUTER (`act`) : Rust traduit le plan en commandes par les constructeurs de Bob.
//! 4. ÉVALUER (`critic`) : un critique séparé regarde l'export réel ; une retouche minimale
//!    (`decide::revise`) seulement pour ce qui gêne, GARDÉE seulement si la critique de son
//!    propre export la juge meilleure (`critic::Critique::better_than`), deux tours au plus.
//!
//! Le modèle n'écrit jamais un instant : un passage va d'un id d'événement à un autre, Rust en
//! tire les bornes mesurées (`decide::resolve`). Le critique vidéo ne juge que le récit et ce qui
//! se voit à quelques images par seconde ; le rythme et les raccords sont mesurés par le code.

pub mod act;
pub mod call;
pub mod critic;
pub mod decide;
pub mod index;

use editor_ai::agent::{AgentHost, SkillPrompt, ValidProposal};
use editor_ai::llm::{LlmConfig, Transport, Usage};
use serde_json::{Value, json};

/// Une demande à Atelier.
#[derive(Debug, Clone)]
pub struct Request {
    pub prompt: String,
    pub skills: Vec<SkillPrompt>,
    /// Préfixe des ids créés.
    pub id_prefix: String,
    /// Le modèle vidéo regarde les médias sans dossier et le brouillon rendu (payant).
    pub watch: bool,
    /// Tours de critique au plus (0 : aucune critique).
    pub max_rounds: u32,
}

/// Un tour de critique.
#[derive(Debug, Clone, PartialEq)]
pub struct Round {
    pub defects: Vec<critic::Defect>,
    /// Note du critique vidéo sur 10.
    pub score: Option<f64>,
    pub checks: String,
    pub unseen: Option<String>,
    /// Retouche tentée après ce tour : gardée (`Ok`) ou jetée et pourquoi (`Err`) ; `None` :
    /// aucune.
    pub revision: Option<Result<(), String>>,
}

impl Round {
    fn of(c: &critic::Critique) -> Round {
        Round {
            defects: c.defects.clone(),
            score: c.score,
            checks: c.checks.clone(),
            unseen: c.unseen.clone(),
            revision: None,
        }
    }
}

/// Ce qu'Atelier rend, et la trace de chaque étage (pour le rapport du banc).
#[derive(Debug, Clone)]
pub struct Outcome {
    pub message: String,
    pub proposal: Option<ValidProposal>,
    pub usage: Usage,
    pub calls: u32,
    /// Modèle vidéo (dossiers et critiques), en dollars.
    pub video_usd: f64,
    pub events: usize,
    pub brief: Option<decide::Brief>,
    pub plan: Option<decide::Plan>,
    pub rounds: Vec<Round>,
}

impl Outcome {
    /// La trace en JSON (brief, plan, défauts) : ce qui servira plus tard de données de préférence.
    pub fn trace(&self) -> Value {
        json!({
            "events": self.events,
            "brief": self.brief,
            "plan": self.plan,
            "rounds": self.rounds.iter().map(|r| json!({
                "defects": r.defects,
                "checks": r.checks,
                "unseen": r.unseen,
                "score": r.score,
                "revision": match &r.revision {
                    None => Value::Null,
                    Some(Ok(())) => json!("kept"),
                    Some(Err(why)) => json!(format!("dropped: {why}")),
                },
            })).collect::<Vec<_>>(),
        })
    }
}

/// Le message à l'utilisateur : ce qui a été fait, la durée MESURÉE du montage (jamais celle que
/// le modèle croit), puis la suite proposée sans la faire.
fn message(plan: &decide::Plan, length_s: Option<f64>) -> String {
    let mut text = plan.message.trim().to_string();
    if let Some(s) = length_s {
        text += &format!(" Le montage dure {s:.0} s.");
    }
    if !plan.suggestions.is_empty() {
        text += "\n\nPour la suite, je peux : ";
        text += &plan.suggestions.join(" ; ");
        text += ".";
    }
    text
}

/// Lance Atelier sur une demande. `progress` reçoit le nom de chaque étage.
///
/// Arrêt de la boucle de critique : plus rien à retoucher, `max_rounds` retouches, une retouche
/// ratée, ou une retouche qui n'est PAS meilleure que la version d'avant (`Critique::better_than`,
/// jugée sur son propre export) : elle est alors jetée et la version d'avant est rendue.
pub fn run(
    config: &LlmConfig,
    request: &Request,
    host: &dyn AgentHost,
    transport: &dyn Transport,
    progress: &mut dyn FnMut(&str),
) -> Result<Outcome, String> {
    let model = call::Model::new(config, transport);
    progress("percevoir");
    let index = index::build(host, request.watch);
    let mut outcome = Outcome {
        message: String::new(),
        proposal: None,
        usage: Usage::default(),
        calls: 0,
        video_usd: index.video_usd,
        events: index.events.len(),
        brief: None,
        plan: None,
        rounds: Vec::new(),
    };
    let finish = |mut o: Outcome, model: &call::Model<'_>| {
        o.usage = model.usage.get();
        o.calls = model.calls.get();
        o
    };
    progress("brief");
    let brief = decide::brief(&model, &request.prompt, &request.skills, &index)?;
    outcome.brief = Some(brief.clone());
    progress("plan");
    let mut plan = decide::plan(&model, &request.prompt, &request.skills, &brief, &index)?;
    progress("exécuter");
    let mut built = act::build(host, &brief, &plan, &request.id_prefix)?;
    let before = host.project();
    let see = |built: &(ValidProposal, String), plan: &decide::Plan| {
        critic::critique(
            host,
            &before,
            &built.0.transaction,
            plan,
            &request.prompt,
            &brief,
            request.watch,
        )
    };
    if request.max_rounds > 0 {
        progress("critique 1");
        let mut current = see(&built, &plan)?;
        outcome.video_usd += current.usd;
        for round in 1..=request.max_rounds {
            let mut entry = Round::of(&current);
            if !current.fixable() {
                outcome.rounds.push(entry);
                break;
            }
            progress(&format!("retouche {round}"));
            let defects: Vec<critic::Defect> = current
                .defects
                .iter()
                .filter(|d| d.matters())
                .cloned()
                .collect();
            let attempt = decide::revise(
                &model,
                &request.prompt,
                &request.skills,
                &brief,
                &index,
                &plan,
                &defects,
                &current.checks,
            )
            .and_then(|p| act::build(host, &brief, &p, &request.id_prefix).map(|b| (p, b)));
            let (p, b) = match attempt {
                Ok(x) => x,
                // Une retouche ratée garde le montage d'avant (il marchait).
                Err(e) => {
                    entry.revision = Some(Err(e));
                    outcome.rounds.push(entry);
                    break;
                }
            };
            progress(&format!("critique {}", round + 1));
            let seen = see(&b, &p)?;
            outcome.video_usd += seen.usd;
            match seen.better_than(&current) {
                Ok(()) => {
                    entry.revision = Some(Ok(()));
                    outcome.rounds.push(entry);
                    plan = p;
                    built = b;
                    current = seen;
                    if round == request.max_rounds {
                        outcome.rounds.push(Round::of(&current));
                    }
                }
                Err(why) => {
                    entry.revision = Some(Err(why));
                    outcome.rounds.push(entry);
                    break;
                }
            }
        }
    }
    let length = editor_core::apply_transaction(&before, &built.0.transaction)
        .ok()
        .and_then(|r| r.project.active().map(|s| s.duration()))
        .map(|d| d.0 as f64 / editor_core::time::FLICKS_PER_SECOND as f64);
    outcome.message = message(&plan, length);
    outcome.plan = Some(plan);
    outcome.proposal = Some(built.0);
    Ok(finish(outcome, &model))
}
