//! Commandes IPC appelées par le frontend. Les types TS sont générés (`just schema`).
//!
//! Toute modification du projet passe par `project::apply` (IPC `dispatch`, knowledge/02).
//! Ici : le transport (lecture, pause, seek), le viewer et les mesures.

use crate::import::import_and_append_with;
use crate::media_tasks::{MediaStatus, MediaTasks};
use crate::playback_quality::PlaybackQuality;
use crate::player::{PlaybackStats, Player};
use crate::project::{self, ProjectState};
use crate::{STARTED_AT, bench, memory};
use editor_core::Flicks;
use editor_core::ids::MediaId;
use editor_media::{AudioAnalysis, ProxyPolicy};
use editor_media::{MediaError, ProbeInfo};
use editor_render::ViewportRect;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::PathBuf;
use std::sync::OnceLock;
use tauri::{AppHandle, Manager, State};

static UI_READY_MS: OnceLock<f64> = OnceLock::new();

pub fn launch_to_ui_ready_ms() -> Option<f64> {
    UI_READY_MS.get().copied()
}

/// Rectangle du viewer en pixels **physiques** (pixels CSS × devicePixelRatio),
/// relatif au coin haut gauche de la zone client de la fenêtre.
#[derive(Debug, Clone, Copy, Deserialize, Type)]
pub struct ViewerRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct AppStats {
    pub playback: PlaybackStats,
    /// RAM totale (app + webview), en Mo.
    pub memory_mb: f64,
    /// Lancement à froid → UI interactive, en ms (budget : < 2000).
    pub launch_to_ui_ready_ms: Option<f64>,
}

/// Appelée une fois par le frontend quand l'UI est affichée et interactive.
#[tauri::command]
#[specta::specta]
pub fn ui_ready(app: AppHandle) {
    crate::native::show_main(&app);
    let elapsed = STARTED_AT
        .get()
        .map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
    if UI_READY_MS.set(elapsed).is_ok() {
        tracing::info!(ms = elapsed, "ui:ready");
        bench::start_if_requested(app);
    }
}

/// Ouvre un média : l'importe et le place à la fin de la séquence (une étape d'annulation).
/// Fichiers triés dans l'ordre du tournage (US-2.2), date de prise de vue des métadonnées ou,
/// à défaut, date de modification ; ordre gardé à égalité et pour un fichier illisible (en fin).
#[tauri::command]
#[specta::specta]
pub async fn sort_by_recording(paths: Vec<String>) -> Vec<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dated: Vec<(Option<i64>, String)> = paths
            .into_iter()
            .map(|p| (editor_media::recorded_at(std::path::Path::new(&p)), p))
            .collect();
        // Tri stable : `None` (illisible) passe après toutes les dates.
        dated.sort_by_key(|(date, _)| (date.is_none(), *date));
        dated.into_iter().map(|(_, p)| p).collect()
    })
    .await
    .unwrap_or_default()
}

/// Raccourci en attendant le panneau Médias et la timeline (M3), voir `import.rs`.
#[tauri::command]
#[specta::specta]
pub async fn open_media(path: String, app: AppHandle) -> Result<ProbeInfo, MediaError> {
    // Le probe et l'empreinte lisent le disque : hors du thread principal.
    let probe_path = PathBuf::from(&path);
    let (info, vector, fingerprint) = tauri::async_runtime::spawn_blocking(move || {
        // Même sonde que l'import du panneau Médias (un SVG garde son descriptif).
        let (info, vector) = crate::library::probe_for_import(&probe_path)?;
        let fingerprint = editor_media::fingerprint(&probe_path).map_err(|e| MediaError::Open {
            path: probe_path.clone(),
            message: e.to_string(),
        })?;
        Ok::<_, MediaError>((info, vector, fingerprint))
    })
    .await
    .map_err(|e| MediaError::Decode {
        message: e.to_string(),
    })??;

    let transaction = {
        let state = app.state::<ProjectState>();
        let editor = state.0.lock().unwrap_or_else(|p| p.into_inner());
        import_and_append_with(
            editor.project(),
            &path,
            &fingerprint,
            info.to_media_info(),
            vector,
        )
    };
    project::apply(&app, &transaction).map_err(|e| MediaError::Decode {
        message: e.to_string(),
    })?;
    Ok(info)
}

/// « Relier » un média hors ligne (menu contextuel du panneau Médias) : le média pointe vers le
/// fichier retrouvé, ses clips ne changent pas. Une seule étape d'annulation ; l'analyse repart.
#[tauri::command]
#[specta::specta]
pub async fn relink_media(media: MediaId, path: String, app: AppHandle) -> Result<(), MediaError> {
    // Le fichier doit être un média lisible : on le sonde avant de changer quoi que ce soit.
    let probe_path = PathBuf::from(&path);
    let fingerprint = tauri::async_runtime::spawn_blocking(move || {
        editor_media::probe(&probe_path)?;
        editor_media::fingerprint(&probe_path).map_err(|e| MediaError::Open {
            path: probe_path.clone(),
            message: e.to_string(),
        })
    })
    .await
    .map_err(|e| MediaError::Decode {
        message: e.to_string(),
    })??;
    let transaction = editor_core::Transaction {
        label: "history.relinkMedia".into(),
        origin: editor_core::Origin::User,
        commands: vec![editor_core::Command::RelinkMedia(
            editor_core::command::RelinkMedia {
                media,
                path,
                fingerprint,
            },
        )],
    };
    project::apply(&app, &transaction).map_err(|e| MediaError::Decode {
        message: e.to_string(),
    })?;
    Ok(())
}

