//! `compare_takes` (2026-12-02, idée de l'utilisateur après l'essai 3 : « des prises ratées et des
//! bégaiements dans le final ») : Rust retrouve, dans TOUS les rushes transcrits, les prises d'une
//! même phrase (mêmes mots à 60 % au moins), les monte bout à bout dans une bobine de comparaison
//! et le modèle vidéo choisit la meilleure de chaque groupe en UN appel (fluide, entière, sans
//! bégaiement ni lapsus, regard caméra, lumière). Sans modèle vidéo : choix local (prise entière,
//! sans mot répété, la plus tardive à égalité).

use crate::agent::AgentHost;
use crate::llm::ToolDef;
use crate::review::clock;
use crate::transcript::{Word, ends_sentence, sentences};
use crate::video::{VideoAsk, VideoSource};
use editor_core::command::{AddClip, Command, CreateSequence, EditMode};
use editor_core::ids::{ClipId, MediaId, SequenceId, TrackId};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Origin, Transaction, apply_transaction};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub const COMPARE_TAKES: &str = "compare_takes";
/// Une phrase qui compte : au moins ces mots utiles.
const MIN_WORDS: usize = 4;
/// Part des mots communs (Jaccard) pour dire « la même phrase, redite ».
const SAME: f64 = 0.6;
/// Prises comparées par phrase au plus (les meilleures au jugé local).
const MAX_TAKES: usize = 4;
/// Groupes comparés au plus en un appel (bobine de quelques minutes).
const MAX_GROUPS: usize = 12;
/// Respiration autour d'une prise dans la bobine (secondes).
const PAD_S: f64 = 0.15;

const FILLERS: [&str; 9] = ["euh", "heu", "hum", "hmm", "bah", "ben", "uh", "um", "erm"];

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: COMPARE_TAKES.into(),
        description: "Raw rushes with several takes: for each sentence of your `passages` \
            (`{media, from, to}`, media frames or timecodes), Bobine finds every take of that \
            sentence in all transcribed rushes and picks the best one (watched by the video \
            model when available). Assemble the takes it returns."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {"passages": {"type": "array", "items": {"type": "object"}}},
            "required": ["passages"]
        }),
    }
}

/// Une prise d'une phrase.
#[derive(Debug, Clone, PartialEq)]
pub struct Take {
    pub media: String,
    pub start: f64,
    pub end: f64,
    pub text: String,
    tokens: Vec<String>,
    /// Un mot ou un groupe de mots dit deux fois de suite (« un vrai courtier augmenté, avec un
    /// vrai courtier augmenté »).
    pub stutter: bool,
    pub complete: bool,
    fillers: usize,
    /// Ce qu'en dit le dossier vidéo déjà fait du rush (`None` : pas de dossier) : part de la
    /// phrase face caméra, lecture d'un écran, statut de la prise (`final`, `retake`, `failed`…).
    pub seen: Option<Seen>,
}

/// Le regard et le statut d'une prise, d'après le dossier (2026-12-02, essai 4 : deux prises où elle
/// lisait son écran gardées faute de modèle vidéo au moment du choix).
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub camera: f32,
    pub reads: bool,
    pub status: String,
}

