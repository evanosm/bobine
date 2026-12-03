//! Banc des effets (`bench/effects/`) : `editor_ai::effects::propose` sur une vingtaine de demandes
//! de style réalistes (parole, podcast, gaming), chacune sur un projet de départ fait des médias du
//! banc en duel et une sélection de clips.
//!
//! - GRATUIT : les contrôles du résultat (`checks.rs`, fonctions pures) et un passage de bout en
//!   bout avec une réponse du modèle enregistrée (hôte du banc, suivi par ffmpeg, projet réel).
//! - PAYANT (`#[ignore]`) : `effects_bench`, le vrai modèle, l'export réduit de la sélection
//!   habillée et, avec une clé Gemini, un duel à l'aveugle contre l'aperçu du passage précédent.
//!
//! ```sh
//! ANTHROPIC_API_KEY=… just bench-effects
//! # EFFECTS_ONLY=id1,id2  EFFECTS_MAX_USD=1  EFFECTS_PREMIUM=1 (Opus)  EFFECTS_VARIANT=0 (sans « Autre version »)
//! # EFFECTS_PREVIEW=0 (sans export ni duel)  EFFECTS_JUDGE_MAX_USD=0.5  BOBINE_LIVE_MODEL=claude-sonnet-5-5
//! ```
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod checks;

// Le banc en duel fournit l'hôte, le juge et les projets de départ : inclus tels quels (le duel
// garde ses propres fichiers). Le code qu'on n'y utilise pas n'est pas une erreur.
#[path = "../common/mod.rs"]
#[allow(dead_code)]
mod common;
#[path = "../duel/host.rs"]
#[allow(dead_code)]
mod host;
#[path = "../duel/judge.rs"]
#[allow(dead_code)]
mod judge;
#[path = "../duel/preview.rs"]
#[allow(dead_code)]
mod preview;
#[path = "../duel/reference.rs"]
#[allow(dead_code)]
mod reference;
#[path = "../duel/scenario.rs"]
#[allow(dead_code)]
mod scenario;
#[path = "../duel/stock.rs"]
#[allow(dead_code)]
mod stock;

use checks::{Check, Target};
use common::{BudgetTransport, env_f64, env_list, shell};
use editor_ai::agent::{AgentHost, SkillPrompt, UiContext};
use editor_ai::effects::{self, EffectRequest};
use editor_ai::faces::Faces;
use editor_ai::llm::{HttpRequest, HttpTransport, LlmError, ToolImage, Transport};
use editor_ai::outline::Outline;
use editor_ai::signals::Signals;
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::track::{self, Gray, RATE, Request, Track};
use editor_ai::transcript::Transcript;
use editor_core::command::Command;
use editor_core::ids::ClipId;
use editor_core::model::{MediaAsset, Project};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Origin, Transaction, apply_transaction};
use host::{BenchHost, BenchMedia};
use judge::{Judge, Preference};
use scenario::{Expect, StartProject, flicks_to_seconds, repo};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::process::Command as Process;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Une demande de style jouée sur un projet de départ.
#[derive(Debug, Clone, Deserialize)]
struct Case {
    id: String,
    genre: String,
    /// Ce que l'utilisateur écrit, en français.
    prompt: String,
    /// Séquence 9:16 (1080 × 1920) au lieu de 16:9.
    vertical: bool,
    /// Skills cochés (dossiers de `extensions/skills/`).
    #[serde(default)]
    skills: Vec<String>,
    /// Le visage que l'effet doit suivre, s'il y en a un.
    #[serde(default)]
    target: Target,
    /// Ce que sont les rushes, dit au juge.
    rushes: String,
    project: StartProject,
    /// Rangs (dans la timeline) des clips sélectionnés ; tous par défaut.
    #[serde(default)]
    select: Option<Vec<usize>>,
}

