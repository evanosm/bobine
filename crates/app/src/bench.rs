//! Mode bench (`just bench`) : l'app se pilote seule, mesure les budgets de knowledge/01 et
//! knowledge/03, écrit un JSON puis se ferme.
//!
//! Variables d'environnement :
//! - `EDITOR_BENCH_FILE` : vidéo à lire (active le mode bench) ;
//! - `EDITOR_BENCH_SCENARIO` : `single` (défaut, une piste) ou `multitrack` (3 pistes vidéo
//!   empilées avec transform et opacité + 2 pistes audio, critère de knowledge/03) ;
//!   ou `scrub` (les pistes de `multitrack`, puis 200 seeks rapides comme une souris qui
//!   glisse sur la timeline : RAM stable, délai d'affichage après seek) ;
//!   ou `sync` (le fichier répété 5 fois bout à bout, lu en entier : synchro A/V après 5 min) ;
//!   ou `text` (V3, critère du spike du moteur de texte : séquence 1080×1920, la vidéo dessous,
//!   un texte de 4 mots en pop mot par mot, contour 8 px et ombre, un nouveau toutes les secondes) ;
//!   ou `retime` (V4 : la vidéo coupée en trois, premier morceau à 200 %, fondus
//!   enchaînés entre les morceaux et fondu de sortie, lue avec les proxys) ;
//!   ou `motion` (V7 : la vidéo dessous, 10 textes animés sur 10 pistes, à l'échelle et à la
//!   rotation animées) ;
//!   ou `shapes` (0.6-B : la vidéo dessous, 10 formes sur 10 pistes, trim path et taille animés
//!   donc redessinées à chaque image, rotation continue et tremblement) ;
//! - `EDITOR_BENCH_MUSIC` : son de la 2e piste audio en `multitrack` ;
//! - `EDITOR_BENCH_QUALITY` : qualité de lecture du viewer (`auto` par défaut, `full`, `half`,
//!   `quarter` ; 0.3) ;
//! - `EDITOR_BENCH_PROXIES=wait` : attendre les proxys avant de lire, quel que soit le scénario ;
//! - `EDITOR_BENCH_SECONDS` : durée de lecture, 60 par défaut ;
//! - `EDITOR_BENCH_OUT` : fichier de sortie, `bench/out/bench.json` par défaut.

use crate::commands::launch_to_ui_ready_ms;
use crate::import::import_and_append;
use crate::media_tasks::{MediaTasks, TaskState};
use crate::memory;
use crate::player::{PlaybackStats, Player};
use crate::project::{self, ProjectState, refresh_player};
use editor_core::command::{
    AddClip, AddTrack, DeleteClips, ImportMedia, ImportedAsset, SetClipProp, SetKeyframe,
    SetMediaInfo, UnlinkClips,
};
use editor_core::ids::{ClipId, MediaId, TrackId};
use editor_core::model::{Easing, PropPath, PropValue, TrackKind, Vec2};
use editor_core::{Command, Flicks, Origin, Transaction};
use serde::Serialize;
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[derive(Serialize)]
struct BenchReport {
    os: &'static str,
    scenario: String,
    file: String,
    seconds: u64,
    launch_to_ui_ready_ms: Option<f64>,
    idle_memory_mb: f64,
    playback_memory_mb: f64,
    /// Temps de génération des proxys (scénario `scrub`).
    proxy_generation_seconds: Option<f64>,
    playback: PlaybackStats,
    budgets: Budgets,
}

/// `true` = budget tenu.
#[derive(Serialize)]
struct Budgets {
    launch_under_2s: bool,
    /// Budget relevé à 550 Mo sous Windows (décision du 2026-11-17), 300 Mo ailleurs.
    idle_memory_within_budget: bool,
    zero_dropped_frames: bool,
}

