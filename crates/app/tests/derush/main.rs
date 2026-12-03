//! Banc du dérush (`bench/derush/`) : `editor_ai::derush::run` sur trois genres (rushes parlés,
//! podcast, live gaming), mesuré contre les moments qu'un humain a marqués une fois.
//!
//! - GRATUIT : les mesures (`marks.rs`, fonctions pures, testées sans réseau), la validité des
//!   scénarios et des fichiers de marques, et `derush_marks_from_project` (lit un projet Bobine où
//!   l'on a posé des plages « favori » avec F dans le moniteur source, écrit les marques).
//! - PAYANT (`#[ignore]`) : `derush_bench`, le dérush réel par scénario, le rapport et l'historique.
//!
//! ```sh
//! DERUSH_MARKS_PROJECT=~/montage.bobine just bench-derush-marks    # gratuit : écrit les marques
//! ANTHROPIC_API_KEY=… just bench-derush                            # payant
//! # DERUSH_ONLY=gaming,podcast  DERUSH_MAX_USD=2  DERUSH_REPEATS=1  DERUSH_WATCH=1 (modèle vidéo)
//! # DERUSH_VIDEO_MAX_USD=1  BOBINE_LIVE_MODEL=claude-sonnet-5-5
//! ```
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod marks;

// Le banc en duel fournit l'hôte (perception du banc), le juge et les projets de départ : inclus
// tels quels (le duel garde ses propres fichiers). Le code qu'on n'y utilise pas n'est pas une erreur.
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

use common::{BudgetTransport, env_f64, env_list, shell};
use editor_ai::derush::{self, DerushRequest};
use editor_core::apply_transaction;
use editor_core::model::{MediaRangeKind, Project};
use host::{BenchHost, BenchMedia};
use judge::Judge;
use marks::{Mark, Measures, Span, State};
use scenario::{StartProject, flicks_to_seconds, repo};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Un scénario : un genre de rush, ce que l'utilisateur en attend, les médias du banc en duel.
#[derive(Debug, Clone, Deserialize)]
struct Case {
    id: String,
    genre: String,
    /// L'intention donnée au dérush (comme dans le panneau).
    intent: String,
    media: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Cases {
    scenarios: Vec<Case>,
}

fn load_cases() -> Vec<Case> {
    let path = repo().join("bench/derush/scenarios.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?} : {e}"));
    serde_json::from_str::<Cases>(&text)
        .unwrap_or_else(|e| panic!("{path:?} : {e}"))
        .scenarios
}

fn marks_path(id: &str) -> PathBuf {
    repo().join(format!("bench/derush/marks/{id}.json"))
}

/// Les marques d'un scénario, `None` s'il n'y a pas encore de fichier.
fn load_marks(id: &str) -> Option<Result<Vec<Mark>, String>> {
    let text = std::fs::read_to_string(marks_path(id)).ok()?;
    Some(serde_json::from_str(&text).map_err(|e| format!("{id}.json : {e}")))
}

fn seconds(f: editor_core::Flicks) -> f64 {
    flicks_to_seconds(f)
}

/// Les plages des médias du scénario dans le projet après le dérush.
fn spans_of(project: &Project, media: &[String]) -> Vec<Span> {
    let mut out = Vec::new();
    for id in media {
        let Some(asset) = project.media.iter().find(|m| &m.id.0 == id) else {
            continue;
        };
        for r in &asset.ranges {
            let state = match r.kind {
                MediaRangeKind::Favorite => State::Kept,
                MediaRangeKind::Maybe => State::Maybe,
                _ => State::Rejected,
            };
            out.push(Span {
                media: id.clone(),
                from_s: seconds(r.start),
                to_s: seconds(r.end),
                state,
                group: r.group.clone(),
                label: r.label.clone(),
            });
        }
    }
    out.sort_by(|a, b| a.media.cmp(&b.media).then(a.from_s.total_cmp(&b.from_s)));
    out
}

/// Cadence de la première vidéo du scénario (pour les écarts en images).
fn fps_of(media: &BTreeMap<String, BenchMedia>, ids: &[String]) -> f64 {
    ids.iter()
        .filter_map(|id| media.get(id))
        .map(|m| m.info.fps)
        .find(|f| f.den > 0 && f.num > 0)
        .map_or(25.0, |f| f64::from(f.num) / f64::from(f.den))
}