impl Case {
    /// Ids des clips sélectionnés (`build_project` nomme les clips `c0`, `c1`…).
    fn selected(&self) -> Vec<String> {
        match &self.select {
            Some(list) => list.iter().map(|i| format!("c{i}")).collect(),
            None => (0..self.project.timeline.len())
                .map(|i| format!("c{i}"))
                .collect(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct Cases {
    scenarios: Vec<Case>,
}

fn load_cases() -> Vec<Case> {
    let path = repo().join("bench/effects/scenarios.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?} : {e}"));
    serde_json::from_str::<Cases>(&text)
        .unwrap_or_else(|e| panic!("{path:?} : {e}"))
        .scenarios
}

fn media_ids(cases: &[Case]) -> Vec<String> {
    cases
        .iter()
        .flat_map(|c| c.project.timeline.iter().map(|p| p.media.clone()))
        .collect()
}

/// Le projet de départ : les médias posés sur la timeline, et le format voulu (9:16 : la séquence
/// change de taille APRÈS la pose, les clips gardent leur cadre entier, avec des bandes).
fn start_project(case: &Case, media: &BTreeMap<String, BenchMedia>) -> Result<Project, String> {
    let project = scenario::build_project(&case.project, &common::infos(media), &|m| {
        common::words_of(media, m)
    })?;
    if !case.vertical {
        return Ok(project);
    }
    let tx = Transaction {
        label: "format vertical".into(),
        origin: Origin::User,
        commands: vec![
            serde_json::from_value::<Command>(json!({
                "type": "SetSequenceSettings", "width": 1080, "height": 1920,
                "auto_settings": false, "conform": "fit"
            }))
            .map_err(|e| e.to_string())?,
        ],
    };
    apply_transaction(&project, &tx)
        .map(|r| r.project)
        .map_err(|e| e.to_string())
}

fn skills_of(case: &Case) -> Vec<SkillPrompt> {
    case.skills
        .iter()
        .map(|id| scenario::skill(id).unwrap_or_else(|e| panic!("{} : {e}", case.id)))
        .collect()
}

/// L'hôte du banc, plus ce que les effets demandent en plus : le suivi d'une zone (le calcul de
/// l'app, `track::follow`, sur des images lues par ffmpeg) et la banque de bruitages (extraite
/// dans `bench/effects/out/sounds`).
struct EffectsHost<'a> {
    inner: BenchHost<'a>,
}

impl AgentHost for EffectsHost<'_> {
    fn project(&self) -> Project {
        self.inner.project()
    }
    fn ui_context(&self) -> UiContext {
        self.inner.ui_context()
    }
    fn transcript(&self, media: &str) -> Option<Transcript> {
        self.inner.transcript(media)
    }
    fn silences(&self, clips: &[ClipId], params: &SilenceParams) -> Result<SilencePlan, String> {
        self.inner.silences(clips, params)
    }
    fn default_silence_params(&self) -> SilenceParams {
        self.inner.default_silence_params()
    }
    fn render_sequence(
        &self,
        project: &Project,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        self.inner.render_sequence(project, times, size)
    }
    fn render_media(
        &self,
        media: &MediaAsset,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        self.inner.render_media(media, times, size)
    }
    fn outline(&self, media: &str) -> Option<Outline> {
        self.inner.outline(media)
    }
    fn signals(&self, media: &str) -> Option<Signals> {
        self.inner.signals(media)
    }
    fn faces(&self, media: &str, range: (Flicks, Flicks)) -> Result<Faces, String> {
        self.inner.faces(media, range)
    }
    fn note(&self, media: &str, key: &str) -> Option<String> {
        self.inner.note(media, key)
    }
    fn keep_note(&self, media: &str, key: &str, text: &str) {
        self.inner.keep_note(media, key, text);
    }
    fn track_region(&self, media: &str, request: &Request) -> Result<Track, String> {
        let m = self
            .inner
            .media
            .get(media)
            .ok_or_else(|| format!("unknown media `{media}`"))?;
        track_with_ffmpeg(m, request)
    }
    fn sound_file(&self, sound: &editor_sounds::Sound) -> Result<(String, String), String> {
        let dir = repo().join("bench/effects/out/sounds");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = sound.extract(&dir).map_err(|e| e.to_string())?;
        let fingerprint = editor_media::fingerprint(&path).map_err(|e| e.to_string())?;
        Ok((path.to_string_lossy().into_owned(), fingerprint))
    }
}

/// Comme `crates/app/src/tracking.rs` : les images de la demande (`frame_times`), en niveaux de
/// gris à la taille d'analyse, puis `track::follow`. ffmpeg décode ici, l'app décode dans un
/// processus enfant ; le calcul du suivi est le même.
fn track_with_ffmpeg(media: &BenchMedia, request: &Request) -> Result<Track, String> {
    let (start, count, at) = track::frame_times(request);
    let step = (FLICKS_PER_SECOND as f64 / RATE).round() as i64;
    let (w, h) = track::analysis_size(media.info.width, media.info.height);
    let out = Process::new("ffmpeg")
        .args(["-v", "error", "-ss"])
        .arg(format!("{:.4}", flicks_to_seconds(start)))
        .arg("-i")
        .arg(&media.path)
        .args(["-an", "-vf"])
        .arg(format!("fps={RATE},scale={w}:{h},format=gray"))
        .args(["-frames:v", &count.to_string(), "-f", "rawvideo", "-"])
        .output()
        .map_err(|e| format!("ffmpeg : {e}"))?;
    let size = (w * h) as usize;
    let frames: Vec<Gray> = out
        .stdout
        .chunks_exact(size)
        .map(|pixels| Gray {
            width: w as usize,
            height: h as usize,
            pixels: pixels.to_vec(),
        })
        .collect();
    if frames.len() <= at {
        return Err("the media ends before the given instant".into());
    }
    let (first, points, before, after) = track::follow(&frames, at, request.region)?;
    Ok(Track {
        version: track::VERSION,
        rate: RATE,
        start: start.0 + first as i64 * step,
        points,
        before,
        after,
    })
}

/// Visages des médias, mesurés une fois (le cache est à côté du média).
struct FaceCache<'a> {
    host: &'a EffectsHost<'a>,
    media: &'a BTreeMap<String, BenchMedia>,
    cache: RefCell<BTreeMap<String, Option<Rc<Faces>>>>,
}