fn normalize(word: &str) -> String {
    word.trim()
        .replace('’', "'")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

fn take_of(media: &str, words: &[Word]) -> Option<Take> {
    let (first, last) = (words.first()?, words.last()?);
    let all: Vec<String> = words
        .iter()
        .map(|w| normalize(&w.text))
        .filter(|t| !t.is_empty())
        .collect();
    let tokens: Vec<String> = all
        .iter()
        .filter(|t| !FILLERS.contains(&t.as_str()))
        .cloned()
        .collect();
    Some(Take {
        media: media.to_string(),
        start: first.start,
        end: last.end,
        text: words
            .iter()
            .map(|w| w.text.trim())
            .collect::<Vec<_>>()
            .join(" "),
        stutter: stutters(&tokens),
        complete: ends_sentence(&last.text),
        fillers: all.len() - tokens.len(),
        tokens,
        seen: None,
    })
}

/// Un mot répété de suite, ou un groupe de 2 à 3 mots redit dans la même phrase.
fn stutters(tokens: &[String]) -> bool {
    if tokens.windows(2).any(|w| w[0] == w[1]) {
        return true;
    }
    (2..=3).any(|n| {
        let grams: Vec<&[String]> = tokens.windows(n).collect();
        grams
            .iter()
            .enumerate()
            .any(|(i, g)| grams[i + 1..].iter().any(|h| h == g))
    })
}

fn same_sentence(a: &Take, b: &Take) -> bool {
    if a.tokens.len() < MIN_WORDS || b.tokens.len() < MIN_WORDS {
        return false;
    }
    let (sa, sb): (BTreeSet<&String>, BTreeSet<&String>) =
        (a.tokens.iter().collect(), b.tokens.iter().collect());
    let common = sa.intersection(&sb).count() as f64;
    common / sa.union(&sb).count() as f64 >= SAME
}

/// Note locale d'une prise : entière, sans bégaiement, peu d'hésitations ; la plus tardive
/// gagne à égalité (on recommence jusqu'à la bonne).
fn local_score(take: &Take) -> f64 {
    let mut score = 0.0;
    if take.complete {
        score += 2.0;
    }
    if !take.stutter {
        score += 3.0;
    }
    if let Some(seen) = &take.seen {
        score += f64::from(seen.camera) * 3.0;
        if seen.reads {
            score -= 3.0;
        }
        score += match seen.status.as_str() {
            "final" | "single" => 1.5,
            "failed" | "off_script" => -3.0,
            "retake" => -1.0,
            _ => 0.0,
        };
    }
    score - take.fillers as f64 * 0.5 + take.start / 100_000.0
}

/// Pose sur chaque prise ce que le dossier de son rush en dit (lignes qui la recouvrent le plus).
fn annotate(takes: &mut [Take], dossiers: &[(String, Vec<crate::dossier::Line>)]) {
    for take in takes.iter_mut() {
        let Some((_, lines)) = dossiers.iter().find(|(m, _)| *m == take.media) else {
            continue;
        };
        let overlap =
            |l: &crate::dossier::Line| (l.end.min(take.end) - l.start.max(take.start)).max(0.0);
        if let Some(line) = lines
            .iter()
            .filter(|l| overlap(l) > 0.0)
            .max_by(|a, b| overlap(a).total_cmp(&overlap(b)))
        {
            take.seen = Some(Seen {
                camera: line.camera,
                reads: line.reads,
                status: line.take.clone(),
            });
        }
    }
}

/// Les groupes de prises des phrases de `wanted` (média, début, fin en secondes), chaque groupe
/// trié dans l'ordre du tournage, la prise de Bob comprise.
pub fn groups(
    all: &[(String, Vec<Word>)],
    wanted: &[(String, f64, f64)],
    dossiers: &[(String, Vec<crate::dossier::Line>)],
) -> Vec<Vec<Take>> {
    let mut every: Vec<Take> = all
        .iter()
        .flat_map(|(media, words)| {
            sentences(words)
                .into_iter()
                .filter_map(|s| take_of(media, s))
                .collect::<Vec<_>>()
        })
        .collect();
    annotate(&mut every, dossiers);
    let every = every;
    let mut out: Vec<Vec<Take>> = Vec::new();
    for (media, from, to) in wanted {
        let asked = every
            .iter()
            .filter(|t| &t.media == media && t.end > *from && t.start < *to);
        for take in asked {
            if take.tokens.len() < MIN_WORDS || out.iter().any(|g| g.contains(take)) {
                continue;
            }
            let mut group: Vec<Take> = every
                .iter()
                .filter(|t| same_sentence(take, t))
                .cloned()
                .collect();
            if group.len() < 2 {
                continue;
            }
            group.sort_by(|a, b| local_score(b).total_cmp(&local_score(a)));
            group.truncate(MAX_TAKES);
            group.sort_by(|a, b| {
                (&a.media, a.start)
                    .partial_cmp(&(&b.media, b.start))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            out.push(group);
            if out.len() == MAX_GROUPS {
                return out;
            }
        }
    }
    out
}

/// L'indice de la meilleure prise au jugé local.
pub fn best_local(group: &[Take]) -> usize {
    (0..group.len())
        .max_by(|&a, &b| local_score(&group[a]).total_cmp(&local_score(&group[b])))
        .unwrap_or(0)
}

fn flicks(s: f64) -> Flicks {
    Flicks((s * FLICKS_PER_SECOND as f64).round() as i64)
}

/// La bobine de comparaison : une séquence neuve avec chaque prise de chaque groupe bout à bout,
/// et l'instant (secondes de la bobine) où chacune commence.
fn reel(
    host: &dyn AgentHost,
    groups: &[Vec<Take>],
) -> Result<(VideoSource, Vec<Vec<f64>>), String> {
    let project = host.project();
    let fps = project.active().ok_or("no active sequence")?.fps;
    let (width, height) = groups
        .iter()
        .flatten()
        .find_map(|t| {
            project
                .media
                .iter()
                .find(|m| m.id.0 == t.media)
                .and_then(|m| m.info.as_ref())
                .map(|i| (i.width, i.height))
        })
        .filter(|(w, h)| *w > 0 && *h > 0)
        .unwrap_or((1920, 1080));
    let id = SequenceId("takes-reel".into());
    let mut commands = vec![Command::CreateSequence(CreateSequence {
        id: id.clone(),
        name: "takes".into(),
        width: Some(width),
        height: Some(height),
        fps: Some(fps),
    })];
    let mut at = Flicks::ZERO;
    let mut starts = Vec::new();
    for (g, group) in groups.iter().enumerate() {
        let mut row = Vec::new();
        for (k, take) in group.iter().enumerate() {
            let from = (take.start - PAD_S).max(0.0);
            let frames = (((take.end + PAD_S - from) * fps.num as f64) / fps.den as f64)
                .round()
                .max(1.0) as i64;
            let duration = Flicks::from_frame(frames, fps);
            row.push(at.0 as f64 / FLICKS_PER_SECOND as f64);
            commands.push(Command::AddClip(AddClip {
                id: ClipId(format!("takes-{g}-{k}")),
                media: MediaId(take.media.clone()),
                track: TrackId(id.derive("v1").0),
                at,
                source_in: Some(flicks(from)),
                duration: Some(duration),
                mode: Some(EditMode::Insert),
            }));
            at = Flicks(at.0 + duration.0);
        }
        starts.push(row);
    }
    let tx = Transaction {
        label: "takes".into(),
        origin: Origin::Ai,
        commands,
    };
    let reel = apply_transaction(&project, &tx)
        .map_err(|e| e.to_string())?
        .project;
    Ok((
        VideoSource::Render {
            project: Box::new(reel),
            from: Flicks::ZERO,
            to: at,
        },
        starts,
    ))
}

fn ask_prompt(groups: &[Vec<Take>], starts: &[Vec<f64>]) -> String {
    let mut out = String::from(
        "This reel plays several takes of the same sentences, one after the other, from a \
        face-to-camera shoot. For each group, choose the take a professional editor would keep: \
        the sentence said whole and fluently, no stutter, slip, repeated words or restart, \
        natural voice, eyes to the camera, good light and framing. The chosen takes are cut \
        together in group order: between good takes, prefer the one whose tone and energy match \
        the takes chosen around it. Takes (reel seconds):\n",
    );
    for (g, group) in groups.iter().enumerate() {
        out += &format!("Group {g}:\n");
        for (k, take) in group.iter().enumerate() {
            let at = starts[g][k];
            out += &format!(
                "  take {k}: {:.1}-{:.1} s «{}»\n",
                at,
                at + take.end - take.start + 2.0 * PAD_S,
                take.text
            );
        }
    }
    out
}

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {"choices": {"type": "array", "items": {
            "type": "object",
            "properties": {
                "group": {"type": "integer"},
                "take": {"type": "integer"},
                "why": {"type": "string"}
            },
            "required": ["group", "take", "why"],
            "propertyOrdering": ["group", "take", "why"]
        }}},
        "required": ["choices"]
    })
}

