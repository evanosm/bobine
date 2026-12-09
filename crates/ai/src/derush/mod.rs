//! DÉRUSH par l'IA (docs/ia/derush-et-effets-v1.md, partie A, lots D1 et D2) : lire les rushes
//! de n'importe quel genre, les découper en MOMENTS (`moments`), regrouper les VARIANTES d'un même
//! moment (`variants`), les noter par des mesures, puis UN appel au modèle de langage trie chaque
//! groupe (`triage`) : gardé, à voir ou écarté, variante choisie, raison courte. Le résultat est
//! écrit dans les plages des médias (`SetMediaRange`, `by_ai`) : rien n'est supprimé, les plages
//! posées à la main ne sont jamais touchées. Voir `README.md`.

pub mod moments;
pub mod triage;
pub mod variants;

use crate::agent::{AgentHost, ValidProposal, validate_proposal};
use crate::dossier;
use crate::llm::{LlmConfig, Transport, Usage};
use editor_core::Flicks;
use editor_core::command::{
    AddClip, AddMarker, Command, CreateSequence, EditMode, RemoveMediaRange, SetMediaRange,
};
use editor_core::ids::{ClipId, MarkerId, MediaId, RangeId, SequenceId, TrackId};
use editor_core::model::{Marker, MarkerAnchor, MarkerColor, MediaKind, MediaRangeKind, Project};
use editor_core::time::FLICKS_PER_SECOND;
use moments::{MediaFacts, Moment};
use serde_json::{Value, json};
use std::fmt::Write as _;
use triage::{Decision, State};

/// Coût du tri par minute de rush, en dollars : ~360 tokens lus et ~240 écrits par minute
/// (Sonnet 5.5 : 2 $ et 10 $ le million). Estimation, à recaler sur le banc du dérush.
const LLM_USD_PER_MINUTE: f64 = 0.004;
/// Consignes et liste des médias, une fois par demande.
const LLM_BASE_USD: f64 = 0.01;
/// Dossier du modèle vidéo par minute de rush (Gemini Flash, 1 image/s et le son, réponse
/// comprise). Estimation haute : un dossier déjà fait ne coûte rien.
const VIDEO_USD_PER_MINUTE: f64 = 0.01;

/// Une demande de dérush.
#[derive(Debug, Clone, PartialEq)]
pub struct DerushRequest {
    /// Ids des médias à dérusher, dans l'ordre voulu.
    pub media: Vec<String>,
    /// Intention facultative de l'utilisateur (« pub de 30 s », « les meilleures actions »).
    pub intent: String,
    /// Langue des raisons et du bilan (`fr`, `en`…).
    pub language: String,
    /// Préfixe des ids créés (unique par demande).
    pub id_prefix: String,
    /// Le modèle vidéo peut regarder un média qui n'a pas encore de dossier (payant).
    pub watch: bool,
}

/// Le dérush fait : la proposition (plages des médias), le bilan et ce qu'il a coûté.
#[derive(Debug, Clone, PartialEq)]
pub struct DerushOutcome {
    pub proposal: ValidProposal,
    pub summary: String,
    pub usage: Usage,
    /// Dossiers faits par le modèle vidéo pendant la demande (dollars).
    pub video_usd: f64,
    /// Moments trouvés (variantes comprises), puis leur répartition.
    pub moments: usize,
    pub kept: usize,
    pub maybe: usize,
    pub rejected: usize,
}

/// Textes rendus à l'utilisateur, dans sa langue (français, sinon anglais).
struct Texts {
    french: bool,
}

impl Texts {
    fn of(language: &str) -> Texts {
        Texts {
            french: language.trim().to_lowercase().starts_with("fr"),
        }
    }
    fn label(&self) -> &'static str {
        if self.french {
            "Dérush"
        } else {
            "Rushes logging"
        }
    }
    fn forgotten(&self) -> &'static str {
        if self.french {
            "Non trié : à revoir"
        } else {
            "Not sorted: to review"
        }
    }
    fn strong(&self) -> &'static str {
        if self.french {
            "Moment fort mesuré : à revoir"
        } else {
            "Strong measured moment: to review"
        }
    }
    fn other_variant(&self) -> &'static str {
        if self.french {
            "Variante : une autre est choisie"
        } else {
            "Variant: another one is chosen"
        }
    }
    fn summary(
        &self,
        media: usize,
        moments: usize,
        kept: usize,
        maybe: usize,
        rejected: usize,
    ) -> String {
        if self.french {
            format!(
                "{moments} moments dans {media} rush{} : {kept} gardés, {maybe} à voir, {rejected} écartés.",
                if media > 1 { "es" } else { "" }
            )
        } else {
            format!(
                "{moments} moments in {media} rush{}: {kept} kept, {maybe} to review, {rejected} rejected.",
                if media > 1 { "es" } else { "" }
            )
        }
    }
}