impl FaceCache<'_> {
    fn get(&self, id: &str) -> Option<Rc<Faces>> {
        self.cache
            .borrow_mut()
            .entry(id.to_string())
            .or_insert_with(|| {
                let duration = self.media.get(id)?.info.duration;
                self.host
                    .faces(id, (Flicks::ZERO, duration))
                    .ok()
                    .map(Rc::new)
            })
            .clone()
    }
}

/// Ce qu'un scénario a donné.
#[derive(Debug, Serialize)]
struct Row {
    id: String,
    genre: String,
    prompt: String,
    template: Option<String>,
    message: String,
    checks: Vec<Check>,
    /// Coût de la première proposition, puis de « Autre version ».
    usd: f64,
    variant_usd: f64,
    seconds: f64,
    error: Option<String>,
    /// Duel contre l'aperçu du passage précédent : `nouveau`, `précédent` ou `égalité`, écart, raison.
    duel: Option<Result<(String, u32, String), String>>,
    duel_usd: f64,
    preview: Option<String>,
}

impl Row {
    fn passed(&self) -> usize {
        self.checks.iter().filter(|c| c.ok).count()
    }
}

/// Ce que `propose` a rendu, appliqué au projet de départ et contrôlé.
struct Proposed {
    template: String,
    message: String,
    after: Project,
    checks: Vec<Check>,
}

fn propose_and_check(
    case: &Case,
    variant: u32,
    config: &editor_ai::llm::LlmConfig,
    host: &EffectsHost,
    faces: &FaceCache,
    before: &Project,
    transport: &dyn Transport,
) -> Result<Proposed, String> {
    let request = EffectRequest {
        prompt: case.prompt.clone(),
        clips: case.selected(),
        language: "fr".into(),
        id_prefix: format!("fx{variant}"),
        variant,
        skills: skills_of(case),
    };
    let outcome = effects::propose(config, &request, host, transport)?;
    let after = apply_transaction(before, &outcome.proposal.transaction)
        .map_err(|e| format!("proposition inapplicable : {e}"))?
        .project;
    let selected = case.selected();
    let checks = checks::run(&checks::Setup {
        before,
        after: &after.clone(),
        selected: &selected,
        faces: &|m| faces.get(m),
        vertical: case.vertical,
        target: case.target,
    });
    Ok(Proposed {
        template: outcome.template,
        message: outcome.message,
        after,
        checks,
    })
}

