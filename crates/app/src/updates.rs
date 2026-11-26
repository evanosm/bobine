//! Mises à jour automatiques (M7, knowledge/07) avec `tauri-plugin-updater`.
//!
//! - Vérification en arrière-plan quelques secondes après le lancement (jamais pendant le
//!   démarrage), puis toutes les 24 h. Hors ligne ou endpoint muet : échec silencieux, une
//!   ligne dans les logs.
//! - Téléchargement en arrière-plan avec progression. La SIGNATURE est vérifiée par le plugin
//!   (clé publique dans `tauri.conf.json`) : un paquet falsifié est refusé.
//! - On ne redémarre JAMAIS sans action de l'utilisateur. Avant : le projet est enregistré,
//!   et l'installation est refusée pendant un export.
//! - La requête ne contient que la version, l'OS et l'architecture (URL de l'endpoint).

use crate::export_queue::ExportQueue;
use crate::project;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};
use tauri_specta::Event;

/// Délai avant la première vérification : le lancement reste dans son budget (knowledge/01).
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(5);
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Dépôt GitHub des releases (`owner/repo`), posé par la CI de release. Absent en développement :
/// aucune vérification (endpoints vides dans `tauri.conf.json`).
const RELEASE_REPO: Option<&str> = option_env!("BOBINE_RELEASE_REPO");

/// `latest.json` du canal (V10). Stable : la dernière release publiée (GitHub n'y compte pas les
/// préversions). Bêta : la release fixe `beta-channel`, que la CI met à jour à CHAQUE version,
/// stable comprise : un testeur bêta reçoit aussi les versions stables plus récentes.
pub fn channel_endpoint(repo: &str, channel: &str) -> String {
    if channel == "beta" {
        format!("https://github.com/{repo}/releases/download/beta-channel/latest.json")
    } else {
        format!("https://github.com/{repo}/releases/latest/download/latest.json")
    }
}

/// Réglages des mises à jour (`updates.json` du dossier de config).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct UpdateSettings {
    /// Vérification automatique (activée par défaut).
    pub auto_check: bool,
    /// Canal : `stable` ou `beta` (V10, testeurs de l'early access).
    pub channel: String,
    /// Version que l'utilisateur a choisi d'ignorer.
    pub ignored_version: Option<String>,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings {
            auto_check: true,
            channel: "stable".into(),
            ignored_version: None,
        }
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::paths::config_dir(app)?.join("updates.json"))
}

fn load_settings(app: &AppHandle) -> UpdateSettings {
    settings_path(app)
        .ok()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn write_settings(app: &AppHandle, settings: &UpdateSettings) -> Result<(), String> {
    let path = settings_path(app)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| e.to_string())
}

/// Où en est la mise à jour.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    /// Vérification demandée par l'utilisateur, aucune mise à jour.
    UpToDate,
    Downloading {
        version: String,
        notes: Option<String>,
        /// 0 à 1, `None` si la taille est inconnue.
        progress: Option<f64>,
    },
    /// Téléchargée et vérifiée : prête à installer au redémarrage.
    Ready {
        version: String,
        notes: Option<String>,
    },
    Failed {
        message: String,
    },
}

/// Changement d'état, envoyé à l'UI. `manual` : vérification demandée par l'utilisateur
/// (l'UI affiche alors aussi « à jour » et les erreurs).
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct UpdateStatus {
    pub state: UpdateState,
    pub manual: bool,
}