fn seconds(f: Flicks) -> f64 {
    f.0 as f64 / FLICKS_PER_SECOND as f64
}

fn flicks(s: f64) -> Flicks {
    Flicks((s * FLICKS_PER_SECOND as f64).round() as i64)
}

/// Dérushe les médias de la demande. `progress` reçoit l'étape en cours : `measure`, `watch`
/// (modèle vidéo), `moments`, `sort`.
pub fn run(
    config: &LlmConfig,
    request: &DerushRequest,
    host: &dyn AgentHost,
    transport: &dyn Transport,
    progress: &mut dyn FnMut(&str),
) -> Result<DerushOutcome, String> {
    let project = host.project();
    let texts = Texts::of(&request.language);
    progress("measure");
    let mut facts: Vec<MediaFacts> = Vec::new();
    let mut cards = String::new();
    let mut video_usd = 0.0;
    let mut unmeasured = 0;
    for id in &request.media {
        let asset = project
            .asset(&MediaId(id.clone()))
            .ok_or_else(|| format!("unknown media `{id}`"))?;
        let info = asset
            .info
            .as_ref()
            .ok_or_else(|| format!("media `{id}` is not probed yet"))?;
        // Une image fixe n'a pas de moments.
        if info.kind == MediaKind::Image || info.duration <= Flicks::ZERO {
            continue;
        }
        let transcript = host.transcript(id);
        let words = transcript.as_ref().map(|t| t.words()).unwrap_or_default();
        let language = transcript
            .as_ref()
            .map_or(request.language.clone(), |t| t.language.clone());
        let fillers = crate::silences::default_hesitations(&language);
        let dossier = match dossier::saved(host, id) {
            Some(d) => Some(d),
            None if request.watch && info.kind == MediaKind::Video => {
                progress("watch");
                // Un dossier raté ne fait pas échouer le dérush : les mesures locales restent.
                dossier::get_or_make(host, id)
                    .ok()
                    .inspect(|d| video_usd += d.usd)
            }
            None => None,
        };
        let faces = match info.kind {
            MediaKind::Video => host.faces(id, (Flicks::ZERO, info.duration)).ok(),
            _ => None,
        };
        let name = std::path::Path::new(&asset.path)
            .file_name()
            .map_or(id.clone(), |n| n.to_string_lossy().to_string());
        let signals = host.signals(id);
        // Ni mots, ni plans et pics mesurés, ni dossier : il n'y aurait que des tranches égales
        // triées à l'aveugle (1 h 20 en tranches de 30 s, 2026-12-04). Le média est laissé.
        if words.is_empty() && signals.is_none() && dossier.is_none() {
            unmeasured += 1;
            continue;
        }
        let outline = host.outline(id);
        let summary = dossier
            .as_ref()
            .map(|d| d.summary.clone())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| outline.as_ref().map(|o| o.summary.clone()))
            .unwrap_or_default();
        let _ = writeln!(
            cards,
            "- `{id}` ({name}, {}, {:.1} s, {}){}",
            format!("{:?}", info.kind).to_lowercase(),
            seconds(info.duration),
            if words.is_empty() {
                "no speech"
            } else {
                "speech"
            },
            if summary.trim().is_empty() {
                String::new()
            } else {
                format!(": {}", summary.trim().replace('\n', " "))
            }
        );
        facts.push(MediaFacts {
            id: id.clone(),
            duration: seconds(info.duration),
            retakes: crate::retakes::find_all(&words, &fillers),
            words,
            fillers,
            signals,
            outline,
            dossier,
            faces,
        });
    }
    if facts.is_empty() && unmeasured > 0 {
        return Err("no moment found: nothing could be measured in these media".into());
    }
    if facts.is_empty() {
        return Err("no video or audio media to log".into());
    }
    progress("moments");
    let mut all: Vec<Moment> = facts.iter().flat_map(moments::candidates).collect();
    for (n, m) in all.iter_mut().enumerate() {
        m.id = format!("m{}", n + 1);
    }
    if all.is_empty() {
        return Err("no moment found in these media".into());
    }
    let groups: Vec<(String, Vec<usize>)> = variants::group(&all, &facts)
        .into_iter()
        .enumerate()
        .map(|(n, members)| (format!("g{}", n + 1), members))
        .collect();
    progress("sort");
    let context = format!(
        "INTENT: {}\nUSER LANGUAGE (for the reasons): {}\n\nMEDIA\n{cards}",
        if request.intent.trim().is_empty() {
            "none given: keep what is usable in an edit"
        } else {
            request.intent.trim()
        },
        request.language
    );
    let mut usage = Usage::default();
    let mut decisions: Vec<Option<Decision>> = Vec::with_capacity(groups.len());
    for batch in groups.chunks(triage::BATCH) {
        decisions.extend(triage::ask(
            config, transport, &context, batch, &all, &mut usage,
        )?);
    }
    let settled = triage::settle(&decisions, &groups, &all, texts.forgotten(), texts.strong());
    let (commands, counts) =
        ranges_commands(&project, request, &facts, &groups, &all, &settled, &texts);
    let proposal = validate(&project, texts.label(), commands)?;
    let (kept, maybe, rejected) = counts;
    Ok(DerushOutcome {
        proposal,
        summary: texts.summary(facts.len(), all.len(), kept, maybe, rejected),
        usage,
        video_usd,
        moments: all.len(),
        kept,
        maybe,
        rejected,
    })
}