pub fn start_if_requested(app: AppHandle) {
    let Ok(file) = std::env::var("EDITOR_BENCH_FILE") else {
        return;
    };
    let env = |key: &str| std::env::var(key).ok();
    let scenario = env("EDITOR_BENCH_SCENARIO").unwrap_or_else(|| "single".into());
    let music = env("EDITOR_BENCH_MUSIC");
    let seconds = env("EDITOR_BENCH_SECONDS")
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let out = env("EDITOR_BENCH_OUT").unwrap_or_else(|| "bench/out/bench.json".into());
    tracing::info!(file, scenario, seconds, out, "mode bench");

    std::thread::spawn(move || {
        let mut proxy_seconds = None;
        // Laisse l'UI se stabiliser avant de mesurer la RAM « au repos, projet vide ».
        std::thread::sleep(Duration::from_secs(3));
        let idle_memory_mb = memory::total_rss_mb();

        let built = match scenario.as_str() {
            "multitrack" | "scrub" => build_multitrack(&app, &file, music.as_deref()),
            "sync" => (0..5).try_for_each(|_| build_single(&app, &file)),
            "text" => build_single(&app, &file).and_then(|()| build_text(&app, seconds)),
            "retime" => build_single(&app, &file).and_then(|()| build_retime(&app)),
            "motion" => build_single(&app, &file).and_then(|()| build_motion(&app, seconds)),
            "shapes" => build_single(&app, &file).and_then(|()| build_shapes(&app, seconds)),
            "camera" => build_single(&app, &file)
                .and_then(|()| build_motion(&app, seconds))
                .and_then(|()| build_camera(&app, seconds)),
            _ => build_single(&app, &file),
        };
        if let Err(e) = built {
            tracing::error!(error = %e, "construction du scénario impossible");
            app.exit(1);
            return;
        }
        // Le temps que les décodeurs livrent leur première frame.
        std::thread::sleep(Duration::from_secs(1));
        let player = app.state::<Player>();
        if let Some(quality) = env("EDITOR_BENCH_QUALITY") {
            match serde_json::from_value(serde_json::Value::String(quality.clone())) {
                Ok(quality) => player.set_quality(quality),
                Err(_) => tracing::warn!(quality, "qualité de lecture inconnue"),
            }
        }
        let wait_proxies = env("EDITOR_BENCH_PROXIES").is_some_and(|v| v == "wait");
        if scenario == "multitrack" || scenario == "retime" || (wait_proxies && scenario != "scrub")
        {
            // knowledge/03 : « lue sans frame perdue avec les proxys ».
            proxy_seconds = wait_for_proxies(&app, Duration::from_secs(300));
            refresh_player(&app);
            std::thread::sleep(Duration::from_secs(1));
        }
        if scenario == "scrub" {
            // Le critère « scrubbing < 50 ms » porte sur les proxys : on attend qu'ils soient prêts.
            proxy_seconds = wait_for_proxies(&app, Duration::from_secs(300));
            refresh_player(&app);
            std::thread::sleep(Duration::from_secs(1));
            scrub(&player, seconds);
        } else {
            player.play();
            std::thread::sleep(Duration::from_secs(seconds));
        }
        let playback_memory_mb = memory::total_rss_mb();
        let playback = player.stats();
        player.pause();

        let launch = launch_to_ui_ready_ms();
        let idle_budget = if cfg!(windows) { 550.0 } else { 300.0 };
        let report = BenchReport {
            os: std::env::consts::OS,
            scenario,
            file,
            seconds,
            launch_to_ui_ready_ms: launch,
            idle_memory_mb,
            playback_memory_mb,
            proxy_generation_seconds: proxy_seconds,
            budgets: Budgets {
                launch_under_2s: launch.is_some_and(|ms| ms < 2000.0),
                idle_memory_within_budget: idle_memory_mb < idle_budget,
                zero_dropped_frames: playback.dropped_frames == 0
                    && playback.late_frames == 0
                    && playback.presented_frames > 0,
            },
            playback,
        };
        match write_report(&out, &report) {
            Ok(()) => tracing::info!(out, "rapport de bench écrit"),
            Err(e) => tracing::error!(error = %e, "écriture du rapport impossible"),
        }
        app.exit(0);
    });
}

