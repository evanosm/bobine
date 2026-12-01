//! Banc de Bob (`bench/bob/`) : des scénarios de montage réels, rejoués comme dans l'app (même
//! `agent::run`, autocritique, skills cochés, mêmes outils) puis NOTÉS PAR LE CODE sur la
//! proposition appliquée à une copie du projet. Sert à suivre Bob de version en version
//! (`bench/bob/HISTORY.md`).
//!
//! Payant, ignoré par défaut :
//!
//! ```sh
//! ANTHROPIC_API_KEY=… cargo test -p editor-ai --test bob_bench -- --ignored --nocapture
//! # BOB_BENCH_ONLY=id1,id2   BOB_BENCH_MAX_USD=3 (plafond, défaut 3)   BOBINE_LIVE_MODEL=claude-sonnet-5-5
//! # BOB_BENCH_JUDGE=1 (juge visuel, noté à part)   BOB_BENCH_JUDGE_MODEL=…   BOB_BENCH_HISTORY=1 (ligne d'historique
//! # même pour une partie des scénarios)   BOB_BENCH_MEDIA_ROOT=… (dossier qui remplace bench/ pour les médias)
//! ```
//!
//! Sans réseau (`cargo test -p editor-ai --test bob_bench`) : la notation sur des cas
//! synthétiques et la validité de `scenarios.json` (skills présents, médias déclarés).
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod host;
mod scenario;
mod score;

use editor_ai::agent::{self, AgentProgress, AgentRequest};
use editor_ai::llm::{
    self, DemandShape, HttpRequest, HttpTransport, LlmConfig, LlmError, ProviderKind, Transport,
    Usage,
};
use editor_core::command::Command;
use editor_core::{Flicks, apply_transaction};
use host::{BenchHost, BenchMedia};
use scenario::{Bench, Scenario, flicks_to_seconds, repo};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

/// Requête de base de Bob (outils et prompt système), mesurée par `request_size.rs`.
const BASE_PREFIX_TOKENS: u32 = 9_900;
/// État de l'éditeur et demande, à la louche.
const STATE_TOKENS: u32 = 2_500;
/// Forme d'une demande typique pour l'estimation avant lancement (réflexion comprise).
const OUTPUT_PER_CALL: u32 = 1_500;
const GROWTH_PER_CALL: u32 = 3_000;
const DEFAULT_CALLS: u32 = 6;

/// Coût en dollars d'une consommation au barème de `llm.rs`. `estimate_credits` arrondit au
/// crédit supérieur (1 crédit = 1 centime à k = 1) : avec k = 1000 (1 000 000 millièmes), un
/// « crédit » vaut 10 micro-dollars, assez fin pour un coût par appel.
fn usd(model: &str, usage: Usage) -> f64 {
    llm::estimate_credits(ProviderKind::Anthropic, model, usage, 1_000_000)
        .map_or(0.0, |c| f64::from(c) * 10.0 / 1_000_000.0)
}

/// Coût probable d'un scénario avant de le lancer (`llm::demand_usage`).
fn estimate_usd(model: &str, scenario: &Scenario, warm: bool) -> f64 {
    let skills: usize = scenario
        .skills
        .iter()
        .filter_map(|id| scenario::skill(id).ok())
        .map(|s| s.instructions.len())
        .sum();
    // ~4 caractères par token.
    let prefix = BASE_PREFIX_TOKENS + (skills / 4) as u32;
    let calls = scenario
        .expect
        .max_steps
        .unwrap_or(DEFAULT_CALLS)
        .min(DEFAULT_CALLS + 2);
    let shape = DemandShape {
        calls,
        output_per_call: OUTPUT_PER_CALL,
        growth_per_call: GROWTH_PER_CALL,
    };
    usd(model, llm::demand_usage(prefix, STATE_TOKENS, shape, warm))
}