/// Les commandes du dérush : retire les plages de l'IA d'avant sur ces médias, pose une plage
/// par moment. Rend aussi (gardés, à voir, écartés).
fn ranges_commands(
    project: &Project,
    request: &DerushRequest,
    facts: &[MediaFacts],
    groups: &[(String, Vec<usize>)],
    moments: &[Moment],
    settled: &[Decision],
    texts: &Texts,
) -> (Vec<Command>, (usize, usize, usize)) {
    let mut commands = Vec::new();
    for f in facts {
        let Some(asset) = project.asset(&MediaId(f.id.clone())) else {
            continue;
        };
        for r in asset.ranges.iter().filter(|r| r.by_ai) {
            commands.push(Command::RemoveMediaRange(RemoveMediaRange {
                media: asset.id.clone(),
                id: r.id.clone(),
            }));
        }
    }
    let (mut kept, mut maybe, mut rejected) = (0, 0, 0);
    for ((group_id, members), decision) in groups.iter().zip(settled) {
        let group = (members.len() > 1).then(|| format!("{}-{group_id}", request.id_prefix));
        for &i in members {
            let m = &moments[i];
            let chosen = i == decision.pick;
            let kind = match (chosen, decision.state) {
                (true, State::Keep) => MediaRangeKind::Favorite,
                (true, State::Maybe) => MediaRangeKind::Maybe,
                _ => MediaRangeKind::Rejected,
            };
            match kind {
                MediaRangeKind::Favorite => kept += 1,
                MediaRangeKind::Maybe => maybe += 1,
                _ => rejected += 1,
            }
            let label = if chosen || decision.state == State::Reject {
                decision.reason.clone()
            } else {
                texts.other_variant().to_string()
            };
            let duration = facts
                .iter()
                .find(|f| f.id == m.media)
                .map_or(m.end, |f| f.duration);
            let (start, end) = (flicks(m.start.max(0.0)), flicks(m.end.min(duration)));
            if end <= start {
                continue;
            }
            commands.push(Command::SetMediaRange(SetMediaRange {
                media: MediaId(m.media.clone()),
                id: RangeId(format!("{}-{}", request.id_prefix, m.id)),
                kind,
                start,
                end,
                label: Some(label),
                group: group.clone(),
                by_ai: true,
            }));
        }
    }
    (commands, (kept, maybe, rejected))
}

/// Valide des commandes construites par Rust comme une proposition écrite (même barrière).
fn validate(
    project: &Project,
    label: &str,
    commands: Vec<Command>,
) -> Result<ValidProposal, String> {
    let values = commands
        .into_iter()
        .map(|c| serde_json::to_value(c).map_err(|e| e.to_string()))
        .collect::<Result<Vec<Value>, String>>()?;
    validate_proposal(project, &json!({ "label": label, "commands": values }))
}