/// L'outil : groupes, choix du modèle vidéo (sinon local), et la réponse pour Bob avec les
/// passages à monter.
pub fn run(host: &dyn AgentHost, input: &Value) -> Result<String, String> {
    let project = host.project();
    let fps = project.active().ok_or("no active sequence")?.fps;
    let list = input
        .get("passages")
        .and_then(Value::as_array)
        .filter(|l| !l.is_empty())
        .ok_or("missing non-empty array `passages` of {media, from, to}")?;
    let mut wanted = Vec::new();
    for item in list {
        let media = item
            .get("media")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("passage `{item}` names no `media`"))?;
        let from = crate::assemble::media_seconds(item.get("from").unwrap_or(&Value::Null), fps)?;
        let to = crate::assemble::media_seconds(item.get("to").unwrap_or(&Value::Null), fps)?;
        wanted.push((media.to_string(), from, to));
    }
    let all = transcribed(host);
    if all.is_empty() {
        return Err(format!(
            "{}: no transcribed rush",
            crate::agent::NOT_TRANSCRIBED
        ));
    }
    let Choice { groups, picks, how } = choose(host, &all, &wanted);
    if groups.is_empty() {
        return Ok(
            "Each sentence of these passages was said only once: assemble them as they are.".into(),
        );
    }
    let name_of = |id: &str| {
        project
            .media
            .iter()
            .find(|m| m.id.0 == id)
            .and_then(|m| std::path::Path::new(&m.path).file_name())
            .map_or(id.to_string(), |n| n.to_string_lossy().into_owned())
    };
    let frame = |s: f64| flicks(s).to_frame_nearest(fps);
    let mut out = format!("Best takes ({how}), in the order of your passages:\n");
    let mut passages = Vec::new();
    for (g, (k, why)) in picks.iter().enumerate() {
        let take = &groups[g][*k];
        out += &format!(
            "- «{}» → {} at {} (take {} of {}): {why}\n",
            take.text,
            name_of(&take.media),
            clock(flicks(take.start)),
            k + 1,
            groups[g].len()
        );
        passages
            .push(json!({"media": take.media, "from": frame(take.start), "to": frame(take.end)}));
    }
    out += &format!(
        "Passages for `assemble` (sentences said once stay as you had them): {}",
        Value::Array(passages)
    );
    Ok(out)
}