/// Hachage stable (nom du scénario et de la passe) pour l'ordre montré au juge.
fn new_first(id: &str, stem: &str) -> bool {
    let mut h: u64 = 1469598103934665603;
    for b in id.bytes().chain(stem.bytes()) {
        h = (h ^ u64::from(b)).wrapping_mul(1099511628211);
    }
    (h >> 17) & 1 == 0
}

/// Nom de l'aperçu gardé d'un scénario : change avec la demande ou la sélection, pour ne jamais
/// comparer deux habillages de demandes différentes.
fn preview_name(case: &Case) -> String {
    let mut h: u64 = 1469598103934665603;
    let key = format!(
        "{}|{:?}|{:?}",
        case.prompt,
        case.select,
        case.project.timeline.len()
    );
    for b in key.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(1099511628211);
    }
    format!("{}-{:08x}.mp4", case.id, h as u32)
}

/// Le duel à l'aveugle : le nouvel aperçu contre celui du passage précédent du même scénario.
fn duel(
    case: &Case,
    new: &std::path::Path,
    old: &std::path::Path,
    seconds: f64,
    source: (u32, u32),
    stem: &str,
    gemini: &Judge,
) -> Result<(String, Preference), String> {
    let (new_bytes, old_bytes) = (
        std::fs::read(new).map_err(|e| e.to_string())?,
        std::fs::read(old).map_err(|e| e.to_string())?,
    );
    let expect = Expect {
        proposal: Some(true),
        vertical: Some(case.vertical),
        ..Expect::default()
    };
    let mut brief = judge::Brief::of(&expect, source);
    brief.rushes = Some(format!(
        "{} ; the request is only a STYLE added on the selection (titles, zooms, effects): judge the styling, not the footage",
        case.rushes
    ));
    let first = new_first(&case.id, stem);
    let (a, b) = if first {
        (&new_bytes, &old_bytes)
    } else {
        (&old_bytes, &new_bytes)
    };
    let p = gemini.prefer(
        &HttpTransport::new(Duration::from_secs(240)),
        a,
        b,
        &judge::prefer_instructions(&case.prompt, &case.skills, &brief),
        seconds,
    )?;
    let winner = match (p.choice.as_str(), first) {
        ("tie", _) => "égalité",
        ("A", true) | ("B", false) => "nouveau",
        _ => "précédent",
    };
    Ok((winner.to_string(), p))
}

fn report(model: &str, date: &str, commit: &str, rows: &[Row]) -> String {
    let mut md = format!("# Banc des effets : {date} ({commit})\n\nModèle {model}.\n\n");
    md.push_str("| Scénario | Gabarit | Contrôles | Coût | Autre version | Délai | Duel |\n|---|---|---|---|---|---|---|\n");
    for r in rows {
        let _ = writeln!(
            md,
            "| {} | {} | {}/{} | {:.4} $ | {:.4} $ | {:.1} s | {} |",
            r.id,
            r.template.as_deref().unwrap_or("-"),
            r.passed(),
            r.checks.len(),
            r.usd,
            r.variant_usd,
            r.seconds,
            match &r.duel {
                Some(Ok((w, gap, _))) => format!("{w} ({gap}/10)"),
                Some(Err(_)) => "en échec".into(),
                None => "-".into(),
            }
        );
    }
    for r in rows {
        let _ = writeln!(md, "\n## {} : {}\n\n« {} »\n", r.id, r.genre, r.prompt);
        if let Some(e) = &r.error {
            let _ = writeln!(md, "Erreur : {e}");
            continue;
        }
        let _ = writeln!(md, "{}\n", r.message);
        for c in &r.checks {
            let _ = writeln!(
                md,
                "- {} : {} ({})",
                c.name,
                if c.ok { "ok" } else { "ÉCHEC" },
                c.detail
            );
        }
        match &r.duel {
            Some(Ok((w, gap, why))) => {
                let _ = writeln!(
                    md,
                    "\nDuel contre le passage précédent : {w} ({gap}/10), {why}"
                );
            }
            Some(Err(e)) => {
                let _ = writeln!(md, "\nDuel en échec : {e}");
            }
            None => {}
        }
        if let Some(p) = &r.preview {
            let _ = writeln!(md, "\nAperçu : bench/effects/out/{p}");
        }
    }
    md
}