/// Transport réel qui compte les appels et la dépense, et refuse d'envoyer au-delà du plafond.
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
        // Le modèle facturé est celui de la requête (le juge peut en utiliser un autre).
        let model = request.body["model"].as_str().unwrap_or(&self.model);
        if let Ok(reply) = llm::parse_response(ProviderKind::Anthropic, &body) {
            self.spent.set(self.spent.get() + usd(model, reply.usage));
        }
        Ok(body)
    }
}

/// Résultat d'un scénario, pour le rapport et le JSON.
struct Outcome {
    id: String,
    prompt: String,
    score: u32,
    checks: Vec<score::Check>,
    message: String,
    proposal: Option<String>,
    tools: Vec<String>,
    steps: u32,
    usage: Usage,
    usd: f64,
    seconds: f64,
    error: Option<String>,
    judge: Option<(u32, String)>,
}

fn shell(program: &str, args: &[&str]) -> String {
    std::process::Command::new(program)
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Médias utilisés par ces scénarios, sondés et chargés une fois.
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
            let info = scenario::probe(&path).unwrap_or_else(|e| {
                panic!("{id} ({path:?}) : {e} — médias hors git, voir bench/bob/README.md")
            });
            out.insert(id.clone(), BenchMedia::load(file, info).unwrap());
        }
    }
    out
}

/// Juge visuel (optionnel) : trois images de la première séquence visée, une grille courte,
/// une note sur 100 et une phrase. Noté à part du score.
fn judge(
    transport: &BudgetTransport,
    key: &str,
    model: &str,
    host: &BenchHost,
    before: &editor_core::model::Project,
    after: &editor_core::model::Project,
    prompt: &str,
) -> Result<(u32, String), String> {
    let target = score::targets(before, after)
        .first()
        .map(|s| s.id.clone())
        .ok_or("no sequence")?;
    let mut view = after.clone();
    view.active_sequence = target;
    let length = view.active().map_or(Flicks::ZERO, |s| s.duration());
    let times: Vec<Flicks> = [0.15, 0.5, 0.85]
        .iter()
        .map(|f| Flicks((length.0 as f64 * f) as i64))
        .collect();
    let images = host.render(&view, &times, 512)?;
    let mut content: Vec<Value> = images
        .iter()
        .map(|i| {
            json!({"type": "image", "source": {"type": "base64", "media_type": i.media_type,
                "data": i.data_base64}})
        })
        .collect();
    content.push(json!({"type": "text", "text": format!(
        "Tu juges un montage vidéo fait pour cette demande : « {prompt} ». Voici 3 images du \
        résultat (début, milieu, fin ; rendu approximatif : pas d'effets ni d'animation). Note \
        chaque critère de 0 à 2 : lisibilite (textes lisibles, contrastés, pas coupés), cadrage \
        (sujet et visages dans le cadre), hierarchie (un élément principal clair), style (adapté \
        à la demande et au format). Réponds en JSON seul : {{\"lisibilite\":n,\"cadrage\":n,\
        \"hierarchie\":n,\"style\":n,\"commentaire\":\"une phrase\"}}")}));
    let request = HttpRequest {
        url: "https://api.anthropic.com/v1/messages".into(),
        headers: vec![
            ("anthropic-version".into(), "2023-06-01".into()),
            ("x-api-key".into(), key.into()),
        ],
        body: json!({"model": model, "max_tokens": 2000,
            "messages": [{"role": "user", "content": content}]}),
    };
    let body = transport.send(&request).map_err(|e| e.to_string())?;
    let text: String = body["content"]
        .as_array()
        .map(|blocks| blocks.iter().filter_map(|b| b["text"].as_str()).collect())
        .unwrap_or_default();
    let json_part = text
        .find('{')
        .zip(text.rfind('}'))
        .map(|(a, b)| &text[a..=b])
        .ok_or(format!("réponse du juge illisible : {text}"))?;
    let grid: Value = serde_json::from_str(json_part).map_err(|e| e.to_string())?;
    let points: u64 = ["lisibilite", "cadrage", "hierarchie", "style"]
        .iter()
        .map(|k| grid[k].as_u64().unwrap_or(0).min(2))
        .sum();
    Ok((
        (points * 100 / 8) as u32,
        grid["commentaire"].as_str().unwrap_or("").to_string(),
    ))
}