#[derive(Default)]
pub struct Updates {
    state: Mutex<UpdateState>,
    /// La mise à jour téléchargée et vérifiée, en attente du clic « Installer ».
    pending: Mutex<Option<(Update, Vec<u8>)>>,
    /// Une vérification ou un téléchargement est en cours.
    busy: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn set_state(app: &AppHandle, state: UpdateState, manual: bool) {
    *lock(&app.state::<Updates>().state) = state.clone();
    if let Err(e) = (UpdateStatus { state, manual }).emit(app) {
        tracing::warn!(error = %e, "événement UpdateStatus non émis");
    }
}

/// Lance la vérification en arrière-plan : quelques secondes après le lancement, puis
/// toutes les 24 h tant que l'app reste ouverte.
pub fn start_background(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("updates".into())
        .spawn(move || {
            std::thread::sleep(FIRST_CHECK_DELAY);
            loop {
                if load_settings(&app).auto_check {
                    tauri::async_runtime::block_on(check(&app, false));
                }
                std::thread::sleep(CHECK_INTERVAL);
            }
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "vérification des mises à jour non lancée");
    }
}

/// Vérifie, puis télécharge en arrière-plan s'il y a une nouvelle version.
async fn check(app: &AppHandle, manual: bool) {
    let updates = app.state::<Updates>();
    // Déjà prête : rien à refaire, on la remontre.
    if let Some((update, _)) = lock(&updates.pending).as_ref() {
        let state = UpdateState::Ready {
            version: update.version.clone(),
            notes: update.body.clone(),
        };
        set_state(app, state, manual);
        return;
    }
    if updates.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    if manual {
        set_state(app, UpdateState::Checking, true);
    }
    let result = check_and_download(app, manual).await;
    updates.busy.store(false, Ordering::SeqCst);
    if let Err(message) = result {
        // Hors ligne, endpoint muet : silencieux, une ligne dans les logs.
        tracing::info!(error = %message, "vérification des mises à jour impossible");
        let state = if manual {
            UpdateState::Failed { message }
        } else {
            UpdateState::Idle
        };
        set_state(app, state, manual);
    }
}

async fn check_and_download(app: &AppHandle, manual: bool) -> Result<(), String> {
    let settings = load_settings(app);
    let mut builder = app.updater_builder().timeout(Duration::from_secs(30));
    if let Some(repo) = RELEASE_REPO {
        let url = tauri::Url::parse(&channel_endpoint(repo, &settings.channel))
            .map_err(|e| e.to_string())?;
        builder = builder.endpoints(vec![url]).map_err(|e| e.to_string())?;
    }
    let updater = builder.build().map_err(|e| e.to_string())?;
    let Some(update) = updater.check().await.map_err(|e| e.to_string())? else {
        set_state(
            app,
            if manual {
                UpdateState::UpToDate
            } else {
                UpdateState::Idle
            },
            manual,
        );
        return Ok(());
    };
    // « Ignorer cette version » : plus d'alerte automatique pour elle (une vérification
    // manuelle la montre quand même).
    if !manual && settings.ignored_version.as_deref() == Some(update.version.as_str()) {
        tracing::info!(version = %update.version, "mise à jour ignorée par l'utilisateur");
        return Ok(());
    }
    let version = update.version.clone();
    let notes = update.body.clone();
    tracing::info!(%version, "mise à jour disponible, téléchargement");
    set_state(
        app,
        UpdateState::Downloading {
            version: version.clone(),
            notes: notes.clone(),
            progress: Some(0.0),
        },
        manual,
    );
    let mut received: u64 = 0;
    let mut last_emit = Instant::now();
    let bytes = update
        .download(
            |chunk, total| {
                received += chunk as u64;
                // Au plus 5 événements par seconde.
                if last_emit.elapsed() > Duration::from_millis(200) {
                    last_emit = Instant::now();
                    let progress = total.map(|t| received as f64 / t.max(1) as f64);
                    set_state(
                        app,
                        UpdateState::Downloading {
                            version: version.clone(),
                            notes: notes.clone(),
                            progress,
                        },
                        manual,
                    );
                }
            },
            || {},
        )
        .await
        // Signature invalide comprise : le paquet est refusé, rien n'est installé.
        .map_err(|e| e.to_string())?;
    // Ignorée pendant le téléchargement : on n'en parle plus.
    if load_settings(app).ignored_version.as_deref() == Some(version.as_str()) {
        set_state(app, UpdateState::Idle, false);
        return Ok(());
    }
    *lock(&app.state::<Updates>().pending) = Some((update, bytes));
    set_state(app, UpdateState::Ready { version, notes }, manual);
    Ok(())
}

// --- Commandes ------------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub fn get_update_settings(app: AppHandle) -> UpdateSettings {
    load_settings(&app)
}

