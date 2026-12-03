//! ÉVALUER : un critique séparé de l'agent qui a monté (§7). Les contrôles techniques viennent
//! du code (`review::report` : coupe dans un mot, trous, durée) ; le jugement éditorial vient du
//! modèle vidéo qui regarde ET écoute l'export réel du brouillon. Il ne dit pas si c'est bien :
//! il liste les défauts, avec leur gravité et l'instant.

use crate::decide::{Brief, Plan};
use editor_ai::agent::AgentHost;
use editor_ai::video::{VideoAsk, VideoSource};
use editor_core::model::{Project, TrackKind};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, apply_transaction};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Un défaut relevé sur le montage rendu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Defect {
    /// Secondes du montage.
    pub at_s: f64,
    /// `blocking`, `major` ou `minor`.
    pub severity: String,
    /// narrative, authenticity, audio, visual, style, brief (et `checks`, `structure` du code).
    pub criterion: String,
    pub what: String,
    pub fix: String,
    /// Passage du plan joué à cet instant (rempli par Rust).
    #[serde(default)]
    pub segment: Option<usize>,
}

impl Defect {
    /// Un défaut qui mérite une retouche (les mineurs restent : modification minimale).
    pub fn matters(&self) -> bool {
        self.severity == "blocking" || self.severity == "major"
    }
}

/// Ce que le critique a vu.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Critique {
    pub defects: Vec<Defect>,
    /// Note globale du modèle vidéo sur 10 (`None` : il n'a pas regardé).
    pub score: Option<f64>,
    /// Contrôles du code (`review::report` puis `structure`), en anglais.
    pub checks: String,
    pub usd: f64,
    /// Pourquoi le modèle vidéo n'a pas regardé (indisponible, plafond).
    pub unseen: Option<String>,
}

impl Critique {
    /// Avertissements des contrôles du code (exacts, à l'image près).
    pub fn warnings(&self) -> usize {
        self.checks.matches('⚠').count()
    }

    /// Ce qui mérite une retouche : les défauts qui gênent, et, sans regard vidéo, rien d'autre
    /// que les avertissements du code (une retouche à l'aveugle ne suit que des mesures).
    pub fn fixable(&self) -> bool {
        if self.unseen.is_some() {
            self.warnings() > 0
        } else {
            self.defects.iter().any(Defect::matters) || self.warnings() > 0
        }
    }

    /// Poids des défauts : 3 bloquant, 2 majeur, 0.5 mineur.
    fn weight(&self) -> f64 {
        self.defects
            .iter()
            .map(|d| match d.severity.as_str() {
                "blocking" => 3.0,
                "major" => 2.0,
                _ => 0.5,
            })
            .sum()
    }

    /// La retouche `self` est-elle meilleure que `old` ? Jamais plus d'avertissements du code ;
    /// si le modèle vidéo a regardé les deux, une note pas plus basse et des défauts plus légers
    /// (ou une note plus haute à défauts égaux) ; sinon strictement moins d'avertissements.
    /// `Err` dit pourquoi la retouche est refusée.
    pub fn better_than(&self, old: &Critique) -> Result<(), String> {
        let (new_w, old_w) = (self.warnings(), old.warnings());
        if new_w > old_w {
            return Err(format!("code warnings {old_w} → {new_w}"));
        }
        match (self.score, old.score) {
            (Some(new), Some(was)) => {
                let (lighter, heavier) = (self.weight(), old.weight());
                if new < was {
                    Err(format!("critic score {was} → {new}"))
                } else if lighter < heavier || (lighter <= heavier && new > was) || new_w < old_w {
                    Ok(())
                } else {
                    Err(format!(
                        "no gain (score {was} → {new}, defects {heavier} → {lighter})"
                    ))
                }
            }
            (None, Some(_)) => Err("the revision was not seen by the video critic".into()),
            _ if new_w < old_w => Ok(()),
            _ => Err(format!(
                "no measured gain (code warnings {old_w} → {new_w})"
            )),
        }
    }
}

fn seconds(f: Flicks) -> f64 {
    f.0 as f64 / FLICKS_PER_SECOND as f64
}

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "score": {"type": "number", "description": "0 to 10: how well the edit serves the request and the brief, as a viewer."},
            "defects": {"type": "array", "items": {
                "type": "object",
                "properties": {
                    "at_s": {"type": "number"},
                    "severity": {"type": "string", "enum": ["blocking", "major", "minor"]},
                    "criterion": {"type": "string", "enum": ["narrative", "authenticity", "audio", "visual", "style", "brief"]},
                    "what": {"type": "string"},
                    "fix": {"type": "string"}
                },
                "required": ["at_s", "severity", "criterion", "what", "fix"]
            }}
        },
        "required": ["score", "defects"]
    })
}