fn run_scenario(
    s: &Scenario,
    media: &BTreeMap<String, BenchMedia>,
    config: &LlmConfig,
    transport: &BudgetTransport,
    judge_with: Option<(&str, &str)>,
) -> Outcome {
    let infos: BTreeMap<String, _> = media
        .iter()
        .map(|(id, m)| (id.clone(), (m.path.clone(), m.info.clone())))
        .collect();
    let before = scenario::build_project(&s.project, &infos).unwrap();
    let host = BenchHost::new(before.clone(), media, s.project.transcribed);
    let skills = s
        .skills
        .iter()
        .map(|id| scenario::skill(id).unwrap())
        .collect();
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
    let (spent, calls) = (transport.spent.get(), transport.calls.get());
    let mut tools = Vec::new();
    let started = Instant::now();
    let result = agent::run(
        config,
        &request,
        &host,
        transport,
        &mut |_, _| {},
        &mut |p| {
            if let AgentProgress::Step { tool, .. } = p {
                tools.push(tool);
            }
        },
        &|| false,
    );
    let seconds = started.elapsed().as_secs_f64();
    let steps = transport.calls.get() - calls;
    let (message, proposal, usage, error) = match result {
        Ok(o) => (o.message, o.proposal, o.usage, None),
        Err(e) => (String::new(), None, Usage::default(), Some(e.to_string())),
    };
    let commands: Vec<Command> = proposal
        .as_ref()
        .map(|p| p.transaction.commands.clone())
        .unwrap_or_default();
    let after = proposal
        .as_ref()
        .and_then(|p| apply_transaction(&before, &p.transaction).ok())
        .map(|r| r.project);
    let mut judged = None;
    if let (Some((key, model)), Some(after)) = (judge_with, &after) {
        judged = Some(
            judge(transport, key, model, &host, &before, after, &s.prompt)
                .unwrap_or_else(|e| (0, format!("juge en échec : {e}"))),
        );
    }
    let cost = transport.spent.get() - spent;
    let transcript = |m: &str| -> Option<editor_ai::transcript::Transcript> {
        media.get(m).and_then(|x| x.transcript.clone())
    };
    let mut renderer = editor_graphics::Renderer::new();
    let mut measure = |t: &editor_core::graphics::TextSource| host::measure_text(&mut renderer, t);
    let run = score::Run {
        before: &before,
        after: after.as_ref(),
        commands: &commands,
        message: &message,
        steps,
        usd: cost,
    };
    let mut card = score::score(&s.expect, &run, &transcript, &mut measure);
    if let Some(e) = &error {
        card.checks.push(score::Check {
            name: "demande menée à bout".into(),
            ok: false,
            detail: e.clone(),
            weight: 1,
        });
    }
    Outcome {
        id: s.id.clone(),
        prompt: s.prompt.clone(),
        score: card.score(),
        checks: card.checks,
        message,
        proposal: proposal.map(|p| {
            format!(
                "« {} » : {} commandes, séquence active {:.1} s → {:.1} s",
                p.transaction.label,
                p.transaction.commands.len(),
                flicks_to_seconds(before.active().unwrap().duration()),
                after
                    .as_ref()
                    .and_then(|a| a.active())
                    .map_or(0.0, |s| flicks_to_seconds(s.duration())),
            )
        }),
        tools,
        steps,
        usage,
        usd: cost,
        seconds,
        error,
        judge: judged,
    }
}