/// Séquence « Sélection » : les plages Favorite des médias donnés, bout à bout dans l'ordre des
/// médias puis du temps, un marqueur de plage par moment avec sa raison.
pub fn selection(
    project: &Project,
    media: &[String],
    id_prefix: &str,
    name: &str,
) -> Result<ValidProposal, String> {
    let mut kept = Vec::new();
    for id in media {
        let asset = project
            .asset(&MediaId(id.clone()))
            .ok_or_else(|| format!("unknown media `{id}`"))?;
        let Some(info) = &asset.info else { continue };
        for r in asset
            .ranges
            .iter()
            .filter(|r| r.kind == MediaRangeKind::Favorite)
        {
            kept.push((asset.id.clone(), info.kind, r.clone()));
        }
    }
    if kept.is_empty() {
        return Err("no kept moment in these media".into());
    }
    let (width, height, fps) = match project.active() {
        Some(s) => (s.width, s.height, s.fps),
        None => {
            let info = project
                .asset(&kept[0].0)
                .and_then(|a| a.info.clone())
                .ok_or("no frame size")?;
            (info.width, info.height, info.fps)
        }
    };
    let sequence = SequenceId(format!("{id_prefix}-sel"));
    let mut commands = vec![Command::CreateSequence(CreateSequence {
        id: sequence.clone(),
        name: name.to_string(),
        width: Some(width),
        height: Some(height),
        fps: Some(fps),
    })];
    let mut at = 0i64;
    for (n, (media, kind, range)) in kept.iter().enumerate() {
        let frames = Flicks(range.end.0 - range.start.0).to_frame_floor(fps);
        if frames <= 0 {
            continue;
        }
        let track = match kind {
            MediaKind::Audio => sequence.derive("a1"),
            _ => sequence.derive("v1"),
        };
        let start = Flicks::from_frame(at, fps);
        let duration = Flicks::from_frame(frames, fps);
        commands.push(Command::AddClip(AddClip {
            id: ClipId(format!("{id_prefix}-sel.{n}")),
            media: media.clone(),
            track: TrackId(track.0),
            at: start,
            source_in: Some(range.start),
            duration: Some(duration),
            mode: Some(EditMode::Insert),
        }));
        commands.push(Command::AddMarker(AddMarker {
            marker: Marker {
                id: MarkerId(format!("{id_prefix}-selm{n}")),
                time: start,
                duration,
                label: range.label.clone(),
                color: MarkerColor::Green,
                author: None,
                resolved: false,
                anchor: MarkerAnchor::Sequence,
            },
        }));
        at += frames;
    }
    validate(project, name, commands)
}

/// Estimation du coût en dollars avant de lancer (modèle de langage + modèle vidéo si watch).
/// Haute pour le modèle vidéo : un média qui a déjà son dossier ne coûte rien de ce côté.
pub fn estimate(project: &Project, media: &[String], watch: bool) -> f64 {
    let mut minutes = 0.0;
    let mut video_minutes = 0.0;
    for id in media {
        let Some(info) = project
            .asset(&MediaId(id.clone()))
            .and_then(|a| a.info.as_ref())
        else {
            continue;
        };
        if info.kind == MediaKind::Image {
            continue;
        }
        let m = seconds(info.duration) / 60.0;
        minutes += m;
        if info.kind == MediaKind::Video {
            video_minutes += m;
        }
    }
    if minutes <= 0.0 {
        return 0.0;
    }
    let video = if watch {
        video_minutes * VIDEO_USD_PER_MINUTE
    } else {
        0.0
    };
    LLM_BASE_USD + minutes * LLM_USD_PER_MINUTE + video
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_in_french_or_english_follows_the_user_language() {
        assert_eq!(Texts::of("fr").label(), "Dérush");
        assert_eq!(Texts::of("en").label(), "Rushes logging");
        assert!(Texts::of("fr-FR").summary(2, 3, 1, 1, 1).contains("rushes"));
    }

    #[test]
    fn seconds_round_trip_through_flicks() {
        assert_eq!(seconds(flicks(12.5)), 12.5);
    }
}
