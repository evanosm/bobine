//! Banc en duel (`bench/duel/`) : Bob v2 (`editor_ai::agent::run`, comme dans l'app) contre
//! Atelier (`editor_atelier::run`, l'agent à étages du document d'architecture) sur les MÊMES
//! scénarios. Même projet de départ, même hôte, même perception partagée (dossiers du modèle
//! vidéo faits une fois avant les deux), même export réduit de l'app, même juge Gemini qui ne
//! sait pas qui a monté ; puis un duel à l'aveugle, les deux vidéos montrées dans un ordre tiré
//! au sort. Seule la note du juge vidéo compte (décision du 2026-12-02).
//!
//! ```sh
//! bench/duel/prepare.sh                     # médias dans bench/duel/media (hors git)
//! cargo test --release -p bobine --test duel duel_media_are_ready -- --ignored --nocapture  # gratuit
//! ANTHROPIC_API_KEY=… just bench-duel       # payant
//! # DUEL_ONLY=id1,id2  DUEL_AGENTS=bob,atelier  DUEL_MAX_USD=6 (Claude, par répétition)  DUEL_VIDEO_MAX_USD=1.5
//! # (modèle vidéo des agents)  DUEL_DOSSIER_MAX_USD=4 (dossiers partagés, faits une fois)
//! # DUEL_JUDGE_MAX_USD=1.5  DUEL_JUDGE_RUNS=1  DUEL_VIDEO=0 (local seul)
//! # DUEL_ROUNDS=2 (retouches d'Atelier)  DUEL_REPEATS=3 (plafonds par défaut multipliés)
//! # BOBINE_LIVE_MODEL=claude-sonnet-5-5
//! DUEL_REF_PROJECT=<projet monté à la main> cargo test -p bobine --test duel duel_reference -- --ignored --nocapture
//! ```
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod host;
mod judge;
mod preview;
mod reference;
mod scenario;
mod stock;

use editor_ai::agent::{self, AgentHost, AgentRequest, ValidProposal};
use editor_ai::llm::{
    self, HttpRequest, HttpTransport, LlmConfig, LlmError, ProviderKind, Transport, Usage,
};
use editor_core::apply_transaction;
use editor_core::model::{Project, Sequence};
use host::{BenchHost, BenchMedia};
use judge::{Judge, Preference, Verdict};
use scenario::{Bench, Scenario, flicks_to_seconds, repo};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

/// Coût prévu d'un scénario par agent (mesuré pour Bob : ~0,70 $ depuis des rushes).
const BOB_USD: f64 = 0.7;
const ATELIER_USD: f64 = 0.5;