/// Les mots de chaque média transcrit du projet.
fn transcribed(host: &dyn AgentHost) -> Vec<(String, Vec<Word>)> {
    host.project()
        .media
        .iter()
        .filter_map(|m| Some((m.id.0.clone(), host.transcript(&m.id.0)?.words())))
        .collect()
}

/// Les groupes de prises et la prise retenue dans chacun (indice et raison), et comment.
struct Choice {
    groups: Vec<Vec<Take>>,
    picks: Vec<(usize, String)>,
    how: &'static str,
}

/// Les groupes de prises des phrases voulues et le choix dans chacun : le modèle vidéo s'il
/// répond (deux demandes), sinon le jugé local avec les dossiers déjà faits.
fn choose(
    host: &dyn AgentHost,
    all: &[(String, Vec<Word>)],
    wanted: &[(String, f64, f64)],
) -> Choice {
    // Dossiers déjà faits seulement : aucun visionnage payé ici.
    let dossiers: Vec<(String, Vec<crate::dossier::Line>)> = all
        .iter()
        .filter_map(|(m, _)| Some((m.clone(), crate::dossier::saved(host, m)?.lines)))
        .collect();
    let groups = groups(all, wanted, &dossiers);
    if groups.is_empty() {
        return Choice {
            groups,
            picks: Vec::new(),
            how: "nothing to compare",
        };
    }
    let mut picks: Vec<(usize, String)> = groups
        .iter()
        .map(|g| {
            (
                best_local(g),
                "picked locally: whole, no repeated words, facing the camera when the dossier says so".to_string(),
            )
        })
        .collect();
    let mut how = "local choice (no video model)";
    if let Ok((source, starts)) = reel(host, &groups) {
        let ask = VideoAsk {
            source,
            prompt: ask_prompt(&groups, &starts),
            schema: schema(),
            fps: 2.0,
        };
        // Une seconde demande : un envoi refusé en passant (502 vu le 2026-12-02) faisait choisir à l'aveugle.
        if let Ok(answer) = host.ask_video(&ask).or_else(|_| host.ask_video(&ask)) {
            how = "chosen by the video model, which watched every take";
            for choice in answer.json["choices"].as_array().into_iter().flatten() {
                let (Some(g), Some(k)) = (choice["group"].as_u64(), choice["take"].as_u64()) else {
                    continue;
                };
                let (g, k) = (g as usize, k as usize);
                if g < picks.len() && k < groups[g].len() {
                    picks[g] = (k, choice["why"].as_str().unwrap_or("").to_string());
                }
            }
        }
    }
    Choice { groups, picks, how }
}