fn prompt(request: &str, brief: &Brief) -> String {
    format!(
        "You are an independent editing critic. You did NOT make this edit and you do not \
        praise it: you list its defects, worst first, at most 6. The request (in the user's \
        language): «{request}». The brief the edit must follow: {}. You watch a few frames per \
        second: judge only what that shows reliably. Look for: a story that is hard to follow, \
        an idea said twice, an opening that does not hook, an ending that falls flat \
        (narrative), a human reaction cut or distorted (authenticity), a sentence cut in its \
        middle, a failed take or a stutter kept, music over the voice (audio), a face out of \
        frame, text over a face, unreadable text (visual), effects nobody asked for (style), the \
        brief not respected (brief). Do NOT judge rhythm, cut timing, flash frames or sync: the \
        app measures them exactly. Severity: blocking = not publishable; major = a viewer \
        notices; minor = arguable. Never ask for something the brief does not ask. `at_s` = \
        seconds of THIS video; `fix` = one concrete edit (keep, drop, move, trim a passage). An \
        edit with nothing wrong has no defect. `score`: 0 to 10 for the whole edit.",
        serde_json::to_string(brief).unwrap_or_default()
    )
}

/// Plan plus court que ça (secondes) : une image parasite, pas un plan.
const FLASH_S: f64 = 0.4;
/// Écart toléré à la durée visée par le brief (part de la cible).
const LENGTH_SLACK: f64 = 0.15;

/// Contrôles de structure, exacts et gratuits, sur la timeline elle-même : images parasites,
/// durée tenue face au brief, et la répartition des plans (en clair, sans avertissement).
pub fn structure(after: &Project, brief: &Brief) -> Vec<String> {
    let Some(sequence) = after.active() else {
        return vec![];
    };
    let mut out = Vec::new();
    let mut shots: Vec<f64> = sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.media().is_some())
        .map(|c| {
            let d = seconds(c.duration);
            if d < FLASH_S {
                out.push(format!(
                    "⚠ Flash shot of {d:.2} s at {:.1} s: merge it with a neighbour or drop it.",
                    seconds(c.timeline_start)
                ));
            }
            d
        })
        .collect();
    let length = seconds(sequence.duration());
    if let Some(target) = brief.duration_target_s
        && length < target * (1.0 - LENGTH_SLACK)
    {
        out.push(format!(
            "⚠ The edit lasts {length:.1} s for a target of {target:.0} s: add a passage."
        ));
    }
    if let Some(max) = brief.duration_max_s
        && length > max * (1.0 + LENGTH_SLACK / 3.0)
    {
        out.push(format!(
            "⚠ The edit lasts {length:.1} s for a maximum of {max:.0} s: drop a passage."
        ));
    }
    shots.sort_by(f64::total_cmp);
    if let (Some(median), Some(longest)) = (shots.get(shots.len() / 2), shots.last()) {
        out.push(format!(
            "Shots: {} (median {median:.1} s, longest {longest:.1} s), length {length:.1} s.",
            shots.len()
        ));
    }
    out
}

/// Le passage du plan que joue le montage à `at` (secondes) : le clip vidéo (sinon son) de la
/// séquence active à cet instant, ramené à l'instant de son média.
pub fn segment_at(after: &Project, plan: &Plan, at: f64) -> Option<usize> {
    let sequence = after.active()?;
    let t = Flicks((at * FLICKS_PER_SECOND as f64) as i64);
    let clip = [TrackKind::Video, TrackKind::Audio]
        .iter()
        .flat_map(|kind| sequence.tracks.iter().filter(move |tr| tr.kind == *kind))
        .flat_map(|tr| tr.clips.iter())
        .find(|c| {
            c.media().is_some() && c.timeline_start <= t && t < c.timeline_start + c.duration
        })?;
    let media = clip.media()?.0.clone();
    let source = seconds(clip.source_time_at(t - clip.timeline_start));
    plan.segments
        .iter()
        .position(|s| s.media == media && s.from_s - 0.5 <= source && source <= s.to_s + 0.5)
}