fn history_line(model: &str, date: &str, commit: &str, rows: &[Row], only: bool) -> String {
    let (passed, total) = rows
        .iter()
        .fold((0, 0), |(p, t), r| (p + r.passed(), t + r.checks.len()));
    let mean = |f: &dyn Fn(&Row) -> f64| {
        if rows.is_empty() {
            0.0
        } else {
            rows.iter().map(f).sum::<f64>() / rows.len() as f64
        }
    };
    let wins = |w: &str| {
        rows.iter()
            .filter(|r| matches!(&r.duel, Some(Ok((x, _, _))) if x == w))
            .count()
    };
    format!(
        "| {date} | {commit} | {model} | {} | {passed}/{total} | {:.4} $ | {:.1} s | {}-{}-{} | {:.2} $ | {} |\n",
        rows.len(),
        mean(&|r| r.usd),
        mean(&|r| r.seconds),
        wins("nouveau"),
        wins("précédent"),
        wins("égalité"),
        rows.iter().map(|r| r.duel_usd).sum::<f64>(),
        if only { "partiel" } else { "complet" },
    )
}

const HISTORY_HEADER: &str = "# Historique du banc des effets\n\nContrôles gratuits réussis (sur le total des contrôles), coût moyen d'une première proposition, délai moyen, duels à l'aveugle contre le passage précédent (nouveau-précédent-égalités), coût du juge.\n\n| Date | Commit | Modèle | Scénarios | Contrôles | Coût moyen | Délai moyen | Duels N-P-= | Juge | Portée |\n|---|---|---|---|---|---|---|---|---|---|\n";