/// Scrubbing sur les `seconds` premières secondes : seeks isolés puis glissement rapide,
/// puis une pause pour laisser le dernier seek s'afficher.
fn scrub(player: &Player, seconds: u64) {
    let span = Flicks::from_seconds(seconds as i64).0;
    // 1. Seeks isolés (clics, flèches), espacés de 250 ms : chacun doit s'afficher.
    for i in 0..30i64 {
        player.seek(Flicks((i * 7919 % 30) * span / 30));
        std::thread::sleep(Duration::from_millis(250));
    }
    // 2. Glissement rapide : un seek par image d'écran, aller-retour.
    for i in 0..200i64 {
        let phase = (i % 100) * span / 100;
        let position = if (i / 100) % 2 == 0 {
            phase
        } else {
            span - phase
        };
        player.seek(Flicks(position));
        std::thread::sleep(Duration::from_millis(16));
    }
    std::thread::sleep(Duration::from_secs(2));
}

/// Attend que tous les proxys demandés soient prêts. Renvoie le temps d'attente.
fn wait_for_proxies(app: &AppHandle, timeout: Duration) -> Option<f64> {
    let started = std::time::Instant::now();
    while started.elapsed() < timeout {
        let statuses = app.state::<MediaTasks>().statuses();
        let busy = statuses
            .iter()
            .any(|s| matches!(s.proxy, TaskState::Pending | TaskState::Running { .. }));
        if !statuses.is_empty() && !busy {
            return Some(started.elapsed().as_secs_f64());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    None
}

fn probe(file: &str) -> anyhow::Result<(editor_core::model::MediaInfo, String)> {
    let path = std::path::Path::new(file);
    let info = editor_media::probe(path)?.to_media_info();
    let fingerprint = editor_media::fingerprint(path)?;
    Ok((info, fingerprint))
}

fn apply(app: &AppHandle, label: &str, commands: Vec<Command>) -> anyhow::Result<()> {
    let tx = Transaction {
        label: label.into(),
        origin: Origin::User,
        commands,
    };
    project::apply(app, &tx)?;
    Ok(())
}

/// Une vidéo seule, comme au M0.
fn build_single(app: &AppHandle, file: &str) -> anyhow::Result<()> {
    let (info, fingerprint) = probe(file)?;
    let tx = {
        let state = app.state::<ProjectState>();
        let editor = state.0.lock().unwrap_or_else(|p| p.into_inner());
        import_and_append(editor.project(), file, &fingerprint, info)
    };
    project::apply(app, &tx)?;
    Ok(())
}

/// V4 : vitesse et transitions dans la lecture réelle. La vidéo (et son son)
/// est coupée à 8 s et 16 s : le premier morceau à 200 %,
/// un fondu enchaîné à chaque coupe, un fondu de sortie à la fin.
fn build_retime(app: &AppHandle) -> anyhow::Result<()> {
    use editor_core::command::{AddTransition, FadeChange, SetClipFade, SetClipSpeed, SplitClip};
    use editor_core::ids::TransitionId;
    use editor_core::transitions::TransitionKind;
    let first = {
        let state = app.state::<ProjectState>();
        let editor = state.0.lock().unwrap_or_else(|p| p.into_inner());
        editor
            .project()
            .active()
            .and_then(|s| s.tracks.iter().find(|t| t.kind == TrackKind::Video))
            .and_then(|t| t.clips.iter().next().map(|c| c.id.clone()))
            .ok_or_else(|| anyhow::anyhow!("pas de clip vidéo"))?
    };
    let (second, third) = (ClipId::new("bench-r2"), ClipId::new("bench-r3"));
    let split = |clip: &ClipId, at: i64, new_id: &ClipId| {
        Command::SplitClip(SplitClip {
            clip: clip.clone(),
            at: Flicks::from_seconds(at),
            new_id: new_id.clone(),
        })
    };
    apply(
        app,
        "Bench : coupes",
        vec![split(&first, 8, &second), split(&second, 16, &third)],
    )?;
    apply(
        app,
        "Bench : vitesse",
        vec![Command::SetClipSpeed(SetClipSpeed {
            clips: vec![first.clone()],
            rate: 2.0,
            ripple: true,
        })],
    )?;
    let transition = |id: &str, clip: &ClipId| {
        Command::AddTransition(AddTransition {
            id: TransitionId::new(id),
            clip: clip.clone(),
            kind: TransitionKind::Crossfade,
            duration: Some(Flicks::from_seconds(1)),
            direction: None,
            easing: None,
            with_audio: None,
        })
    };
    apply(
        app,
        "Bench : transitions et fondu",
        vec![
            transition("bench-t1", &first),
            transition("bench-t2", &second),
            Command::SetClipFade(SetClipFade {
                clips: vec![third],
                fade_in: None,
                fade_out: Some(FadeChange {
                    duration: Flicks::from_seconds(2),
                    curve: None,
                }),
            }),
        ],
    )
}

/// V3 : le critère du spike du moteur de texte, dans l'app. Format vertical 1080×1920, puis un
/// titre de 4 mots par seconde, révélé mot par mot en pop sur 0,5 s (le texte est donc redessiné
/// à chaque image pendant la moitié du temps), contour 8 px et ombre portée.
fn build_text(app: &AppHandle, seconds: u64) -> anyhow::Result<()> {
    use editor_core::command::ConformStrategy;
    use editor_core::command::{AddTextClip, SetSequenceSettings};
    use editor_core::graphics::{RevealEffect, ShadowStyle, StrokeStyle, TextStylePatch};
    let track = TrackId::new("bench-text");
    let mut commands = vec![
        Command::SetSequenceSettings(SetSequenceSettings {
            width: Some(1080),
            height: Some(1920),
            fps: None,
            auto_settings: None,
            conform: Some(ConformStrategy::Fill),
            micro_fades: None,
        }),
        Command::AddTrack(AddTrack {
            id: track.clone(),
            kind: TrackKind::Video,
            index: Some(0),
            name: None,
        }),
    ];
    let style = TextStylePatch {
        font_family: Some("Montserrat".into()),
        font_weight: Some(900),
        font_size: Some(130.0),
        uppercase: Some(true),
        max_width: Some(1000.0),
        reveal_effect: Some(RevealEffect::Pop),
        stroke: Some(StrokeStyle {
            enabled: true,
            color: "#000000".into(),
            width: 8.0,
        }),
        shadow: Some(ShadowStyle {
            enabled: true,
            color: "#00000099".into(),
            offset: Vec2 { x: 0.0, y: 6.0 },
            blur: 8.0,
        }),
        ..Default::default()
    };
    for n in 0..seconds {
        let id = ClipId::new(format!("bench-text-{n}"));
        commands.push(Command::AddTextClip(AddTextClip {
            id: id.clone(),
            track: track.clone(),
            at: Flicks::from_seconds(n as i64),
            duration: Some(Flicks::from_seconds(1)),
            text: format!("mot {n} en pop"),
            style: Some(style.clone()),
            position: Some(Vec2 { x: 0.0, y: 280.0 }),
            mode: None,
        }));
        for (time, value) in [
            (Flicks::ZERO, 0.0),
            (Flicks(Flicks::from_seconds(1).0 / 2), 1.0),
        ] {
            commands.push(Command::SetKeyframe(SetKeyframe {
                clip: id.clone(),
                prop: PropPath::TextReveal,
                time,
                value: PropValue::Number(value),
                easing: Some(Easing::Linear),
            }));
        }
    }
    apply(app, "Bench : texte animé", commands)
}

/// V7 : « 1080p, 10 calques animés à 60 fps ». Dix textes sur dix pistes au-dessus de la vidéo,
/// chacun avec une échelle et une rotation animées.
fn build_motion(app: &AppHandle, seconds: u64) -> anyhow::Result<()> {
    use editor_core::command::AddTextClip;
    let duration = Flicks::from_seconds(seconds.max(1) as i64);
    let mut commands = Vec::new();
    for n in 0..10 {
        let track = TrackId::new(format!("bench-motion-track-{n}"));
        let id = ClipId::new(format!("bench-motion-{n}"));
        let angle = n as f32 / 10.0 * std::f32::consts::TAU;
        commands.push(Command::AddTrack(AddTrack {
            id: track.clone(),
            kind: TrackKind::Video,
            index: Some(0),
            name: None,
        }));
        commands.push(Command::AddTextClip(AddTextClip {
            id: id.clone(),
            track,
            at: Flicks::ZERO,
            duration: Some(duration),
            text: "BENCH".into(),
            style: None,
            position: Some(Vec2 {
                x: 350.0 * angle.cos(),
                y: 300.0 * angle.sin(),
            }),
            mode: None,
        }));
        for (time, scale, rotation) in [(Flicks::ZERO, 0.3, 0.0), (duration, 0.6, 360.0)] {
            for (prop, value) in [(PropPath::Scale, scale), (PropPath::Rotation, rotation)] {
                commands.push(Command::SetKeyframe(SetKeyframe {
                    clip: id.clone(),
                    prop,
                    time,
                    value: PropValue::Number(value),
                    easing: None,
                }));
            }
        }
    }
    apply(app, "Bench : mouvement 2D", commands)
}

/// 0.6-B : « 10 formes animées en 1080p tiennent dans l'image à 60 i/s » (plan 0.6 §4). Dix formes
/// sur dix pistes au-dessus de la vidéo : trim path et rayon animés (redessinées à chaque image),
/// rotation continue et tremblement (comportements).
fn build_shapes(app: &AppHandle, seconds: u64) -> anyhow::Result<()> {
    use editor_core::behaviors::{AddBehavior, BehaviorKind};
    use editor_core::command::AddShape;
    use editor_core::ids::BehaviorId;
    use editor_core::model::Animatable;
    use editor_core::shapes::{
        LineCap, LineJoin, ShapeGeometry, ShapePaint, ShapeSource, ShapeStroke, TrimPath,
    };
    let duration = Flicks::from_seconds(seconds.max(1) as i64);
    let mut commands = Vec::new();
    for n in 0..10 {
        let track = TrackId::new(format!("bench-shape-{n}"));
        let id = ClipId::new(format!("bench-shape-clip-{n}"));
        let angle = n as f32 / 10.0 * std::f32::consts::TAU;
        commands.push(Command::AddTrack(AddTrack {
            id: track.clone(),
            kind: TrackKind::Video,
            index: Some(0),
            name: None,
        }));
        let geometry = if n % 2 == 0 {
            ShapeGeometry::Star {
                points: 5,
                radius: Animatable::Static(160.0),
                inner_radius: Animatable::Static(70.0),
            }
        } else {
            ShapeGeometry::Polygon {
                sides: 6,
                radius: Animatable::Static(140.0),
            }
        };
        commands.push(Command::AddShape(AddShape {
            id: id.clone(),
            track,
            at: Flicks::ZERO,
            duration: Some(duration),
            shape: ShapeSource {
                geometry,
                fill: Some(ShapePaint::Solid {
                    color: "#E5484DCC".into(),
                }),
                stroke: Some(ShapeStroke {
                    paint: ShapePaint::Solid {
                        color: "#FFFFFF".into(),
                    },
                    width: Animatable::Static(10.0),
                    join: LineJoin::Round,
                    cap: LineCap::Round,
                }),
                trim: TrimPath::default(),
            },
            position: Some(Vec2 {
                x: 600.0 * angle.cos(),
                y: 330.0 * angle.sin(),
            }),
            mode: None,
        }));
        for (time, trim, radius) in [(Flicks::ZERO, 0.0, 100.0), (duration, 1.0, 180.0)] {
            for (prop, value) in [(PropPath::TrimEnd, trim), (PropPath::ShapeRadius, radius)] {
                commands.push(Command::SetKeyframe(SetKeyframe {
                    clip: id.clone(),
                    prop,
                    time,
                    value: PropValue::Number(value),
                    easing: Some(Easing::Linear),
                }));
            }
        }
        for (behavior, kind) in [
            ("spin", BehaviorKind::Spin),
            ("wiggle", BehaviorKind::Wiggle),
        ] {
            commands.push(Command::AddBehavior(AddBehavior {
                clips: vec![id.clone()],
                behavior: BehaviorId::new(format!("{behavior}-{n}")),
                kind,
                params: Default::default(),
            }));
        }
    }
    apply(app, "Bench : formes animées", commands)
}

/// knowledge/03 : « 3 pistes vidéo 4K + 2 pistes audio ». La même vidéo sur 3 pistes, les deux
/// du dessus réduites, décalées et semi-transparentes, avec un zoom animé sur celle du dessous :
/// chaque frame affichée compose donc 3 calques 4K. Son : la vidéo (A1) et une musique (A2).
fn build_multitrack(app: &AppHandle, file: &str, music: Option<&str>) -> anyhow::Result<()> {
    let (info, fingerprint) = probe(file)?;
    let video = MediaId::new("bench-video");
    let seq_tracks: Vec<TrackId> = {
        let state = app.state::<ProjectState>();
        let editor = state.0.lock().unwrap_or_else(|p| p.into_inner());
        editor
            .project()
            .active()
            .map(|s| s.tracks.iter().map(|t| t.id.clone()).collect())
            .unwrap_or_default()
    };
    let v1 = seq_tracks.first().cloned().unwrap_or(TrackId::new("v1"));
    let (v2, v3, a2) = (
        TrackId::new("bench-v2"),
        TrackId::new("bench-v3"),
        TrackId::new("bench-a2"),
    );
    let track = |id: &TrackId, kind, index| {
        Command::AddTrack(AddTrack {
            id: id.clone(),
            kind,
            index,
            name: None,
        })
    };
    let clip = |id: &str, media: &MediaId, track: &TrackId| {
        Command::AddClip(AddClip {
            id: ClipId::new(id),
            media: media.clone(),
            track: track.clone(),
            at: Flicks::ZERO,
            source_in: None,
            duration: None,
            mode: None,
        })
    };
    let prop = |clip: &str, prop, value| {
        Command::SetClipProp(SetClipProp {
            clip: ClipId::new(clip),
            prop,
            value,
        })
    };
    // Le son des copies du dessus est retiré : seule la vidéo du bas garde le sien (A1).
    let drop_audio = |clip: &str| {
        vec![
            Command::UnlinkClips(UnlinkClips {
                clips: vec![ClipId::new(clip)],
            }),
            Command::DeleteClips(DeleteClips {
                clips: vec![ClipId::new(format!("{clip}.a1"))],
                ripple: false,
            }),
        ]
    };

    let mut commands = vec![
        Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: video.clone(),
                path: file.into(),
                fingerprint,
            }],
        }),
        Command::SetMediaInfo(SetMediaInfo {
            media: video.clone(),
            info,
        }),
        track(&v2, TrackKind::Video, Some(0)),
        track(&v3, TrackKind::Video, Some(0)),
        track(&a2, TrackKind::Audio, None),
        clip("bench-c1", &video, &v1),
        clip("bench-c2", &video, &v2),
    ];
    commands.extend(drop_audio("bench-c2"));
    commands.push(clip("bench-c3", &video, &v3));
    commands.extend(drop_audio("bench-c3"));
    commands.extend([
        prop("bench-c2", PropPath::Scale, PropValue::Number(0.5)),
        prop(
            "bench-c2",
            PropPath::Position,
            PropValue::Vec2(Vec2 {
                x: -900.0,
                y: -500.0,
            }),
        ),
        prop("bench-c2", PropPath::Opacity, PropValue::Number(0.8)),
        prop("bench-c3", PropPath::Scale, PropValue::Number(0.35)),
        prop(
            "bench-c3",
            PropPath::Position,
            PropValue::Vec2(Vec2 {
                x: 1100.0,
                y: 600.0,
            }),
        ),
        prop("bench-c3", PropPath::Rotation, PropValue::Number(8.0)),
    ]);
    // Zoom lent de 100 à 110 % sur la piste du bas (keyframes, comme dans la démo M7).
    for (seconds, scale) in [(0, 1.0), (60, 1.1)] {
        commands.push(Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("bench-c1"),
            prop: PropPath::Scale,
            time: Flicks::from_seconds(seconds),
            value: PropValue::Number(scale),
            easing: Some(Easing::EaseInOut),
        }));
    }
    apply(app, "Bench : 3 pistes vidéo", commands)?;

    if let Some(music) = music {
        let (info, fingerprint) = probe(music)?;
        let media = MediaId::new("bench-music");
        apply(
            app,
            "Bench : musique",
            vec![
                Command::ImportMedia(ImportMedia {
                    assets: vec![ImportedAsset {
                        id: media.clone(),
                        path: music.into(),
                        fingerprint,
                    }],
                }),
                Command::SetMediaInfo(SetMediaInfo {
                    media: media.clone(),
                    info,
                }),
                clip("bench-music-clip", &media, &a2),
                prop(
                    "bench-music-clip",
                    PropPath::VolumeDb,
                    PropValue::Number(-20.0),
                ),
            ],
        )?;
    }
    Ok(())
}