/// Qualité de lecture du viewer (Auto, Pleine, 1/2, 1/4 ; 0.3). L'export utilise toujours
/// l'original (M4).
#[tauri::command]
#[specta::specta]
pub fn set_playback_quality(quality: PlaybackQuality, player: State<'_, Player>) {
    player.set_quality(quality);
}

/// Avant / après du nettoyage de la voix (US-7.2) : `true` = la lecture joue le son brut des clips
/// nettoyés, tant que le bouton est maintenu. Ni historique ni projet ; l'export ne le voit jamais.
#[tauri::command]
#[specta::specta]
pub fn set_clean_voice_bypass(bypass: bool, player: State<'_, Player>) {
    player.set_clean_voice_bypass(bypass);
}

/// Réglage Auto (défaut) / Toujours / Jamais de la génération des proxys.
#[tauri::command]
#[specta::specta]
pub fn set_proxy_policy(policy: ProxyPolicy, app: AppHandle) {
    let project = project::current_project(&app);
    app.state::<MediaTasks>().set_policy(policy, &project);
}

/// État des tâches de fond de chaque média (badges du panneau Médias).
#[tauri::command]
#[specta::specta]
pub fn get_media_statuses(tasks: State<'_, MediaTasks>) -> Vec<MediaStatus> {
    tasks.statuses()
}

/// Waveform et loudness d'un flux audio, `None` tant que l'analyse n'est pas terminée.
#[tauri::command]
#[specta::specta]
pub fn get_audio_analysis(
    media: MediaId,
    stream: u32,
    tasks: State<'_, MediaTasks>,
) -> Option<AudioAnalysis> {
    tasks.audio_analysis(&media, stream)
}

/// Déplace la tête de lecture (temps de la séquence).
#[tauri::command]
#[specta::specta]
pub fn seek(time: Flicks, player: State<'_, Player>) {
    player.seek(time);
}

#[tauri::command]
#[specta::specta]
pub fn play(player: State<'_, Player>) {
    player.play();
}

#[tauri::command]
#[specta::specta]
pub fn pause(player: State<'_, Player>) {
    player.pause();
}

/// Navette JKL : vitesse de lecture (1 = normale, 2, 4, 8, négatif = en arrière). Hors de 1,
/// le son se tait.
#[tauri::command]
#[specta::specta]
pub fn set_playback_rate(rate: f64, player: State<'_, Player>) {
    player.set_rate(rate);
}

/// Envoyée à chaque changement de taille ou de position du viewer dans l'UI.
#[tauri::command]
#[specta::specta]
pub fn set_viewer_rect(rect: ViewerRect, player: State<'_, Player>) {
    player.set_viewport(ViewportRect {
        x: rect.x as f32,
        y: rect.y as f32,
        width: rect.width as f32,
        height: rect.height as f32,
    });
}

/// Cadre de la séquence choisi dans l'UI (zoom et déplacement du viewer) et fond du viewer.
#[derive(Debug, Clone, Copy, Deserialize, Type)]
pub struct ViewerView {
    /// Cadre en pixels physiques, comme `ViewerRect`. `None` = ajusté au viewer.
    pub frame: Option<ViewerRect>,
    /// Fond autour du cadre (sRGB, 0 à 1) : la couleur du panneau, pas le noir de l'image.
    pub background: [f64; 3],
}

#[tauri::command]
#[specta::specta]
pub fn set_viewer_view(view: ViewerView, player: State<'_, Player>) {
    let frame = view.frame.map(|r| ViewportRect {
        x: r.x as f32,
        y: r.y as f32,
        width: r.width as f32,
        height: r.height as f32,
    });
    player.set_view(frame, view.background);
}

/// Position de lecture, interrogée à chaque image d'écran par la timeline pendant la
/// lecture : bien plus léger que `get_stats` (pas de mesure de la RAM).
#[derive(Debug, Clone, Serialize, Type)]
pub struct Playhead {
    pub seconds: f64,
    pub playing: bool,
    /// Part du cadre composée en ce moment (qualité de lecture, 0.3) : < 1 = lecture allégée.
    pub render_scale: f64,
}

#[tauri::command]
#[specta::specta]
pub fn get_playhead(player: State<'_, Player>) -> Playhead {
    let _span = tracing::trace_span!("ipc.get_playhead").entered();
    let stats = player.stats();
    Playhead {
        seconds: stats.position_seconds,
        playing: stats.playing,
        render_scale: stats.render_scale,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn get_stats(player: State<'_, Player>) -> Result<AppStats, ()> {
    let playback = player.stats();
    // Parcourir la liste des processus prend quelques ms : hors du thread principal.
    let memory_mb = tauri::async_runtime::spawn_blocking(memory::total_rss_mb)
        .await
        .unwrap_or(0.0);
    Ok(AppStats {
        playback,
        memory_mb,
        launch_to_ui_ready_ms: launch_to_ui_ready_ms(),
    })
}