/// Un dérush joué sur un scénario.
#[derive(Debug, Serialize)]
struct Row {
    id: String,
    genre: String,
    rep: usize,
    rush_minutes: f64,
    moments: usize,
    kept: usize,
    maybe: usize,
    rejected: usize,
    /// Modèle de langage et modèle vidéo, en dollars.
    usd: f64,
    video_usd: f64,
    seconds: f64,
    summary: String,
    error: Option<String>,
    /// Sans fichier de marques : pas de mesure, la liste des moments aide à marquer.
    measures: Option<Measures>,
    marks: Vec<Mark>,
    spans: Vec<Span>,
}

impl Row {
    fn usd_per_hour(&self) -> Option<f64> {
        (self.rush_minutes > 0.0).then(|| (self.usd + self.video_usd) / (self.rush_minutes / 60.0))
    }
}

/// Les plages qui touchent une marque perdue, pour comprendre pourquoi (écartée ? absente ?).
fn diagnosis(mark: &Mark, spans: &[Span]) -> String {
    let near: Vec<String> = spans
        .iter()
        .filter(|s| s.media == mark.media && s.to_s > mark.from_s && s.from_s < mark.to_s)
        .map(|s| {
            format!(
                "{} {}-{} « {} »",
                s.state.label(),
                marks::clock(s.from_s),
                marks::clock(s.to_s),
                s.label
            )
        })
        .collect();
    if near.is_empty() {
        "aucune plage".to_string()
    } else {
        near.join(" ; ")
    }
}

fn report(model: &str, date: &str, commit: &str, watch: bool, rows: &[Row]) -> String {
    let mut md = format!(
        "# Banc du dérush : {date} ({commit})\n\nModèle {model}, modèle vidéo {}. Objectif de rappel : {:.0} %.\n\n",
        if watch { "oui" } else { "non" },
        marks::RECALL_GOAL * 100.0
    );
    md.push_str("| Scénario | Rappel | Indispensables | Surplus | Prise | Bornes (i) | Moments g/v/é | Coût | $/h de rush | Temps |\n|---|---|---|---|---|---|---|---|---|---|\n");
    for r in rows {
        let m = r.measures.as_ref();
        let _ = writeln!(
            md,
            "| {} (r{}) | {} | {} | {} | {} | {} | {}/{}/{} | {:.3} $ (+ {:.3} $ vidéo) | {} | {:.0} s |",
            r.id,
            r.rep,
            m.map_or("sans marques".into(), |m| format!(
                "{} ({}/{})",
                marks::percent(m.recall),
                m.found,
                m.marked
            )),
            m.map_or("-".into(), |m| format!(
                "{} ({}/{})",
                marks::percent(m.must_recall),
                m.must_found,
                m.must_marked
            )),
            m.and_then(|m| m.surplus)
                .map_or("-".into(), |s| format!("×{s:.1}")),
            m.map_or("-".into(), |m| format!("{}/{}", m.takes_right, m.takes)),
            m.map_or("-".into(), |m| format!(
                "{} / {}",
                m.start_error_frames
                    .map_or("-".into(), |v| format!("{v:.0}")),
                m.end_error_frames.map_or("-".into(), |v| format!("{v:.0}"))
            )),
            r.kept,
            r.maybe,
            r.rejected,
            r.usd,
            r.video_usd,
            r.usd_per_hour().map_or("-".into(), |v| format!("{v:.2} $")),
            r.seconds,
        );
    }
    for r in rows {
        let _ = writeln!(md, "\n## {} (répétition {}) : {}\n", r.id, r.rep, r.genre);
        if let Some(e) = &r.error {
            let _ = writeln!(md, "Erreur : {e}");
            continue;
        }
        let _ = writeln!(md, "{}\n", r.summary);
        match &r.measures {
            Some(m) => {
                if m.missed.is_empty() {
                    md.push_str("Aucun moment marqué perdu.\n");
                } else {
                    md.push_str("Moments marqués perdus :\n\n");
                    for &i in &m.missed {
                        let k = &r.marks[i];
                        let _ = writeln!(
                            md,
                            "- {}{} {}-{} « {} » : {}",
                            if k.must { "(indispensable) " } else { "" },
                            k.media,
                            marks::clock(k.from_s),
                            marks::clock(k.to_s),
                            k.label,
                            diagnosis(k, &r.spans)
                        );
                    }
                }
            }
            None => {
                md.push_str(
                    "Pas de fichier de marques : voir bench/derush/README.md pour marquer. Moments du dérush, pour aider :\n\n",
                );
                for s in &r.spans {
                    let _ = writeln!(
                        md,
                        "- {} {}-{} : {} « {} »",
                        s.media,
                        marks::clock(s.from_s),
                        marks::clock(s.to_s),
                        s.state.label(),
                        s.label
                    );
                }
            }
        }
    }
    md
}