#[tauri::command]
#[specta::specta]
pub fn save_update_settings(settings: UpdateSettings, app: AppHandle) -> Result<(), String> {
    write_settings(&app, &settings)
}

#[tauri::command]
#[specta::specta]
pub fn get_update_status(updates: State<'_, Updates>) -> UpdateState {
    lock(&updates.state).clone()
}

/// « Rechercher les mises à jour » (menu, palette).
#[tauri::command]
#[specta::specta]
pub async fn check_for_updates(app: AppHandle) -> Result<(), ()> {
    check(&app, true).await;
    Ok(())
}

/// « Ignorer cette version » : mémorisé dans les réglages.
#[tauri::command]
#[specta::specta]
pub fn ignore_update(version: String, app: AppHandle) -> Result<(), String> {
    let mut settings = load_settings(&app);
    settings.ignored_version = Some(version);
    write_settings(&app, &settings)?;
    *lock(&app.state::<Updates>().pending) = None;
    set_state(&app, UpdateState::Idle, false);
    Ok(())
}

/// Pourquoi l'installation n'a pas eu lieu (traduit par l'UI : `updates.errors.<code>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum InstallErrorCode {
    ExportRunning,
    NotReady,
    SaveFailed,
    InstallFailed,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct InstallFailure {
    pub code: InstallErrorCode,
    pub detail: String,
}

fn failure(code: InstallErrorCode, detail: impl Into<String>) -> InstallFailure {
    InstallFailure {
        code,
        detail: detail.into(),
    }
}

/// « Installer et redémarrer » : refusé pendant un export ; le projet est enregistré (et
/// rouvert au lancement suivant), puis la mise à jour est installée et l'app redémarre.
#[tauri::command]
#[specta::specta]
pub fn install_update(app: AppHandle) -> Result<(), InstallFailure> {
    if app.state::<ExportQueue>().is_running() {
        return Err(failure(InstallErrorCode::ExportRunning, ""));
    }
    let Some((update, bytes)) = lock(&app.state::<Updates>().pending).take() else {
        return Err(failure(InstallErrorCode::NotReady, ""));
    };
    let saved = match project::save_for_restart(&app) {
        Ok(saved) => saved,
        Err(e) => {
            *lock(&app.state::<Updates>().pending) = Some((update, bytes));
            return Err(failure(InstallErrorCode::SaveFailed, e));
        }
    };
    tracing::info!(version = %update.version, "installation de la mise à jour");
    // Sous Windows, l'installeur NSIS ferme l'app ici et la relance après l'installation.
    if let Err(e) = update.install(&bytes) {
        let detail = e.to_string();
        project::cancel_restart(&app, saved);
        *lock(&app.state::<Updates>().pending) = Some((update, bytes));
        return Err(failure(InstallErrorCode::InstallFailed, detail));
    }
    app.restart()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn updates_are_checked_automatically_on_the_stable_channel_by_default() {
        let settings = UpdateSettings::default();
        assert!(settings.auto_check);
        assert_eq!(settings.channel, "stable");
        assert_eq!(settings.ignored_version, None);
    }

    #[test]
    fn settings_files_with_missing_fields_still_load() {
        // Un fichier écrit avant l'ajout d'un champ (ex. le canal) se charge sans migration.
        let settings: UpdateSettings =
            serde_json::from_str(r#"{"auto_check": false, "ignored_version": "0.0.3"}"#).unwrap();
        assert!(!settings.auto_check);
        assert_eq!(settings.channel, "stable");
        assert_eq!(settings.ignored_version.as_deref(), Some("0.0.3"));
    }

    #[test]
    fn the_beta_channel_reads_a_fixed_release_and_stable_the_latest_one() {
        assert_eq!(
            channel_endpoint("bobine/app", "stable"),
            "https://github.com/bobine/app/releases/latest/download/latest.json"
        );
        assert_eq!(
            channel_endpoint("bobine/app", "beta"),
            "https://github.com/bobine/app/releases/download/beta-channel/latest.json"
        );
        // Un canal inconnu (fichier abîmé) retombe sur le stable.
        assert_eq!(
            channel_endpoint("bobine/app", "nightly"),
            channel_endpoint("bobine/app", "stable")
        );
    }
}