fn report(
    model: &str,
    date: &str,
    commit: &str,
    outcomes: &[Outcome],
    stopped: &[String],
) -> String {
    let mut md = format!("# Banc de Bob — {date}, {commit}, {model}\n\n");
    let n = outcomes.len().max(1) as f64;
    let mean = outcomes.iter().map(|o| f64::from(o.score)).sum::<f64>() / n;
    let cost: f64 = outcomes.iter().map(|o| o.usd).sum();
    writeln!(
        md,
        "Score moyen **{mean:.0}/100**, {} réussis (100) sur {}, coût {cost:.2} $, {:.1} étapes en moyenne.\n",
        outcomes.iter().filter(|o| o.score == 100).count(),
        outcomes.len(),
        outcomes.iter().map(|o| f64::from(o.steps)).sum::<f64>() / n
    )
    .unwrap();
    if !stopped.is_empty() {
        writeln!(
            md,
            "Arrêté au plafond, non lancés : {}\n",
            stopped.join(", ")
        )
        .unwrap();
    }
    md += "| Scénario | Score | Juge | Étapes | Tokens (entrée + cache lu + cache écrit / sortie) | Coût | Durée |\n";
    md += "| --- | --- | --- | --- | --- | --- | --- |\n";
    for o in outcomes {
        writeln!(
            md,
            "| {} | {} | {} | {} | {} + {} + {} / {} | {:.3} $ | {:.0} s |",
            o.id,
            o.score,
            o.judge.as_ref().map_or("-".into(), |j| j.0.to_string()),
            o.steps,
            o.usage.input_tokens,
            o.usage.cache_read_tokens,
            o.usage.cache_write_tokens,
            o.usage.output_tokens,
            o.usd,
            o.seconds
        )
        .unwrap();
    }
    for o in outcomes {
        writeln!(md, "\n## {} ({}/100)\n\n> {}\n", o.id, o.score, o.prompt).unwrap();
        if let Some(e) = &o.error {
            writeln!(md, "**Erreur** : {e}\n").unwrap();
        }
        writeln!(md, "Réponse de Bob : {}\n", o.message.replace('\n', " ")).unwrap();
        if let Some(p) = &o.proposal {
            writeln!(md, "Proposition {p}\n").unwrap();
        }
        writeln!(md, "Outils : {}\n", o.tools.join(", ")).unwrap();
        for c in &o.checks {
            writeln!(
                md,
                "- {} {} ({}) : {}",
                if c.ok { "OK" } else { "ÉCHEC" },
                c.name,
                c.weight,
                c.detail
            )
            .unwrap();
        }
        if let Some((score, comment)) = &o.judge {
            writeln!(md, "- juge visuel : {score}/100, {comment}").unwrap();
        }
    }
    md
}