/// Moyenne pondérée par les marques : tous les scénarios mesurés, un seul chiffre pour l'historique.
fn history_line(
    model: &str,
    date: &str,
    commit: &str,
    watch: bool,
    rows: &[Row],
    only: bool,
) -> String {
    let measured: Vec<&Measures> = rows.iter().filter_map(|r| r.measures.as_ref()).collect();
    let sum = |f: &dyn Fn(&Measures) -> usize| measured.iter().map(|m| f(m)).sum::<usize>();
    let ratio = |part: usize, whole: usize| {
        (whole > 0).then(|| format!("{:.0} %", part as f64 / whole as f64 * 100.0))
    };
    let surplus: Vec<f64> = measured.iter().filter_map(|m| m.surplus).collect();
    let usd: f64 = rows.iter().map(|r| r.usd + r.video_usd).sum();
    let minutes: f64 = rows.iter().map(|r| r.rush_minutes).sum();
    let counts = |f: &dyn Fn(&Row) -> usize| rows.iter().map(f).sum::<usize>();
    format!(
        "| {date} | {commit} | {model} | {} | {} | {} | {} | {}/{}/{} | {usd:.2} $ | {} | {:.0} s | {} |\n",
        if watch { "oui" } else { "non" },
        ratio(sum(&|m| m.found), sum(&|m| m.marked)).unwrap_or("sans marques".into()),
        ratio(sum(&|m| m.must_found), sum(&|m| m.must_marked)).unwrap_or("-".into()),
        if surplus.is_empty() {
            "-".into()
        } else {
            format!("×{:.1}", surplus.iter().sum::<f64>() / surplus.len() as f64)
        },
        counts(&|r| r.kept),
        counts(&|r| r.maybe),
        counts(&|r| r.rejected),
        if minutes > 0.0 {
            format!("{:.2} $", usd / (minutes / 60.0))
        } else {
            "-".into()
        },
        rows.iter().map(|r| r.seconds).sum::<f64>(),
        if only { "partiel" } else { "complet" },
    )
}

const HISTORY_HEADER: &str = "# Historique du banc du dérush\n\nRappel global des moments marqués (objectif 95 %), indispensables retrouvés, surplus moyen (durée gardée ou à voir sur durée marquée), moments gardés/à voir/écartés, coût par heure de rush (objectif 0,30 $), temps d'analyse.\n\n| Date | Commit | Modèle | Vidéo | Rappel | Indispensables | Surplus | Moments g/v/é | Coût | $/h | Temps | Portée |\n|---|---|---|---|---|---|---|---|---|---|---|---|\n";

fn append_history(line: &str) {
    let path = repo().join("bench/derush/HISTORY.md");
    let mut text = std::fs::read_to_string(&path).unwrap_or_else(|_| HISTORY_HEADER.to_string());
    text.push_str(line);
    std::fs::write(path, text).unwrap();
}