fn write_report(path: &str, report: &BenchReport) -> anyhow::Result<()> {
    let path = PathBuf::from(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, serde_json::to_string_pretty(report)?)?;
    Ok(())
}

/// 0.6-C : une caméra animée (travelling, zoom, roulis) posée au-dessus de la vidéo et des 10
/// calques animés de `build_motion` : chaque image passe tout le monde par le repère de la caméra.
fn build_camera(app: &AppHandle, seconds: u64) -> anyhow::Result<()> {
    use editor_core::camera::AddCamera;
    let duration = Flicks::from_seconds(seconds.max(1) as i64);
    let id = ClipId::new("bench-camera");
    let track = TrackId::new("bench-camera-track");
    let mut commands = vec![
        Command::AddTrack(AddTrack {
            id: track.clone(),
            kind: TrackKind::Video,
            index: Some(0),
            name: None,
        }),
        Command::AddCamera(AddCamera {
            id: id.clone(),
            track,
            at: Flicks::ZERO,
            duration: Some(duration),
        }),
    ];
    let point = |x, y| PropValue::Vec2(Vec2 { x, y });
    let keys = [
        (PropPath::Position, point(-200.0, 0.0), point(200.0, -80.0)),
        (
            PropPath::Scale,
            PropValue::Number(1.0),
            PropValue::Number(1.6),
        ),
        (
            PropPath::Rotation,
            PropValue::Number(-4.0),
            PropValue::Number(6.0),
        ),
    ];
    for (prop, from, to) in keys {
        for (time, value) in [(Flicks::ZERO, from), (duration, to)] {
            commands.push(Command::SetKeyframe(SetKeyframe {
                clip: id.clone(),
                prop: prop.clone(),
                time,
                value,
                easing: None,
            }));
        }
    }
    apply(app, "Bench : caméra 2D", commands)
}