fn env_f64(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn env_list(name: &str) -> Vec<String> {
    std::env::var(name)
        .map(|v| {
            v.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Coût en dollars au barème de `llm.rs` (millièmes de crédit : assez fin pour un appel).
fn usd(model: &str, usage: Usage) -> f64 {
    llm::estimate_credits(ProviderKind::Anthropic, model, usage, 1_000_000)
        .map_or(0.0, |c| f64::from(c) * 10.0 / 1_000_000.0)
}

/// Transport plafonné : aucun appel ne part une fois le plafond atteint.
struct BudgetTransport {
    inner: HttpTransport,
    model: String,
    cap: f64,
    spent: Cell<f64>,
    calls: Cell<u32>,
}

impl Transport for BudgetTransport {
    fn send(&self, request: &HttpRequest) -> Result<Value, LlmError> {
        if self.spent.get() >= self.cap {
            return Err(LlmError::Network(format!(
                "plafond du banc atteint ({:.2} $)",
                self.cap
            )));
        }
        self.calls.set(self.calls.get() + 1);
        let body = self.inner.send(request)?;
        if let Ok(reply) = llm::parse_response(ProviderKind::Anthropic, &body) {
            self.spent
                .set(self.spent.get() + usd(&self.model, reply.usage));
        }
        Ok(body)
    }
}

/// Les deux concurrents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Agent {
    Bob,
    Atelier,
}

impl Agent {
    fn name(self) -> &'static str {
        match self {
            Agent::Bob => "bob",
            Agent::Atelier => "atelier",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Agent::Bob => "Bob v2",
            Agent::Atelier => "Atelier",
        }
    }
}

/// Ce qu'un agent a rendu sur un scénario.
struct Run {
    agent: Agent,
    message: String,
    proposal: Option<String>,
    calls: u32,
    usd: f64,
    video_usd: f64,
    seconds: f64,
    error: Option<String>,
    /// Aperçu (nom de fichier dans `bench/duel/out/`) ou pourquoi il manque.
    video: Option<Result<String, String>>,
    preview_seconds: f64,
    judge: Option<Result<Verdict, String>>,
    /// Étapes (Bob : outils ; Atelier : étages, puis sa trace en JSON à côté).
    steps: Vec<String>,
    /// Proximité avec le montage de référence du scénario (s'il en a un).
    closeness: Option<reference::Closeness>,
}

impl Run {
    fn note(&self) -> Option<u32> {
        self.judge.as_ref()?.as_ref().ok().map(|v| v.total)
    }
}

/// Un scénario joué par les deux agents, et le duel.
struct Match {
    /// Répétition (1, 2, 3…) : un même scénario rejoué pour voir la dispersion.
    rep: usize,
    id: String,
    prompt: String,
    runs: Vec<Run>,
    /// Gagnant (`bob`, `atelier`, `égalité`), écart et raison, ou pourquoi il n'y a pas eu de duel.
    duel: Option<Result<(String, Preference), String>>,
}

fn shell(program: &str, args: &[&str]) -> String {
    std::process::Command::new(program)
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Médias de ces scénarios, sondés et chargés une fois.
fn load_media(bench: &Bench, scenarios: &[&Scenario]) -> BTreeMap<String, BenchMedia> {
    let mut out = BTreeMap::new();
    for s in scenarios {
        let ids = s
            .project
            .timeline
            .iter()
            .map(|p| &p.media)
            .chain(s.project.bin.iter());
        for id in ids {
            if out.contains_key(id) {
                continue;
            }
            let file = &bench.media[id];
            let path = scenario::media_root().join(&file.path);
            let info = scenario::probe(&path)
                .unwrap_or_else(|e| panic!("{id} ({path:?}) : {e} ; lancer bench/duel/prepare.sh"));
            out.insert(id.clone(), BenchMedia::load(file, info).unwrap());
        }
    }
    out
}

fn words_of(
    media: &BTreeMap<String, BenchMedia>,
    id: &str,
) -> Option<Vec<editor_ai::transcript::Word>> {
    media.get(id)?.transcript.as_ref().map(|t| t.words())
}

/// Séquences jugées : celles que la proposition crée, sinon la séquence active.
fn targets<'a>(before: &Project, after: &'a Project) -> Vec<&'a Sequence> {
    let created: Vec<&Sequence> = after
        .sequences
        .iter()
        .filter(|s| !before.sequences.iter().any(|b| b.id == s.id))
        .collect();
    if created.is_empty() {
        after.active().into_iter().collect()
    } else {
        created
    }
}

fn judge_runs() -> usize {
    env_f64("DUEL_JUDGE_RUNS", 1.0).max(1.0) as usize
}

/// Sommaire des médias transcrits qui n'en ont pas (fait une fois par le modèle du banc, comme
/// l'app après la transcription, gardé à côté du média) : la même perception pour les deux.
fn make_outlines(
    bench: &Bench,
    media: &mut BTreeMap<String, BenchMedia>,
    config: &LlmConfig,
    transport: &dyn Transport,
) {
    for (id, m) in media.iter_mut() {
        let (Some(transcript), None, Some(rel)) =
            (&m.transcript, &m.outline, bench.media[id].outline.as_ref())
        else {
            continue;
        };
        let path = scenario::media_root().join(rel);
        if path.exists() {
            continue;
        }
        println!("_sommaire de {id} (une fois)…_");
        match editor_ai::outline::generate(config, transport, transcript, m.signals().as_ref()) {
            Ok((mut outline, _)) => {
                if let Ok(json) = serde_json::to_string(&outline) {
                    let _ = std::fs::write(&path, json);
                }
                editor_ai::outline::anchor(&mut outline, transcript);
                m.outline = Some(outline);
            }
            Err(e) => println!("   sommaire de {id} en échec : {e}"),
        }
    }
}

/// Le résultat d'un agent : aperçu exporté, puis la note du juge (qui ne sait pas qui a monté).
#[allow(clippy::too_many_arguments)]
fn judge_run(
    s: &Scenario,
    expect: &scenario::Expect,
    before: &Project,
    proposal: Option<&ValidProposal>,
    gemini: Option<&Judge>,
    out: &Path,
    name: &str,
    run: &mut Run,
) {
    let Some(after) = proposal
        .and_then(|p| apply_transaction(before, &p.transaction).ok())
        .map(|r| r.project)
    else {
        return;
    };
    if let Some(p) = proposal
        && let Ok(json) = serde_json::to_string_pretty(&p.transaction)
    {
        let _ = std::fs::write(out.join(format!("{name}.json")), json);
    }
    let file = format!("{name}.mp4");
    match preview::make(&after, &targets(before, &after), &out.join(&file)) {
        Ok(p) => {
            run.video = Some(Ok(file));
            run.preview_seconds = p.seconds;
            if let Some(g) = gemini {
                let source = before.active().map_or((0, 0), |q| (q.width, q.height));
                let mut brief = judge::Brief::of(expect, source);
                brief.rushes = s.rushes.clone();
                let text = judge::instructions(&s.prompt, &s.skills, &brief, &p);
                run.judge = Some(match std::fs::read(&p.path) {
                    Ok(bytes) => g.judge_median(
                        &HttpTransport::new(Duration::from_secs(180)),
                        &bytes,
                        &text,
                        p.seconds,
                        judge_runs(),
                    ),
                    Err(e) => Err(e.to_string()),
                });
            }
        }
        Err(e) => run.video = Some(Err(e)),
    }
}

#[allow(clippy::too_many_arguments)]
fn play(
    agent: Agent,
    s: &Scenario,
    media: &BTreeMap<String, BenchMedia>,
    before: &Project,
    config: &LlmConfig,
    transport: &BudgetTransport,
    video: Option<&Judge>,
    gemini: Option<&Judge>,
    out: &Path,
    stem: &str,
) -> Run {
    let mut host = BenchHost::new(before.clone(), media, s.project.transcribed);
    host.video = video;
    let skills: Vec<agent::SkillPrompt> = s
        .skills
        .iter()
        .map(|id| scenario::skill(id).unwrap())
        .collect();
    let (spent, calls) = (transport.spent.get(), transport.calls.get());
    let video_spent = video.map_or(0.0, |v| v.spent.get());
    let started = Instant::now();
    let mut steps: Vec<String> = Vec::new();
    let name = format!("{stem}-{}-{}", s.id, agent.name());
    let (message, proposal, error) = match agent {
        Agent::Bob => {
            // Comme l'app (`crates/app/src/agent.rs`, `agent_request`).
            let request = AgentRequest {
                prompt: s.prompt.clone(),
                language: "fr".into(),
                max_context_clips: 200,
                id_prefix: "ai-bench".into(),
                skills,
                watch: false,
                self_review: true,
                ..AgentRequest::default()
            };
            match agent::run(
                config,
                &request,
                &host,
                transport,
                &mut |_, _| {},
                &mut |p| {
                    if let agent::AgentProgress::Step { tool, .. } = p {
                        steps.push(tool);
                    }
                },
                &|| false,
            ) {
                Ok(o) => (o.message, o.proposal, None),
                Err(e) => (String::new(), None, Some(e.to_string())),
            }
        }
        Agent::Atelier => {
            let request = editor_atelier::Request {
                prompt: s.prompt.clone(),
                skills,
                id_prefix: "ai-bench".into(),
                watch: video.is_some(),
                max_rounds: env_f64("DUEL_ROUNDS", 2.0) as u32,
            };
            match editor_atelier::run(config, &request, &host, transport, &mut |stage| {
                steps.push(stage.to_string())
            }) {
                Ok(o) => {
                    let _ = std::fs::write(
                        out.join(format!("{name}.trace.json")),
                        serde_json::to_string_pretty(&o.trace()).unwrap_or_default(),
                    );
                    (o.message, o.proposal, None)
                }
                Err(e) => (String::new(), None, Some(e)),
            }
        }
    };
    let mut run = Run {
        agent,
        message,
        proposal: proposal.as_ref().map(|p| {
            format!(
                "« {} » : {} commandes",
                p.transaction.label,
                p.transaction.commands.len()
            )
        }),
        calls: transport.calls.get() - calls,
        usd: transport.spent.get() - spent,
        video_usd: video.map_or(0.0, |v| v.spent.get()) - video_spent,
        seconds: started.elapsed().as_secs_f64(),
        error,
        video: None,
        preview_seconds: 0.0,
        closeness: None,
        judge: None,
        steps,
    };
    if !s.reference.is_empty()
        && let Some(p) = &proposal
        && let Ok(applied) = apply_transaction(before, &p.transaction)
    {
        let made = targets(before, &applied.project);
        let fps = made
            .first()
            .map_or(25.0, |q| q.fps.num as f64 / q.fps.den as f64);
        let kept: Vec<reference::Passage> =
            made.iter().flat_map(|q| reference::passages(q)).collect();
        run.closeness = Some(reference::compare(&kept, &s.reference, fps));
    }
    let speech = s
        .project
        .timeline
        .iter()
        .any(|p| words_of(media, &p.media).is_some());
    let expect = s.expect.with_defaults(&s.prompt, &s.skills, speech);
    judge_run(
        s,
        &expect,
        before,
        proposal.as_ref(),
        gemini,
        out,
        &name,
        &mut run,
    );
    run
}

/// Ordre montré au juge dans le duel : tiré du nom du scénario et de l'heure (pas toujours Bob
/// en premier, jamais le même biais de position d'un banc à l'autre).
fn bob_first(id: &str, stem: &str) -> bool {
    let mut h: u64 = 1469598103934665603;
    for b in id.bytes().chain(stem.bytes()) {
        h = (h ^ u64::from(b)).wrapping_mul(1099511628211);
    }
    h.is_multiple_of(2)
}

fn duel(
    s: &Scenario,
    runs: &[Run],
    gemini: &Judge,
    out: &Path,
    stem: &str,
    source: (u32, u32),
) -> Option<Result<(String, Preference), String>> {
    let file = |a: Agent| {
        runs.iter()
            .find(|r| r.agent == a)
            .and_then(|r| r.video.as_ref()?.as_ref().ok().cloned())
    };
    let (Some(bob), Some(atelier)) = (file(Agent::Bob), file(Agent::Atelier)) else {
        return None;
    };
    let speech = s.project.transcribed;
    let expect = s.expect.with_defaults(&s.prompt, &s.skills, speech);
    let mut brief = judge::Brief::of(&expect, source);
    brief.rushes = s.rushes.clone();
    let first = bob_first(&s.id, stem);
    let (a, b) = if first {
        (&bob, &atelier)
    } else {
        (&atelier, &bob)
    };
    let read = |f: &String| std::fs::read(out.join(f)).map_err(|e| e.to_string());
    let seconds: f64 = runs.iter().map(|r| r.preview_seconds).fold(0.0, f64::max);
    Some(read(a).and_then(|va| {
        let vb = read(b)?;
        let p = gemini.prefer(
            &HttpTransport::new(Duration::from_secs(240)),
            &va,
            &vb,
            &judge::prefer_instructions(&s.prompt, &s.skills, &brief),
            seconds,
        )?;
        let winner = match (p.choice.as_str(), first) {
            ("tie", _) => "égalité",
            ("A", true) | ("B", false) => "bob",
            _ => "atelier",
        };
        Ok((winner.to_string(), p))
    }))
}

fn cell(run: Option<&Run>) -> String {
    match run {
        None => "-".into(),
        Some(r) => match (&r.judge, &r.error) {
            (Some(Ok(v)), _) => v.total.to_string(),
            (Some(Err(_)), _) => "juge en échec".into(),
            (None, Some(_)) => "erreur".into(),
            (None, None) if r.video.is_none() => "sans montage".into(),
            (None, None) => "non jugé".into(),
        },
    }
}

fn mean(matches: &[Match], agent: Agent) -> Option<(f64, usize)> {
    let notes: Vec<u32> = matches
        .iter()
        .flat_map(|m| m.runs.iter())
        .filter(|r| r.agent == agent)
        .filter_map(Run::note)
        .collect();
    (!notes.is_empty()).then(|| {
        (
            notes.iter().map(|n| f64::from(*n)).sum::<f64>() / notes.len() as f64,
            notes.len(),
        )
    })
}

/// Nom d'une partie dans le rapport : `wesur-pub` ou `wesur-pub #2`.
fn label(m: &Match, matches: &[Match]) -> String {
    if matches.iter().any(|x| x.rep > 1) {
        format!("{} #{}", m.id, m.rep)
    } else {
        m.id.clone()
    }
}

/// Proximité avec la référence en clair : « 72 % / 6 img ».
fn closeness(r: Option<&Run>) -> String {
    match r.and_then(|r| r.closeness) {
        Some(c) => format!(
            "{:.0} % / {}",
            c.overlap * 100.0,
            c.cut_frames.map_or("-".into(), |f| format!("{f:.0} img"))
        ),
        None => "-".into(),
    }
}

/// Dispersion des notes d'un agent sur un scénario : « 58 (52-61) ».
fn spread(matches: &[&Match], agent: Agent) -> String {
    let mut notes: Vec<u32> = matches
        .iter()
        .flat_map(|m| m.runs.iter())
        .filter(|r| r.agent == agent)
        .filter_map(Run::note)
        .collect();
    notes.sort_unstable();
    match (notes.first(), notes.last()) {
        (Some(lo), Some(hi)) => format!("{} ({lo}-{hi})", notes[notes.len() / 2]),
        _ => "-".into(),
    }
}

fn report(model: &str, date: &str, commit: &str, matches: &[Match]) -> String {
    let refs = matches
        .iter()
        .any(|m| m.runs.iter().any(|r| r.closeness.is_some()));
    let mut md = format!(
        "# Banc en duel du {date} ({commit}, {model})\n\nNote du juge vidéo sur 100 (il ne sait pas qui a monté), puis le duel à l'aveugle.{}\n\n\
        | Scénario | Bob v2 | Atelier | Duel | Coût Bob | Coût Atelier |{}\n|---|---:|---:|---|---:|---:|{}\n",
        if refs {
            " Réf. : recouvrement des sélections avec le montage fait à la main / écart médian des coupes."
        } else {
            ""
        },
        if refs {
            " Réf. Bob | Réf. Atelier |"
        } else {
            ""
        },
        if refs { "---:|---:|" } else { "" },
    );
    for m in matches {
        let run = |a: Agent| m.runs.iter().find(|r| r.agent == a);
        let cost = |r: Option<&Run>| {
            r.map_or("-".to_string(), |r| format!("{:.2} $", r.usd + r.video_usd))
        };
        let duel = match &m.duel {
            Some(Ok((w, p))) => format!("{w} ({}/10)", p.gap),
            Some(Err(_)) => "échec".into(),
            None => "-".into(),
        };
        let _ = write!(
            md,
            "| {} | {} | {} | {duel} | {} | {} |",
            label(m, matches),
            cell(run(Agent::Bob)),
            cell(run(Agent::Atelier)),
            cost(run(Agent::Bob)),
            cost(run(Agent::Atelier)),
        );
        if refs {
            let _ = write!(
                md,
                " {} | {} |",
                closeness(run(Agent::Bob)),
                closeness(run(Agent::Atelier))
            );
        }
        md.push('\n');
    }
    for a in [Agent::Bob, Agent::Atelier] {
        if let Some((n, k)) = mean(matches, a) {
            let _ = write!(md, "\n{} : {n:.0}/100 en moyenne sur {k}.", a.title());
        }
    }
    md.push('\n');
    if matches.iter().any(|m| m.rep > 1) {
        md += "\n## Dispersion par scénario\n\nMédiane (plus basse-plus haute) des notes, et duels gagnés.\n\n\
            | Scénario | Bob v2 | Atelier | Duels B-A-= |\n|---|---:|---:|---|\n";
        let mut ids: Vec<&str> = matches.iter().map(|m| m.id.as_str()).collect();
        ids.dedup();
        for id in ids {
            let of: Vec<&Match> = matches.iter().filter(|m| m.id == id).collect();
            let wins = |w: &str| {
                of.iter()
                    .filter(|m| matches!(&m.duel, Some(Ok((x, _))) if x == w))
                    .count()
            };
            let _ = writeln!(
                md,
                "| {id} | {} | {} | {}-{}-{} |",
                spread(&of, Agent::Bob),
                spread(&of, Agent::Atelier),
                wins("bob"),
                wins("atelier"),
                wins("égalité")
            );
        }
    }
    for m in matches {
        let _ = write!(md, "\n## {}\n\n« {} »\n", label(m, matches), m.prompt);
        if let Some(Ok((w, p))) = &m.duel {
            let _ = write!(md, "\nDuel : **{w}**, écart {}/10. {}\n", p.gap, p.why);
        } else if let Some(Err(e)) = &m.duel {
            let _ = write!(md, "\nDuel en échec : {e}\n");
        }
        for r in &m.runs {
            let _ = write!(
                md,
                "\n### {}\n\n- Note du juge : {}\n- {} appels, {:.3} $ + {:.3} $ de modèle vidéo, {:.0} s\n- Proposition : {}\n- Étapes : {}\n",
                r.agent.title(),
                cell(Some(r)),
                r.calls,
                r.usd,
                r.video_usd,
                r.seconds,
                r.proposal.as_deref().unwrap_or("aucune"),
                r.steps.join(", ")
            );
            if let Some(e) = &r.error {
                let _ = writeln!(md, "- Erreur : {e}");
            }
            if let Some(Ok(v)) = &r.video {
                let _ = writeln!(md, "- Aperçu : `bench/duel/out/{v}`");
            }
            if r.closeness.is_some() {
                let _ = writeln!(
                    md,
                    "- Référence (recouvrement / écart des coupes) : {}",
                    closeness(Some(r))
                );
            }
            match &r.judge {
                Some(Ok(v)) => {
                    let scores: Vec<String> =
                        v.scores.iter().map(|(k, n)| format!("{k} {n}")).collect();
                    let _ = writeln!(md, "- Grille : {}", scores.join(", "));
                    for p in &v.problems {
                        let _ = writeln!(md, "- Problème à {:.1} s : {}", p.at_s, p.text);
                    }
                }
                Some(Err(e)) => {
                    let _ = writeln!(md, "- Juge en échec : {e}");
                }
                None => {}
            }
            let _ = write!(md, "\nRéponse :\n\n> {}\n", r.message.replace('\n', "\n> "));
        }
    }
    md
}

fn summary_json(model: &str, date: &str, commit: &str, matches: &[Match]) -> Value {
    json!({
        "date": date, "commit": commit, "model": model,
        "scenarios": matches.iter().map(|m| json!({
            "id": m.id,
            "rep": m.rep,
            "duel": m.duel.as_ref().and_then(|d| d.as_ref().ok()).map(|(w, p)| json!({"winner": w, "gap": p.gap, "why": p.why})),
            "runs": m.runs.iter().map(|r| json!({
                "agent": r.agent.name(),
                "judge": r.note(),
                "usd": r.usd, "video_usd": r.video_usd, "calls": r.calls, "seconds": r.seconds,
                "error": r.error,
                "reference": r.closeness.map(|c| json!({"overlap": c.overlap, "cut_frames": c.cut_frames})),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

/// Dossiers du modèle vidéo des médias des scénarios, faits UNE fois avant les deux agents (la
/// même perception pour Bob et pour Atelier ; un dossier déjà gardé ne coûte rien).
fn shared_dossiers(
    chosen: &[&Scenario],
    media: &BTreeMap<String, BenchMedia>,
    video: &Judge,
) -> f64 {
    let before = video.spent.get();
    for s in chosen {
        let infos: BTreeMap<String, _> = media
            .iter()
            .map(|(id, m)| (id.clone(), (m.path.clone(), m.info.clone())))
            .collect();
        let project = scenario::build_project(&s.project, &infos, &|m| words_of(media, m)).unwrap();
        let mut host = BenchHost::new(project, media, s.project.transcribed);
        host.video = Some(video);
        for p in &s.project.timeline {
            if editor_ai::dossier::saved(&host, &p.media).is_none() {
                println!("_dossier de {} (une fois)…_", p.media);
                if let Err(e) = editor_ai::dossier::get_or_make(&host, &p.media) {
                    println!("   dossier de {} en échec : {e}", p.media);
                }
            }
        }
    }
    video.spent.get() - before
}

#[test]
#[ignore = "payant : appelle Anthropic (ANTHROPIC_API_KEY) et Gemini"]
fn duel_bench() {
    let key = std::env::var("ANTHROPIC_API_KEY").expect("ANTHROPIC_API_KEY");
    let model =
        std::env::var("BOBINE_LIVE_MODEL").unwrap_or_else(|_| "claude-sonnet-5-5".to_string());
    let repeats = env_f64("DUEL_REPEATS", 3.0).max(1.0) as usize;
    let cap = env_f64("DUEL_MAX_USD", 6.0 * repeats as f64);
    let only = env_list("DUEL_ONLY");
    let mut agents: Vec<Agent> = env_list("DUEL_AGENTS")
        .iter()
        .filter_map(|a| match a.as_str() {
            "bob" => Some(Agent::Bob),
            "atelier" => Some(Agent::Atelier),
            _ => None,
        })
        .collect();
    if agents.is_empty() {
        agents = vec![Agent::Bob, Agent::Atelier];
    }
    let gemini_key = judge::key();
    let models = std::env::var("DUEL_JUDGE_MODEL").unwrap_or_else(|_| judge::DEFAULT_MODELS.into());
    let gemini = gemini_key.clone().map(|k| {
        Judge::new(
            k,
            &models,
            env_f64("DUEL_JUDGE_MAX_USD", 1.5 * repeats as f64),
        )
    });
    // Le modèle vidéo des AGENTS a son propre compte et son plafond (jamais celui du juge).
    let video = gemini_key
        .filter(|_| std::env::var("DUEL_VIDEO").as_deref() != Ok("0"))
        .map(|k| {
            Judge::new(
                k,
                &models,
                env_f64("DUEL_VIDEO_MAX_USD", 1.5 * repeats as f64),
            )
        });
    let bench = scenario::load();
    let chosen: Vec<&Scenario> = bench
        .scenarios
        .iter()
        .filter(|s| only.is_empty() || only.contains(&s.id))
        .collect();
    assert!(!chosen.is_empty(), "aucun scénario pour {only:?}");
    let estimate: f64 = (chosen.len() * repeats) as f64
        * agents
            .iter()
            .map(|a| {
                if *a == Agent::Bob {
                    BOB_USD
                } else {
                    ATELIER_USD
                }
            })
            .sum::<f64>();
    println!(
        "\nBanc en duel : {} scénario(s) × {repeats} répétition(s) × {:?}, {model}, Claude estimé {estimate:.2} $ (plafond {cap:.2} $), {}\n",
        chosen.len(),
        agents.iter().map(|a| a.name()).collect::<Vec<_>>(),
        gemini
            .as_ref()
            .map_or("SANS juge (pas de clé Gemini)".to_string(), |g| format!(
                "juge {} plafonné à {:.2} $",
                g.models.first().map_or("", String::as_str),
                g.cap
            ))
    );
    let mut media = load_media(&bench, &chosen);
    let config = LlmConfig {
        provider: ProviderKind::Anthropic,
        model: model.clone(),
        base_url: String::new(),
        api_key: Some(key),
        demand_id: None,
    };
    let transport = BudgetTransport {
        inner: HttpTransport::new(Duration::from_secs(300)),
        model: model.clone(),
        cap,
        spent: Cell::new(0.0),
        calls: Cell::new(0),
    };
    make_outlines(&bench, &mut media, &config, &transport);
    // Les dossiers partagés ont leur propre plafond : sinon un long rush vide celui des agents
    // avant le premier scénario, et aucun ne voit plus rien.
    let shared = video.as_ref().map_or(0.0, |v| {
        let dossiers = Judge::new(v.key.clone(), &models, env_f64("DUEL_DOSSIER_MAX_USD", 4.0));
        shared_dossiers(&chosen, &media, &dossiers)
    });
    let date = shell("date", &["+%Y-%m-%d"]);
    let commit = shell("git", &["rev-parse", "--short", "HEAD"]);
    let out = repo().join("bench/duel/out");
    std::fs::create_dir_all(&out).unwrap();
    let stem = format!("{date}-{}-{commit}", shell("date", &["+%H%M%S"]));
    let mut matches: Vec<Match> = Vec::new();
    for s in &chosen {
        println!("## {} : {}", s.id, s.prompt);
        let infos: BTreeMap<String, _> = media
            .iter()
            .map(|(id, m)| (id.clone(), (m.path.clone(), m.info.clone())))
            .collect();
        let before = scenario::build_project(&s.project, &infos, &|m| words_of(&media, m)).unwrap();
        for rep in 1..=repeats {
            // Chaque répétition a ses fichiers et son ordre au duel (tiré du nom).
            let stem = if repeats > 1 {
                format!("{stem}-r{rep}")
            } else {
                stem.clone()
            };
            if repeats > 1 {
                println!("   répétition {rep}/{repeats}");
            }
            let mut runs = Vec::new();
            for a in &agents {
                let r = play(
                    *a,
                    s,
                    &media,
                    &before,
                    &config,
                    &transport,
                    video.as_ref(),
                    gemini.as_ref(),
                    &out,
                    &stem,
                );
                println!(
                    "   {} : juge {}, {} appels, {:.3} $ (+ {:.3} $ vidéo), {:.0} s{}",
                    a.title(),
                    cell(Some(&r)),
                    r.calls,
                    r.usd,
                    r.video_usd,
                    r.seconds,
                    r.error
                        .as_ref()
                        .map_or(String::new(), |e| format!(", erreur : {e}"))
                );
                runs.push(r);
            }
            let source = before.active().map_or((0, 0), |q| (q.width, q.height));
            let duel = gemini
                .as_ref()
                .and_then(|g| duel(s, &runs, g, &out, &stem, source));
            if let Some(Ok((w, p))) = &duel {
                println!("   duel : {w} ({}/10) : {}", p.gap, p.why);
            }
            matches.push(Match {
                rep,
                id: s.id.clone(),
                prompt: s.prompt.clone(),
                runs,
                duel,
            });
        }
    }
    let md = report(&model, &date, &commit, &matches);
    std::fs::write(out.join(format!("{stem}.md")), &md).unwrap();
    std::fs::write(
        out.join(format!("{stem}.json")),
        serde_json::to_string_pretty(&summary_json(&model, &date, &commit, &matches)).unwrap(),
    )
    .unwrap();
    let wins = |w: &str| {
        matches
            .iter()
            .filter(|m| matches!(&m.duel, Some(Ok((x, _))) if x == w))
            .count()
    };
    let judge_usd = gemini.as_ref().map_or(0.0, |g| g.spent.get());
    let line = format!(
        "| {date} | {commit} | {model} | {} | {} | {}-{}-{} | {:.2} $ | {:.2} $ | {} |\n",
        mean(&matches, Agent::Bob).map_or("-".into(), |(n, k)| format!("{n:.0} ({k})")),
        mean(&matches, Agent::Atelier).map_or("-".into(), |(n, k)| format!("{n:.0} ({k})")),
        wins("bob"),
        wins("atelier"),
        wins("égalité"),
        transport.spent.get() + video.as_ref().map_or(0.0, |v| v.spent.get()),
        judge_usd,
        if only.is_empty() {
            "complet"
        } else {
            "partiel"
        }
    );
    let history = repo().join("bench/duel/HISTORY.md");
    let mut text = std::fs::read_to_string(&history).unwrap_or_default();
    text.push_str(&line);
    std::fs::write(&history, text).unwrap();
    println!(
        "\nDuel : Bob {} victoire(s), Atelier {}, égalités {} ; perception partagée {shared:.3} $, agents {:.2} $, juge {judge_usd:.2} $ ; rapport bench/duel/out/{stem}.md",
        wins("bob"),
        wins("atelier"),
        wins("égalité"),
        transport.spent.get() + video.as_ref().map_or(0.0, |v| v.spent.get()),
    );
}

/// Gratuit : médias présents, projets construits, transcript du gaming fait par whisper en local
/// (une fois), signaux mesurés et gardés. À lancer avant le banc.
#[test]
#[ignore = "lit un projet Bobine fait à la main (DUEL_REF_PROJECT)"]
fn duel_reference() {
    // Gratuit : le montage de référence d'un scénario, tiré de la séquence active d'un projet
    // Bobine monté à la main, à coller dans `reference` du scénario de bench/duel/scenarios.json.
    let path = std::env::var("DUEL_REF_PROJECT").expect("DUEL_REF_PROJECT=<projet .bobine>");
    let project = editor_core::persist::load_project(Path::new(&path)).unwrap();
    let bench = scenario::load();
    let root = scenario::media_root();
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase());
    let rename = |id: &str| -> Option<String> {
        let asset = project.media.iter().find(|m| m.id.0 == id)?;
        let theirs = Path::new(&asset.path);
        bench.media.iter().find_map(|(bench_id, file)| {
            let ours = root.join(&file.path);
            let same = (real(&ours).is_some() && real(&ours) == real(theirs))
                || stem(&ours) == stem(theirs);
            same.then(|| bench_id.clone())
        })
    };
    let passages = reference::from_project(&project, &rename);
    assert!(
        !passages.is_empty(),
        "aucun passage d'un média du banc dans la séquence active de {path}"
    );
    println!(
        "\"reference\": {}",
        serde_json::to_string_pretty(&passages).unwrap()
    );
}

#[test]
#[ignore = "lit les médias du banc (hors git), les décode et transcrit en local"]
fn duel_media_are_ready() {
    let bench = scenario::load();
    let model = std::env::var("DUEL_WHISPER_MODEL")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            dirs_home().join("Library/Application Support/dev.editor.poc/models/ggml-small.bin")
        });
    for (id, file) in &bench.media {
        let path = scenario::media_root().join(&file.path);
        let Some(rel) = &file.transcript else {
            continue;
        };
        let out = scenario::media_root().join(rel);
        if out.exists() || !path.exists() {
            continue;
        }
        println!("_transcription de {id} en local (une fois)…_");
        let pcm = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&path)
            .args(["-ac", "1", "-ar", "16000", "-f", "f32le", "-"])
            .output()
            .unwrap();
        let samples: Vec<f32> = pcm
            .stdout
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let t = editor_ai::transcript::transcribe(&model, &samples, Some("fr"), |_| {}, || false)
            .unwrap();
        std::fs::write(&out, serde_json::to_string(&t).unwrap()).unwrap();
    }
    let all: Vec<&Scenario> = bench.scenarios.iter().collect();
    let media = load_media(&bench, &all);
    for s in &all {
        let infos: BTreeMap<String, _> = media
            .iter()
            .map(|(id, m)| (id.clone(), (m.path.clone(), m.info.clone())))
            .collect();
        let start = scenario::build_project(&s.project, &infos, &|m| words_of(&media, m)).unwrap();
        println!(
            "{} : départ de {:.1} s",
            s.id,
            flicks_to_seconds(start.active().unwrap().duration())
        );
    }
    for (id, m) in &media {
        let host = BenchHost::new(
            scenario::build_project(&Default::default(), &BTreeMap::new(), &|_| None).unwrap(),
            &media,
            true,
        );
        let dossier = editor_ai::dossier::saved(&host, id).is_some();
        println!(
            "{id} : {:?}, transcript {}, sommaire {}, signaux {}, dossier {dossier}",
            m.info.kind,
            m.transcript.is_some(),
            m.outline.is_some(),
            host.signals(id).is_some(),
        );
    }
}

fn dirs_home() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

/// Sans réseau : chaque scénario se lit, ses médias sont déclarés, ses skills existent.
#[test]
fn every_duel_scenario_names_known_media_and_existing_skills() {
    let bench = scenario::load();
    let mut ids = std::collections::BTreeSet::new();
    for s in &bench.scenarios {
        assert!(ids.insert(&s.id), "id en double : {}", s.id);
        for skill in &s.skills {
            scenario::skill(skill).unwrap_or_else(|e| panic!("{} : {e}", s.id));
        }
        for m in s
            .project
            .timeline
            .iter()
            .map(|p| &p.media)
            .chain(&s.project.bin)
        {
            assert!(
                bench.media.contains_key(m),
                "{} : média {m} non déclaré",
                s.id
            );
        }
    }
}

/// Sans réseau : l'ordre du duel change d'un scénario et d'un banc à l'autre (pas de biais de
/// position fixe), et reste le même pour un même banc.
#[test]
fn the_duel_order_varies_between_scenarios_but_is_stable_within_a_bench() {
    let stem = "2026-12-03-101010-abc";
    let firsts: Vec<bool> = ["a", "b", "c", "d", "e", "f", "g", "h"]
        .iter()
        .map(|id| bob_first(id, stem))
        .collect();
    assert!(firsts.contains(&true) && firsts.contains(&false));
    assert_eq!(bob_first("a", stem), bob_first("a", stem));
}

/// Sans réseau : la réponse du duel se lit, une préférence inconnue est refusée.
#[test]
fn a_duel_answer_is_read_and_an_unknown_choice_is_refused() {
    let p = judge::parse_preference(
        "{\"preference\":\"B\",\"ecart\":4,\"pourquoi\":\"mieux\"}",
        0.01,
    )
    .unwrap();
    assert_eq!((p.choice.as_str(), p.gap), ("B", 4));
    assert!(judge::parse_preference("{\"preference\":\"C\"}", 0.0).is_err());
    assert!(judge::parse_preference("rien", 0.0).is_err());
}