/// PAYANT : le dérush réel sur chaque scénario, mesuré contre les marques.
#[test]
#[ignore = "payant : appelle Anthropic (ANTHROPIC_API_KEY), et Gemini avec DERUSH_WATCH=1"]
fn derush_bench() {
    let key = std::env::var("ANTHROPIC_API_KEY").expect("ANTHROPIC_API_KEY");
    let model =
        std::env::var("BOBINE_LIVE_MODEL").unwrap_or_else(|_| "claude-sonnet-5-5".to_string());
    let repeats = env_f64("DERUSH_REPEATS", 1.0).max(1.0) as usize;
    let cap = env_f64("DERUSH_MAX_USD", 2.0);
    let only = env_list("DERUSH_ONLY");
    // Le modèle vidéo a son propre plafond (jamais celui de Claude).
    let video = (std::env::var("DERUSH_WATCH").as_deref() == Ok("1"))
        .then(|| {
            let key = judge::key();
            if key.is_none() {
                println!("DERUSH_WATCH=1 sans clé Gemini : analyse locale seule");
            }
            key
        })
        .flatten()
        .map(|k| {
            let models =
                std::env::var("DUEL_JUDGE_MODEL").unwrap_or_else(|_| judge::DEFAULT_MODELS.into());
            Judge::new(k, &models, env_f64("DERUSH_VIDEO_MAX_USD", 1.0))
        });
    let watch = video.is_some();
    let cases: Vec<Case> = load_cases()
        .into_iter()
        .filter(|c| only.is_empty() || only.contains(&c.id))
        .collect();
    assert!(!cases.is_empty(), "aucun scénario pour {only:?}");

    let bench = scenario::load();
    let ids: Vec<String> = cases.iter().flat_map(|c| c.media.clone()).collect();
    let media = common::load_media(&bench, &ids).unwrap();
    let config = common::anthropic(&model, key);
    let transport = BudgetTransport::new(&model, cap);
    let date = shell("date", &["+%Y-%m-%d"]);
    let commit = shell("git", &["rev-parse", "--short", "HEAD"]);
    let stem = format!("{date}-{}-{commit}", shell("date", &["+%H%M%S"]));
    let out = repo().join("bench/derush/out");
    std::fs::create_dir_all(&out).unwrap();

    let mut rows: Vec<Row> = Vec::new();
    for case in &cases {
        println!("## {} ({}) : {}", case.id, case.genre, case.intent);
        let start = StartProject {
            timeline: Vec::new(),
            bin: case.media.clone(),
            transcribed: true,
        };
        let before = scenario::build_project(&start, &common::infos(&media), &|m| {
            common::words_of(&media, m)
        })
        .unwrap();
        let marks = match load_marks(&case.id) {
            Some(Ok(m)) => {
                marks::check_marks(&m, &case.media).unwrap_or_else(|e| panic!("{} : {e}", case.id));
                m
            }
            Some(Err(e)) => panic!("{e}"),
            None => {
                println!("   pas de marques pour {} : rapport sans rappel", case.id);
                Vec::new()
            }
        };
        let fps = fps_of(&media, &case.media);
        let rush_minutes: f64 = case
            .media
            .iter()
            .filter_map(|id| media.get(id))
            .map(|m| seconds(m.info.duration) / 60.0)
            .sum();
        for rep in 1..=repeats {
            let estimate = derush::estimate(&before, &case.media, watch);
            if transport.spent.get() + estimate > cap {
                println!(
                    "   répétition {rep} ignorée : {:.2} $ dépensés + {estimate:.2} $ prévus > plafond {cap:.2} $ (DERUSH_MAX_USD)",
                    transport.spent.get()
                );
                continue;
            }
            let mut host = BenchHost::new(before.clone(), &media, true);
            host.video = video.as_ref();
            let request = DerushRequest {
                media: case.media.clone(),
                intent: case.intent.clone(),
                language: "fr".into(),
                id_prefix: format!("dr{rep}"),
                watch,
            };
            let spent = transport.spent.get();
            let started = Instant::now();
            let result = derush::run(&config, &request, &host, &transport, &mut |step| {
                println!("   étape : {step}");
            });
            let elapsed = started.elapsed().as_secs_f64();
            let usd = transport.spent.get() - spent;
            let mut row = Row {
                id: case.id.clone(),
                genre: case.genre.clone(),
                rep,
                rush_minutes,
                moments: 0,
                kept: 0,
                maybe: 0,
                rejected: 0,
                usd,
                video_usd: 0.0,
                seconds: elapsed,
                summary: String::new(),
                error: None,
                measures: None,
                marks: marks.clone(),
                spans: Vec::new(),
            };
            match result {
                Ok(o) => {
                    row.moments = o.moments;
                    row.kept = o.kept;
                    row.maybe = o.maybe;
                    row.rejected = o.rejected;
                    row.video_usd = o.video_usd;
                    row.summary = o.summary.clone();
                    match apply_transaction(&before, &o.proposal.transaction) {
                        Ok(applied) => {
                            row.spans = spans_of(&applied.project, &case.media);
                            if !marks.is_empty() {
                                row.measures = Some(marks::measure(&marks, &row.spans, fps));
                            }
                        }
                        Err(e) => row.error = Some(format!("proposition inapplicable : {e}")),
                    }
                }
                Err(e) => row.error = Some(e),
            }
            println!(
                "   r{rep} : {} moments ({} gardés, {} à voir, {} écartés), rappel {}, {:.3} $, {:.0} s{}",
                row.moments,
                row.kept,
                row.maybe,
                row.rejected,
                marks::percent(row.measures.as_ref().and_then(|m| m.recall)),
                row.usd + row.video_usd,
                row.seconds,
                row.error
                    .as_ref()
                    .map_or(String::new(), |e| format!(", erreur : {e}"))
            );
            rows.push(row);
        }
    }
    let md = report(&model, &date, &commit, watch, &rows);
    std::fs::write(out.join(format!("{stem}.md")), &md).unwrap();
    std::fs::write(
        out.join(format!("{stem}.json")),
        serde_json::to_string_pretty(&serde_json::json!({
            "date": date, "commit": commit, "model": model, "watch": watch, "rows": rows,
        }))
        .unwrap(),
    )
    .unwrap();
    append_history(&history_line(
        &model,
        &date,
        &commit,
        watch,
        &rows,
        !only.is_empty(),
    ));
    println!(
        "\nDérush : {} passage(s), {:.2} $ de Claude + {:.2} $ de modèle vidéo ; rapport bench/derush/out/{stem}.md",
        rows.len(),
        transport.spent.get(),
        video.as_ref().map_or(0.0, |v| v.spent.get()),
    );
}