/// PAYANT : le vrai modèle sur chaque scénario, les contrôles, l'aperçu et le duel.
#[test]
#[ignore = "payant : appelle Anthropic (ANTHROPIC_API_KEY), et Gemini pour les duels"]
fn effects_bench() {
    let key = std::env::var("ANTHROPIC_API_KEY").expect("ANTHROPIC_API_KEY");
    let model = if std::env::var("EFFECTS_PREMIUM").as_deref() == Ok("1") {
        "claude-opus-5-5".to_string()
    } else {
        std::env::var("BOBINE_LIVE_MODEL").unwrap_or_else(|_| "claude-sonnet-5-5".to_string())
    };
    let cap = env_f64("EFFECTS_MAX_USD", 1.0);
    let only = env_list("EFFECTS_ONLY");
    let variants = std::env::var("EFFECTS_VARIANT").as_deref() != Ok("0");
    let previews = std::env::var("EFFECTS_PREVIEW").as_deref() != Ok("0");
    let gemini = judge::key().filter(|_| previews).map(|k| {
        Judge::new(
            k,
            judge::DEFAULT_MODELS,
            env_f64("EFFECTS_JUDGE_MAX_USD", 0.5),
        )
    });
    let cases: Vec<Case> = load_cases()
        .into_iter()
        .filter(|c| only.is_empty() || only.contains(&c.id))
        .collect();
    assert!(!cases.is_empty(), "aucun scénario pour {only:?}");

    let bench = scenario::load();
    let media = common::load_media(&bench, &media_ids(&cases)).unwrap();
    let config = common::anthropic(&model, key);
    let transport = BudgetTransport::new(&model, cap);
    let date = shell("date", &["+%Y-%m-%d"]);
    let commit = shell("git", &["rev-parse", "--short", "HEAD"]);
    let stem = format!("{date}-{}-{commit}", shell("date", &["+%H%M%S"]));
    let out = repo().join("bench/effects/out");
    let kept = out.join("previews");
    std::fs::create_dir_all(&kept).unwrap();
    println!(
        "\nBanc des effets : {} scénario(s), {model}, plafond {cap:.2} $, {}\n",
        cases.len(),
        gemini
            .as_ref()
            .map_or("sans duel (pas de clé Gemini)".to_string(), |_| {
                "duels à l'aveugle".to_string()
            })
    );

    let mut rows: Vec<Row> = Vec::new();
    for case in &cases {
        println!("## {} : {}", case.id, case.prompt);
        let mut row = Row {
            id: case.id.clone(),
            genre: case.genre.clone(),
            prompt: case.prompt.clone(),
            template: None,
            message: String::new(),
            checks: Vec::new(),
            usd: 0.0,
            variant_usd: 0.0,
            seconds: 0.0,
            error: None,
            duel: None,
            duel_usd: 0.0,
            preview: None,
        };
        if transport.spent.get() >= cap {
            row.error = Some(format!("plafond atteint ({cap:.2} $, EFFECTS_MAX_USD)"));
            println!("   {}", row.error.as_deref().unwrap_or_default());
            rows.push(row);
            continue;
        }
        let before = match start_project(case, &media) {
            Ok(p) => p,
            Err(e) => {
                row.error = Some(e);
                rows.push(row);
                continue;
            }
        };
        let host = EffectsHost {
            inner: BenchHost::new(before.clone(), &media, true),
        };
        let faces = FaceCache {
            host: &host,
            media: &media,
            cache: RefCell::new(BTreeMap::new()),
        };
        let (spent, started) = (transport.spent.get(), Instant::now());
        let first = propose_and_check(case, 0, &config, &host, &faces, &before, &transport);
        row.seconds = started.elapsed().as_secs_f64();
        row.usd = transport.spent.get() - spent;
        let proposed = match first {
            Ok(p) => p,
            Err(e) => {
                println!("   erreur : {e}");
                row.error = Some(e);
                rows.push(row);
                continue;
            }
        };
        row.template = Some(proposed.template.clone());
        row.message = proposed.message.clone();
        row.checks = proposed.checks.clone();
        if variants && transport.spent.get() < cap {
            let spent = transport.spent.get();
            match propose_and_check(case, 1, &config, &host, &faces, &before, &transport) {
                Ok(other) => row
                    .checks
                    .push(checks::variant_differs(&proposed.template, &other.template)),
                Err(e) => row.checks.push(Check {
                    name: "variant_differs",
                    ok: false,
                    detail: format!("« Autre version » en échec : {e}"),
                }),
            }
            row.variant_usd = transport.spent.get() - spent;
        }
        if previews {
            // La sélection habillée : de 0 à la fin de la sélection (30 s au plus).
            let name = preview_name(case);
            let new = kept.join(format!("{name}.new"));
            let end = proposed
                .after
                .active()
                .map_or(0.0, |s| flicks_to_seconds(s.duration()))
                .min(30.0);
            match bobine::bench_render::export_small(&proposed.after, &new, 540, end) {
                Ok(()) => {
                    let old = kept.join(&name);
                    if let (Some(g), true) = (&gemini, old.exists()) {
                        let spent = g.spent.get();
                        let source = before.active().map_or((0, 0), |s| (s.width, s.height));
                        row.duel = Some(
                            duel(case, &new, &old, end, source, &stem, g)
                                .map(|(w, p)| (w, p.gap, p.why)),
                        );
                        row.duel_usd = g.spent.get() - spent;
                    }
                    // Ce passage devient « le précédent » du prochain.
                    let _ = std::fs::rename(&new, &old);
                    let copy = out.join(format!("{stem}-{}.mp4", case.id));
                    let _ = std::fs::copy(&old, &copy);
                    row.preview = Some(format!("{stem}-{}.mp4", case.id));
                }
                Err(e) => println!("   export en échec : {e}"),
            }
        }
        println!(
            "   {} : contrôles {}/{}, {:.4} $ (+ {:.4} $ autre version), {:.1} s{}",
            row.template.as_deref().unwrap_or("-"),
            row.passed(),
            row.checks.len(),
            row.usd,
            row.variant_usd,
            row.seconds,
            match &row.duel {
                Some(Ok((w, gap, _))) => format!(", duel : {w} ({gap}/10)"),
                Some(Err(e)) => format!(", duel en échec : {e}"),
                None => String::new(),
            }
        );
        rows.push(row);
    }
    let md = report(&model, &date, &commit, &rows);
    std::fs::write(out.join(format!("{stem}.md")), &md).unwrap();
    std::fs::write(
        out.join(format!("{stem}.json")),
        serde_json::to_string_pretty(&json!({
            "date": date, "commit": commit, "model": model, "rows": rows,
        }))
        .unwrap(),
    )
    .unwrap();
    let history = repo().join("bench/effects/HISTORY.md");
    let mut text = std::fs::read_to_string(&history).unwrap_or_else(|_| HISTORY_HEADER.to_string());
    text.push_str(&history_line(
        &model,
        &date,
        &commit,
        &rows,
        !only.is_empty(),
    ));
    std::fs::write(history, text).unwrap();
    println!(
        "\nEffets : {} scénario(s), {:.3} $ de Claude, {:.3} $ de juge ; rapport bench/effects/out/{stem}.md",
        rows.len(),
        transport.spent.get(),
        gemini.as_ref().map_or(0.0, |g| g.spent.get()),
    );
}