fn summary_json(model: &str, date: &str, commit: &str, outcomes: &[Outcome]) -> Value {
    json!({
        "date": date, "commit": commit, "model": model,
        "scenarios": outcomes.iter().map(|o| json!({
            "id": o.id, "score": o.score, "steps": o.steps, "usd": o.usd, "seconds": o.seconds,
            "usage": o.usage, "proposal": o.proposal.is_some(), "error": o.error,
            "judge": o.judge.as_ref().map(|j| j.0),
            "failures": o.checks.iter().filter(|c| !c.ok)
                .map(|c| json!({"name": c.name, "detail": c.detail})).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

#[test]
#[ignore = "payant : appelle l'API d'Anthropic avec ANTHROPIC_API_KEY"]
fn bob_bench() {
    let key = std::env::var("ANTHROPIC_API_KEY").expect("ANTHROPIC_API_KEY");
    let model =
        std::env::var("BOBINE_LIVE_MODEL").unwrap_or_else(|_| "claude-sonnet-5-5".to_string());
    let cap: f64 = std::env::var("BOB_BENCH_MAX_USD")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3.0);
    let only: Vec<String> = std::env::var("BOB_BENCH_ONLY")
        .map(|v| {
            v.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let judge_model = (std::env::var("BOB_BENCH_JUDGE").as_deref() == Ok("1"))
        .then(|| std::env::var("BOB_BENCH_JUDGE_MODEL").unwrap_or_else(|_| model.clone()));
    let bench = scenario::load();
    let chosen: Vec<&Scenario> = bench
        .scenarios
        .iter()
        .filter(|s| only.is_empty() || only.contains(&s.id))
        .collect();
    assert!(!chosen.is_empty(), "aucun scénario pour {only:?}");
    let estimates: Vec<f64> = chosen
        .iter()
        .enumerate()
        .map(|(i, s)| estimate_usd(&model, s, i > 0))
        .collect();
    let total: f64 = estimates.iter().sum();
    println!(
        "\nBanc de Bob : {} scénario(s), {model}, coût estimé {total:.2} $ (plafond {cap:.2} $){}\n",
        chosen.len(),
        if judge_model.is_some() {
            ", juge visuel en plus"
        } else {
            ""
        }
    );
    let media = load_media(&bench, &chosen);
    let config = LlmConfig {
        provider: ProviderKind::Anthropic,
        model: model.clone(),
        base_url: String::new(),
        api_key: Some(key.clone()),
        demand_id: None,
    };
    let transport = BudgetTransport {
        inner: HttpTransport::new(Duration::from_secs(300)),
        model: model.clone(),
        cap,
        spent: Cell::new(0.0),
        calls: Cell::new(0),
    };
    let mut outcomes: Vec<Outcome> = Vec::new();
    let mut stopped = Vec::new();
    for (s, estimate) in chosen.iter().zip(&estimates) {
        // Coût prévu du suivant : l'estimation, ou la moyenne réelle si elle est plus haute.
        let seen = outcomes.iter().map(|o| o.usd).sum::<f64>() / outcomes.len().max(1) as f64;
        let next = estimate.max(seen);
        if transport.spent.get() + next > cap {
            stopped.push(s.id.clone());
            continue;
        }
        println!("## {} : {}", s.id, s.prompt);
        let o = run_scenario(
            s,
            &media,
            &config,
            &transport,
            judge_model.as_deref().map(|m| (key.as_str(), m)),
        );
        println!(
            "   {}/100, {} étapes, {:.3} $, {:.0} s{}",
            o.score,
            o.steps,
            o.usd,
            o.seconds,
            o.error
                .as_ref()
                .map_or(String::new(), |e| format!(", erreur : {e}"))
        );
        for c in o.checks.iter().filter(|c| !c.ok) {
            println!("   ÉCHEC {} : {}", c.name, c.detail);
        }
        outcomes.push(o);
    }
    let date = shell("date", &["+%Y-%m-%d"]);
    let commit = shell("git", &["rev-parse", "--short", "HEAD"]);
    let out = repo().join("bench/bob/out");
    std::fs::create_dir_all(&out).unwrap();
    let stem = format!("{date}-{commit}");
    let md = report(&model, &date, &commit, &outcomes, &stopped);
    std::fs::write(out.join(format!("{stem}.md")), &md).unwrap();
    std::fs::write(
        out.join(format!("{stem}.json")),
        serde_json::to_string_pretty(&summary_json(&model, &date, &commit, &outcomes)).unwrap(),
    )
    .unwrap();
    let n = outcomes.len().max(1) as f64;
    let mean = outcomes.iter().map(|o| f64::from(o.score)).sum::<f64>() / n;
    let spent: f64 = outcomes.iter().map(|o| o.usd).sum();
    let steps = outcomes.iter().map(|o| f64::from(o.steps)).sum::<f64>() / n;
    println!(
        "\nScore moyen {mean:.0}/100, coût réel {spent:.3} $ (estimé {total:.3} $), rapport bench/bob/out/{stem}.md"
    );
    // L'historique suit le banc COMPLET ; une partie n'y entre que sur demande.
    let complete = only.is_empty() && stopped.is_empty();
    if complete || std::env::var("BOB_BENCH_HISTORY").as_deref() == Ok("1") {
        let line = format!(
            "| {date} | {commit} | {model} | {mean:.0} | {}/{} | {spent:.2} $ | {steps:.1} |{}\n",
            outcomes.iter().filter(|o| o.score == 100).count(),
            outcomes.len(),
            if complete { "" } else { " partiel" }
        );
        let history = repo().join("bench/bob/HISTORY.md");
        let mut text = std::fs::read_to_string(&history).unwrap_or_default();
        text.push_str(&line);
        std::fs::write(&history, text).unwrap();
    }
}

/// Gratuit (aucune API) : les médias sont là, chaque projet de départ se construit et l'hôte
/// rend une image de chacun, avec un titre posé dessus (`bench/bob/out/preview-<id>.jpg`).
/// Mesure aussi signaux et visages une fois (gardés à côté des médias). À lancer avant le banc.
#[test]
#[ignore = "lit les médias du banc (hors git) et les décode"]
fn bench_media_are_ready() {
    let bench = scenario::load();
    let all: Vec<&Scenario> = bench.scenarios.iter().collect();
    let media = load_media(&bench, &all);
    let out = repo().join("bench/bob/out");
    std::fs::create_dir_all(&out).unwrap();
    for s in &all {
        let infos: BTreeMap<String, _> = media
            .iter()
            .map(|(id, m)| (id.clone(), (m.path.clone(), m.info.clone())))
            .collect();
        let start = scenario::build_project(&s.project, &infos).unwrap();
        // Un titre en haut, pour voir le texte dessiné par editor-graphics sur l'image.
        let titled = apply_transaction(
            &start,
            &editor_core::Transaction {
                label: "titre".into(),
                origin: editor_core::Origin::User,
                commands: serde_json::from_value(json!([
                    {"type": "AddTrack", "id": "t", "kind": "video", "index": 0},
                    {"type": "AddTextClip", "id": "ttl", "track": "t", "at": 0,
                     "duration": scenario::seconds_to_flicks(5.0).0, "text": s.id,
                     "position": {"x": 0.0, "y": -300.0}}
                ]))
                .unwrap(),
            },
        )
        .unwrap()
        .project;
        let host = BenchHost::new(titled.clone(), &media, true);
        let image = host
            .render(&titled, &[scenario::seconds_to_flicks(1.0)], 512)
            .unwrap()
            .remove(0);
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&image.data_base64)
            .unwrap();
        std::fs::write(out.join(format!("preview-{}.jpg", s.id)), &bytes).unwrap();
        println!(
            "{} : {}×{}, {} Ko",
            s.id,
            image.width,
            image.height,
            bytes.len() / 1024
        );
    }
    for (id, m) in &media {
        use editor_ai::agent::AgentHost;
        let host = BenchHost::new(
            scenario::build_project(&Default::default(), &BTreeMap::new()).unwrap(),
            &media,
            true,
        );
        let signals = host.signals(id).is_some();
        let faces = host
            .faces(id, (Flicks::ZERO, Flicks(i64::MAX)))
            .map_or(0, |f| f.frames.len());
        println!(
            "{id} : {:?}, signaux {signals}, {faces} images de visages",
            m.info.kind
        );
    }
}

/// Sans réseau : chaque scénario se lit, ses médias sont déclarés, ses skills existent.
#[test]
fn every_scenario_names_known_media_and_existing_skills() {
    let bench = scenario::load();
    assert!(
        bench.scenarios.len() >= 10,
        "{} scénarios",
        bench.scenarios.len()
    );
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
        if let Some(looks) = &s.expect.caption_looks {
            let known = editor_ai::caption_looks::names();
            for l in looks {
                assert!(known.contains(&l.as_str()), "{} : look {l} inconnu", s.id);
            }
        }
    }
}

/// Sans réseau : l'estimation d'un scénario reste dans un ordre de grandeur plausible.
#[test]
fn the_cost_estimate_of_a_scenario_is_a_few_cents_with_sonnet() {
    let bench = scenario::load();
    for s in &bench.scenarios {
        let cold = estimate_usd("claude-sonnet-5-5", s, false);
        let warm = estimate_usd("claude-sonnet-5-5", s, true);
        assert!(
            warm < cold && cold > 0.02 && cold < 1.0,
            "{} : {cold} / {warm}",
            s.id
        );
    }
}