/// GRATUIT : lit un projet Bobine où l'on a posé des plages « favori » (F dans le moniteur source)
/// sur les médias du banc, et écrit `bench/derush/marks/<scénario>.json` (sans écraser un fichier
/// existant, sauf `DERUSH_MARKS_OVERWRITE=1`). Étiquette commençant par `!` : moment indispensable.
#[test]
#[ignore = "lit un projet Bobine marqué à la main (DERUSH_MARKS_PROJECT)"]
fn derush_marks_from_project() {
    let path =
        std::env::var("DERUSH_MARKS_PROJECT").expect("DERUSH_MARKS_PROJECT=<projet .bobine>");
    let project = editor_core::persist::load_project(Path::new(&path)).unwrap();
    let bench = scenario::load();
    let root = scenario::media_root();
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase());
    // L'id du banc d'un média du projet : même fichier (liens suivis), sinon même nom.
    let bench_id = |asset_path: &str| -> Option<String> {
        let theirs = Path::new(asset_path);
        bench.media.iter().find_map(|(id, file)| {
            let ours = root.join(&file.path);
            let same = (real(&ours).is_some() && real(&ours) == real(theirs))
                || stem(&ours) == stem(theirs);
            same.then(|| id.clone())
        })
    };
    let mut favorites: Vec<(String, f64, f64, String)> = Vec::new();
    for asset in &project.media {
        let Some(id) = bench_id(&asset.path) else {
            continue;
        };
        for r in &asset.ranges {
            if r.kind == MediaRangeKind::Favorite && !r.by_ai {
                favorites.push((
                    id.clone(),
                    seconds(r.start),
                    seconds(r.end),
                    r.label.clone(),
                ));
            }
        }
    }
    assert!(
        !favorites.is_empty(),
        "aucune plage favori posée à la main sur un média du banc dans {path}"
    );
    let overwrite = std::env::var("DERUSH_MARKS_OVERWRITE").as_deref() == Ok("1");
    let mut written = 0;
    for case in load_cases() {
        let mine: Vec<_> = favorites
            .iter()
            .filter(|f| case.media.contains(&f.0))
            .cloned()
            .collect();
        if mine.is_empty() {
            continue;
        }
        let marks = marks::marks_from_favorites(&mine);
        marks::check_marks(&marks, &case.media).unwrap();
        let json = serde_json::to_string_pretty(&marks).unwrap();
        let target = marks_path(&case.id);
        let must = marks.iter().filter(|m| m.must).count();
        println!(
            "{} : {} marques ({must} indispensables), {} s marquées",
            case.id,
            marks.len(),
            marks.iter().map(|m| m.to_s - m.from_s).sum::<f64>().round()
        );
        if target.exists() && !overwrite {
            println!(
                "   {target:?} existe déjà (ses réglages `take` seraient perdus) : DERUSH_MARKS_OVERWRITE=1 pour l'écraser. Marques lues :\n{json}"
            );
            continue;
        }
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, format!("{json}\n")).unwrap();
        println!("   écrit : {target:?}");
        written += 1;
    }
    println!("{written} fichier(s) de marques écrit(s)");
}