/// Un modèle simulé : rend les réponses enregistrées, dans l'ordre.
struct Scripted {
    replies: RefCell<Vec<Value>>,
}

impl Transport for Scripted {
    fn send(&self, _request: &HttpRequest) -> Result<Value, LlmError> {
        self.replies
            .borrow_mut()
            .pop()
            .ok_or_else(|| LlmError::Network("plus de réponse enregistrée".into()))
    }
}

fn choose(options: Value) -> Value {
    json!({
        "content": [{"type": "tool_use", "id": "t-choose", "name": "choose_effect",
            "input": {"options": options}}],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 3000, "output_tokens": 200}
    })
}

#[test]
fn every_effects_scenario_has_unique_ids_known_media_skills_and_a_valid_selection() {
    let bench = scenario::load();
    let cases = load_cases();
    assert!(
        cases.len() >= 20,
        "une vingtaine de demandes : {}",
        cases.len()
    );
    let mut seen = std::collections::BTreeSet::new();
    for c in &cases {
        assert!(seen.insert(c.id.clone()), "id en double : {}", c.id);
        assert!(!c.prompt.trim().is_empty() && !c.rushes.trim().is_empty());
        assert!(!c.project.timeline.is_empty(), "{} : timeline vide", c.id);
        for p in &c.project.timeline {
            assert!(
                bench.media.contains_key(&p.media),
                "{} : média {} non déclaré dans bench/duel/scenarios.json",
                c.id,
                p.media
            );
            assert!(
                p.dur_s.is_some_and(|d| d > 0.0 && d <= 30.0),
                "{} : durée de 30 s au plus",
                c.id
            );
        }
        for skill in &c.skills {
            scenario::skill(skill).unwrap_or_else(|e| panic!("{} : {e}", c.id));
        }
        for id in c.selected() {
            let rank: usize = id[1..].parse().unwrap();
            assert!(
                rank < c.project.timeline.len(),
                "{} : sélection {id} hors de la timeline",
                c.id
            );
        }
    }
    let genres: std::collections::BTreeSet<_> = cases.iter().map(|c| c.genre.as_str()).collect();
    assert!(genres.len() >= 3, "parole, podcast, gaming : {genres:?}");
    assert!(
        cases.iter().any(|c| c.target != Target::None) && cases.iter().any(|c| c.vertical),
        "des sujets suivis et des formats verticaux"
    );
}

#[test]
fn the_preview_kept_for_a_scenario_changes_when_its_request_changes() {
    let mut case = load_cases().remove(0);
    let name = preview_name(&case);
    assert_eq!(name, preview_name(&case));
    case.prompt.push_str(" Plus gros.");
    assert_ne!(name, preview_name(&case));
}

#[test]
fn the_blind_duel_order_varies_between_scenarios_and_is_stable_within_a_run() {
    let firsts: Vec<bool> = ["a", "b", "c", "d", "e", "f", "g", "h"]
        .iter()
        .map(|id| new_first(id, "2026-12-03-101010-abc"))
        .collect();
    assert!(firsts.contains(&true) && firsts.contains(&false));
    assert_eq!(new_first("a", "x"), new_first("a", "x"));
}