/// `assemble` passe ici AVANT de monter (essai 5 du 2026-12-02 : Bob n'appelait pas
/// `compare_takes`) : chaque passage est découpé en ses phrases, et une phrase dite plusieurs
/// fois dans les rushes est remplacée par sa meilleure prise. `None` : rien à changer (aucune
/// phrase redite, passages `exact` de `keep_lines` déjà choisis, pas de transcript). Rend aussi
/// une note pour Bob.
pub fn with_best_takes(host: &dyn AgentHost, input: &Value) -> Option<(Value, String)> {
    let fps = host.project().active()?.fps;
    let default_media = input.get("media").and_then(Value::as_str);
    let list = input.get("passages")?.as_array()?;
    let mut wanted = Vec::new();
    for item in list {
        if item.get("exact").and_then(Value::as_bool) == Some(true) {
            return None;
        }
        let (media, a, b) = match item {
            Value::Array(pair) if pair.len() == 2 => (default_media?, &pair[0], &pair[1]),
            Value::Object(o) => (
                o.get("media").and_then(Value::as_str).or(default_media)?,
                o.get("from")?,
                o.get("to")?,
            ),
            _ => return None,
        };
        let from = crate::assemble::media_seconds(a, fps).ok()?;
        let to = crate::assemble::media_seconds(b, fps).ok()?;
        wanted.push((media.to_string(), from, to));
    }
    let all = transcribed(host);
    let Choice { groups, picks, how } = choose(host, &all, &wanted);
    if groups.is_empty() {
        return None;
    }
    let frame = |s: f64| flicks(s).to_frame_nearest(fps);
    let mut passages: Vec<Value> = Vec::new();
    let mut replaced = 0;
    for (media, from, to) in &wanted {
        let Some((_, words)) = all.iter().find(|(m, _)| m == media) else {
            passages.push(json!({"media": media, "from": frame(*from), "to": frame(*to)}));
            continue;
        };
        let said: Vec<&[Word]> = sentences(words)
            .into_iter()
            .filter(|s| s.last().is_some_and(|w| w.end > *from) && s[0].start < *to)
            .collect();
        if said.is_empty() {
            passages.push(json!({"media": media, "from": frame(*from), "to": frame(*to)}));
            continue;
        }
        for sentence in said {
            let (start, end) = (sentence[0].start, sentence[sentence.len() - 1].end);
            let chosen = groups.iter().zip(&picks).find_map(|(group, (k, _))| {
                group
                    .iter()
                    .any(|t| &t.media == media && (t.start - start).abs() < 0.01)
                    .then(|| &group[*k])
            });
            let next = match chosen {
                Some(take) => {
                    if take.media != *media || (take.start - start).abs() >= 0.01 {
                        replaced += 1;
                    }
                    json!({"media": take.media, "from": frame(take.start), "to": frame(take.end)})
                }
                None => json!({"media": media, "from": frame(start), "to": frame(end)}),
            };
            // Une phrase dite dans plusieurs passages de Bob : une seule fois, où qu'elle revienne
            // (essai 7 du 2026-12-03 : 28 passages dont 14 en double).
            if !passages.contains(&next) {
                passages.push(next);
            }
        }
    }
    if replaced == 0 {
        return None;
    }
    let mut out = input.clone();
    out["passages"] = Value::Array(passages);
    Some((
        out,
        format!("{replaced} sentence(s) swapped for a better take of the same words ({how})."),
    ))
}