#[test]
fn every_derush_scenario_has_unique_ids_known_media_and_an_intent() {
    let bench = scenario::load();
    let mut seen = std::collections::BTreeSet::new();
    let cases = load_cases();
    assert!(cases.len() >= 3, "trois genres au moins");
    for c in &cases {
        assert!(seen.insert(c.id.clone()), "id en double : {}", c.id);
        assert!(!c.intent.trim().is_empty() && !c.genre.trim().is_empty());
        assert!(!c.media.is_empty(), "{} : aucun média", c.id);
        for m in &c.media {
            assert!(
                bench.media.contains_key(m),
                "{} : média {m} non déclaré dans bench/duel/scenarios.json",
                c.id
            );
        }
    }
}

#[test]
fn the_marks_files_that_exist_are_valid_for_their_scenario() {
    for c in load_cases() {
        match load_marks(&c.id) {
            None => {}
            Some(Err(e)) => panic!("{e}"),
            Some(Ok(m)) => marks::check_marks(&m, &c.media)
                .unwrap_or_else(|e| panic!("marks/{}.json : {e}", c.id)),
        }
    }
}

#[test]
fn the_report_without_marks_lists_the_moments_and_with_marks_explains_each_loss() {
    let spans = vec![
        Span {
            media: "a".into(),
            from_s: 10.0,
            to_s: 20.0,
            state: State::Rejected,
            group: None,
            label: "raté".into(),
        },
        Span {
            media: "a".into(),
            from_s: 30.0,
            to_s: 40.0,
            state: State::Kept,
            group: None,
            label: "bon".into(),
        },
    ];
    let marks = vec![Mark {
        media: "a".into(),
        from_s: 11.0,
        to_s: 19.0,
        label: "le mot clé".into(),
        must: true,
        take: false,
    }];
    let row = |with_marks: bool| Row {
        id: "s".into(),
        genre: "g".into(),
        rep: 1,
        rush_minutes: 1.0,
        moments: 2,
        kept: 1,
        maybe: 0,
        rejected: 1,
        usd: 0.02,
        video_usd: 0.0,
        seconds: 12.0,
        summary: "2 moments".into(),
        error: None,
        measures: with_marks.then(|| marks::measure(&marks, &spans, 25.0)),
        marks: if with_marks {
            marks.clone()
        } else {
            Vec::new()
        },
        spans: spans.clone(),
    };
    let without = report("m", "2026-12-03", "abc", false, &[row(false)]);
    assert!(without.contains("sans marques") && without.contains("a 0:30-0:40 : gardé « bon »"));
    let with = report("m", "2026-12-03", "abc", false, &[row(true)]);
    assert!(
        with.contains("(indispensable) a 0:11-0:19 « le mot clé » : écarté 0:10-0:20 « raté »")
    );
    assert!(with.contains("0 % (0/1)"), "{with}");
    let line = history_line("m", "2026-12-03", "abc", false, &[row(true)], true);
    assert!(
        line.contains("| 0 % |") && line.contains("partiel"),
        "{line}"
    );
}