/// Critique de la proposition `commands` appliquée à `before`. `watch` : le modèle vidéo regarde
/// l'export (payant) ; sinon les contrôles du code seuls.
pub fn critique(
    host: &dyn AgentHost,
    before: &Project,
    proposal: &editor_core::Transaction,
    plan: &Plan,
    request: &str,
    brief: &Brief,
    watch: bool,
) -> Result<Critique, String> {
    let after = apply_transaction(before, proposal)
        .map_err(|e| e.to_string())?
        .project;
    let mut checks = editor_ai::review::report(before, &after, &|m| host.transcript(m));
    for line in structure(&after, brief) {
        checks += "\n";
        checks += &line;
    }
    let mut critique = Critique {
        checks,
        ..Critique::default()
    };
    if !watch {
        critique.unseen = Some("video critic off".into());
        return Ok(critique);
    }
    let end = after.active().map_or(Flicks::ZERO, |s| s.duration());
    let ask = VideoAsk {
        source: VideoSource::Render {
            project: Box::new(after.clone()),
            from: Flicks::ZERO,
            to: end,
        },
        prompt: prompt(request, brief),
        schema: schema(),
        fps: 2.0,
    };
    match host.ask_video(&ask) {
        Ok(answer) => {
            critique.usd = answer.usd;
            critique.score = answer.json["score"].as_f64();
            let mut defects: Vec<Defect> = answer.json["defects"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|d| serde_json::from_value::<Defect>(d.clone()).ok())
                        .collect()
                })
                .unwrap_or_default();
            for d in &mut defects {
                d.segment = segment_at(&after, plan, d.at_s);
            }
            critique.defects = defects;
        }
        Err(e) => critique.unseen = Some(e),
    }
    Ok(critique)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_blocking_and_major_defects_ask_for_a_new_pass() {
        let d = |s: &str| Defect {
            at_s: 1.0,
            severity: s.into(),
            criterion: "audio".into(),
            what: String::new(),
            fix: String::new(),
            segment: None,
        };
        assert!(d("blocking").matters());
        assert!(d("major").matters());
        assert!(!d("minor").matters());
    }

    #[test]
    fn the_critic_schema_requires_a_time_and_a_severity_for_every_defect() {
        let required = &schema()["properties"]["defects"]["items"]["required"];
        assert!(
            required
                .as_array()
                .is_some_and(|r| r.contains(&json!("at_s")) && r.contains(&json!("severity")))
        );
    }

    fn seen(score: f64, severities: &[&str], warnings: usize) -> Critique {
        Critique {
            defects: severities
                .iter()
                .map(|s| Defect {
                    at_s: 1.0,
                    severity: (*s).into(),
                    criterion: "narrative".into(),
                    what: String::new(),
                    fix: String::new(),
                    segment: None,
                })
                .collect(),
            score: Some(score),
            checks: "⚠ x\n".repeat(warnings),
            usd: 0.0,
            unseen: None,
        }
    }

    #[test]
    fn a_revision_is_kept_only_when_its_own_critique_is_better() {
        let old = seen(6.0, &["major", "minor"], 1);
        assert!(
            seen(6.0, &["minor"], 1).better_than(&old).is_ok(),
            "défaut levé"
        );
        assert!(
            seen(7.0, &["major", "minor"], 1).better_than(&old).is_ok(),
            "meilleure note"
        );
        assert!(
            seen(6.0, &["major", "minor"], 0).better_than(&old).is_ok(),
            "avertissement levé"
        );
        let worse = seen(5.0, &[], 0).better_than(&old).unwrap_err();
        assert!(worse.contains("score"), "{worse}");
        assert!(
            seen(8.0, &[], 2).better_than(&old).is_err(),
            "un avertissement de plus"
        );
        assert!(
            seen(6.0, &["major", "minor"], 1).better_than(&old).is_err(),
            "rien de gagné"
        );
    }

    #[test]
    fn without_the_video_model_only_code_warnings_ask_for_and_justify_a_revision() {
        let mut blind = seen(0.0, &["blocking"], 0);
        blind.score = None;
        blind.unseen = Some("cap".into());
        assert!(!blind.fixable(), "un défaut sans regard ne compte pas");
        let mut warned = blind.clone();
        warned.checks = "⚠ a\n⚠ b".into();
        assert!(warned.fixable());
        assert!(
            blind.better_than(&warned).is_ok(),
            "deux avertissements levés"
        );
        assert!(warned.better_than(&warned).is_err());
        assert!(
            blind.better_than(&seen(5.0, &[], 0)).is_err(),
            "pas vue contre vue"
        );
    }
}