/// Les passages d'`assemble` sans les phrases que le dossier (déjà fait, rien de payé ici) marque
/// ratées ou hors texte (essai 11 du 2026-12-03 : « Noooon ! », « Fuck ! » montés dans une promo).
/// `None` : rien à retirer (pas de dossier, passages `exact` de `keep_lines`).
pub fn without_failed_lines(host: &dyn AgentHost, input: &Value) -> Option<(Value, String)> {
    if input.get("keep_failed").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let fps = host.project().active()?.fps;
    let default_media = input.get("media").and_then(Value::as_str);
    let list = input.get("passages")?.as_array()?;
    let frame = |s: f64| flicks(s).to_frame_nearest(fps);
    let mut passages: Vec<Value> = Vec::new();
    let mut dropped: Vec<String> = Vec::new();
    for item in list {
        if item.get("exact").and_then(Value::as_bool) == Some(true) {
            return None;
        }
        let (media, a, b) = match item {
            Value::Array(pair) if pair.len() == 2 => (default_media?, &pair[0], &pair[1]),
            Value::Object(o) => (
                o.get("media").and_then(Value::as_str).or(default_media)?,
                o.get("from")?,
                o.get("to")?,
            ),
            _ => return None,
        };
        let from = crate::assemble::media_seconds(a, fps).ok()?;
        let to = crate::assemble::media_seconds(b, fps).ok()?;
        let mut failed: Vec<&crate::dossier::Line> = Vec::new();
        let dossier = crate::dossier::saved(host, media);
        if let Some(d) = &dossier {
            failed = d
                .lines
                .iter()
                .filter(|l| l.proven && matches!(l.take.as_str(), "failed" | "off_script"))
                .filter(|l| l.end > from && l.start < to)
                .collect();
            failed.sort_by(|x, y| x.start.total_cmp(&y.start));
        }
        let mut start = from;
        for line in failed {
            if line.start - start >= 0.3 {
                passages
                    .push(json!({"media": media, "from": frame(start), "to": frame(line.start)}));
            }
            dropped.push(format!("«{}»", line.text));
            start = start.max(line.end);
        }
        if to - start >= 0.3 {
            passages.push(json!({"media": media, "from": frame(start), "to": frame(to)}));
        }
    }
    if dropped.is_empty() || passages.is_empty() {
        return None;
    }
    let mut out = input.clone();
    out["passages"] = Value::Array(passages);
    Some((
        out,
        format!(
            "Left out what the dossier marks failed or off-script: {}.",
            dropped.join(", ")
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str, at: f64) -> Vec<Word> {
        text.split(' ')
            .enumerate()
            .map(|(i, w)| Word {
                text: format!(" {w}"),
                start: at + i as f64 * 0.4,
                end: at + i as f64 * 0.4 + 0.3,
                probability: 0.9,
            })
            .collect()
    }

    #[test]
    fn the_takes_of_a_sentence_are_found_across_rushes_and_the_fluent_one_wins_locally() {
        let mut c7 = said(
            "Un vrai courtier augmenté, avec un vrai courtier augmenté derrière.",
            10.0,
        );
        c7.extend(said("Et ça n'a rien à voir avec la suite du texte.", 30.0));
        let c8 = said("Un vrai courtier augmenté derrière.", 5.0);
        let all = vec![("c7".to_string(), c7), ("c8".to_string(), c8)];
        let groups = groups(&all, &[("c7".into(), 9.0, 40.0)], &[]);
        // Une seule phrase a d'autres prises ; celle dite une fois n'est pas un groupe.
        assert_eq!(groups.len(), 1, "{groups:?}");
        assert_eq!(groups[0].len(), 2);
        let best = &groups[0][best_local(&groups[0])];
        assert_eq!(best.media, "c8");
        assert!(groups[0].iter().any(|t| t.stutter));
    }

    #[test]
    fn a_take_read_from_a_screen_loses_to_one_said_to_the_camera() {
        let line = |media: &str, start: f64, camera: f32, reads: bool| crate::dossier::Line {
            id: format!("{media}#0"),
            media: media.into(),
            start,
            end: start + 3.0,
            text: String::new(),
            camera,
            reads,
            voice: "normal".into(),
            take: "final".into(),
            why: String::new(),
            proven: true,
        };
        // Même phrase, entière et fluide les deux fois ; la plus tardive lit son écran.
        let all = vec![
            (
                "c8".to_string(),
                said("Alors Wesur c'est quoi au juste ?", 10.0),
            ),
            (
                "c7".to_string(),
                said("Alors Wesur c'est quoi au juste ?", 50.0),
            ),
        ];
        let dossiers = vec![
            ("c8".to_string(), vec![line("c8", 10.0, 0.9, false)]),
            ("c7".to_string(), vec![line("c7", 50.0, 0.1, true)]),
        ];
        let groups = groups(&all, &[("c7".into(), 49.0, 60.0)], &dossiers);
        assert_eq!(groups.len(), 1, "{groups:?}");
        assert_eq!(groups[0][best_local(&groups[0])].media, "c8");
        // Sans dossier, la plus tardive gagne à égalité.
        let blind = super::groups(&all, &[("c7".into(), 49.0, 60.0)], &[]);
        assert_eq!(blind[0][best_local(&blind[0])].media, "c7");
    }

    #[test]
    fn a_word_or_a_group_said_twice_is_a_stutter_but_a_clean_sentence_is_not() {
        let tokens = |t: &str| t.split(' ').map(str::to_string).collect::<Vec<_>>();
        assert!(stutters(&tokens("c'est c'est un comparateur")));
        assert!(stutters(&tokens(
            "un vrai courtier avec un vrai courtier derrière"
        )));
        assert!(!stutters(&tokens("ce qu'on veut c'est être là pour toi")));
    }
}