#[test]
fn the_report_and_the_history_count_checks_costs_and_duels() {
    let row = |id: &str, ok: bool, duel: Option<&str>| Row {
        id: id.into(),
        genre: "g".into(),
        prompt: "p".into(),
        template: Some("hook_title".into()),
        message: "Fait.".into(),
        checks: vec![
            Check {
                name: "in_selection",
                ok: true,
                detail: "ok".into(),
            },
            Check {
                name: "text_readable",
                ok,
                detail: "corps 20 px".into(),
            },
        ],
        usd: 0.02,
        variant_usd: 0.02,
        seconds: 4.0,
        error: None,
        duel: duel.map(|w| Ok((w.to_string(), 3, "mieux".to_string()))),
        duel_usd: 0.03,
        preview: None,
    };
    let rows = vec![
        row("a", true, Some("nouveau")),
        row("b", false, Some("précédent")),
        row("c", true, None),
    ];
    let md = report("m", "2026-12-03", "abc", &rows);
    assert!(
        md.contains("| b | hook_title | 1/2 |") && md.contains("ÉCHEC"),
        "{md}"
    );
    assert!(md.contains("nouveau (3/10)"));
    let line = history_line("m", "2026-12-03", "abc", &rows, true);
    assert!(
        line.contains("| 3 | 5/6 | 0.0200 $ | 4.0 s | 1-1-0 | 0.09 $ | partiel |"),
        "{line}"
    );
}

/// Sans réseau : le chemin complet d'un scénario, avec une réponse du modèle enregistrée, sur les
/// vrais médias du banc (hôte, visages, projet vertical, suivi par ffmpeg). Ignoré en douceur si
/// les médias manquent (`bench/duel/prepare.sh`).
#[test]
fn a_recorded_answer_goes_through_the_whole_bench_path_without_the_network() {
    let cases = load_cases();
    let bench = scenario::load();
    // (scénario, réponse du modèle) : un titre sur un projet vertical, une étiquette suivie.
    let answers = [
        (
            "wesur-titre-accroche",
            json!({"template": "hook_title", "params": {"text": "Trente assureurs comparés"},
                "message": "Titre posé."}),
        ),
        (
            "wesur-nom-suivi",
            json!({"template": "name_tag_tracked", "subject": "r5",
                "params": {"name": "Camille", "role": "Conseillère"}, "message": "Étiquette suivie."}),
        ),
        (
            "wesur-nom-suivi",
            json!({"template": "name_tag_tracked", "subject": "p1",
                "params": {"name": "Camille", "role": "Conseillère"}, "message": "Suivi p1."}),
        ),
        (
            "podcast-nom-gauche",
            json!({"template": "name_tag_tracked", "subject": "p1",
                "params": {"name": "Julien", "role": "cofondateur"}, "message": "Suivi p1."}),
        ),
        // Sans sujet cité : la personne nommée dans la demande (« de gauche ») est résolue par Rust.
        (
            "podcast-nom-gauche",
            json!({"template": "name_tag_tracked",
                "params": {"name": "Julien", "role": "cofondateur"}, "message": "Suivi."}),
        ),
    ];
    for (id, option) in answers {
        let case = cases
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("scénario {id} absent"));
        let media = match common::load_media(&bench, &media_ids(std::slice::from_ref(case))) {
            Ok(m) => m,
            Err(e) => {
                println!("médias du banc absents, test ignoré : {e}");
                return;
            }
        };
        let before = start_project(case, &media).unwrap();
        let sequence = before.active().unwrap();
        let expected = if case.vertical {
            (1080, 1920)
        } else {
            (1920, 1080)
        };
        assert_eq!((sequence.width, sequence.height), expected, "{id}");
        let host = EffectsHost {
            inner: BenchHost::new(before.clone(), &media, true),
        };
        let faces = FaceCache {
            host: &host,
            media: &media,
            cache: RefCell::new(BTreeMap::new()),
        };
        let template = option["template"].as_str().unwrap().to_string();
        let transport = Scripted {
            replies: RefCell::new(vec![choose(json!([option]))]),
        };
        let config = common::anthropic("claude-sonnet-5-5", "sk-test".into());
        let proposed = propose_and_check(case, 0, &config, &host, &faces, &before, &transport)
            .unwrap_or_else(|e| panic!("{id} : {e}"));
        assert_eq!(proposed.template, template, "{id}");
        let names: Vec<&str> = proposed.checks.iter().map(|c| c.name).collect();
        let mut wanted = vec![
            "in_selection",
            "text_off_faces",
            "text_in_safe_zone",
            "text_readable",
        ];
        if case.target != Target::None {
            wanted.push("subject_follows");
        }
        assert_eq!(names, wanted, "{id}");
        println!("{id} : {}", proposed.message);
        for c in &proposed.checks {
            println!(
                "   {} : {} ({})",
                c.name,
                if c.ok { "ok" } else { "échec" },
                c.detail
            );
        }
    }
}
