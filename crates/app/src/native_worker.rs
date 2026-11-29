//! Programmes natifs des plugins (lot P4 de `docs/plugins/plan-v1.md`), côté app : QUI peut lancer
//! son worker, QUAND il est lancé et arrêté. Le protocole et le processus sont dans
//! `editor_extensions::{native, worker}`.
//!
//! - Conditions, vérifiées à chaque appel : plugin installé, activé, compatible ; permission
//!   `native:worker` ACCORDÉE ; un programme pour cette plateforme ; paquet signé par la marketplace
//!   (vérifié au lancement du processus) ou source de développement.
//! - Vie du worker : lancé au premier appel, gardé vivant, un appel à la fois (`busy` sinon), arrêté
//!   après 60 s sans appel, quand le plugin est désactivé, mis à jour ou désinstallé
//!   (`extensions.rs` appelle `stop`), et à la fermeture de l'app (`stop_all`). Délai dépassé ou
//!   plantage : le worker est tué, l'appel échoue (`timeout`, `worker_crashed`), il repart au suivant.
//! - Dossier de travail `<données>/extensions/.work/<id>/` : créé au premier usage de la session,
//!   vidé à l'arrêt. Les images de `media.frames` y sont écrites (`plugin_frames.rs`).
//! - En plus (0.6.6-R, `plugin_resources.rs`) : `BOBINE_RESOURCES_DIR` (ressources téléchargées,
//!   à lire seulement) et `BOBINE_DATA_DIR` (données gardées entre sessions, 1 Go au plus).

use crate::extensions::{Extensions, MARKETPLACE_KEYS, app_version, with_registry};
use editor_extensions::native::{NativeError, codes, current_platform};
use editor_extensions::worker::{LogSink, WorkerProcess};
use editor_extensions::{ExtensionKind, Package, Permission, Source};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Once, TryLockError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// Un worker sans appel depuis ce temps est arrêté (il repartira au prochain appel).
const IDLE: Duration = Duration::from_secs(60);
/// Délai d'un appel : 60 s par défaut, 10 min au plus.
const DEFAULT_TIMEOUT_S: u32 = 60;
const MAX_TIMEOUT_S: u32 = 600;
/// Paramètres et nom de méthode bornés : un plugin ne fait pas transiter n'importe quoi.
const MAX_PARAMS_BYTES: usize = 1024 * 1024;
const MAX_METHOD_LEN: usize = 64;
/// Au plus une progression envoyée à l'UI par tranche de ce temps (sauf la dernière).
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// Avancement d'un appel natif (0 à 1) : l'UI l'affiche comme une tâche de fond.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ExtensionNativeProgress {
    pub extension: String,
    /// Numéro de l'appel, donné par l'app (journal) ; un seul appel à la fois par plugin.
    pub call: u32,
    pub value: f64,
}

/// Le worker d'un plugin et son dossier de travail.
struct Slot {
    id: String,
    work_dir: PathBuf,
    /// Tenu pendant tout un appel : un seul appel à la fois par plugin.
    worker: Mutex<Option<WorkerProcess>>,
    /// Levé par `stop` : un appel en cours tue le worker et s'arrête. Un `Slot` arrêté ne sert plus.
    stop: AtomicBool,
    last_used: Mutex<Instant>,
    /// Numéro du prochain lot d'images (`frames-<n>.raw`).
    next_frames: AtomicU32,
}

/// Les workers des plugins, géré par Tauri (`app.manage`).
#[derive(Default)]
pub struct NativeWorkers {
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    calls: AtomicU32,
    reaper: Once,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// Dossier de travail d'un plugin : `<données>/extensions/.work/<id>/` (caché : le registre l'ignore).
pub fn work_dir(app: &AppHandle, id: &str) -> Result<PathBuf, NativeError> {
    let data = crate::paths::data_dir(app).map_err(|e| NativeError::new(codes::SPAWN_FAILED, e))?;
    Ok(data.join("extensions").join(".work").join(id))
}

/// Vide un dossier de travail (sans erreur s'il n'existe pas).
fn clear_dir(dir: &Path) {
    if dir.exists()
        && let Err(e) = std::fs::remove_dir_all(dir)
    {
        tracing::warn!(dir = %dir.display(), error = %e, "dossier de travail non vidé");
    }
}

impl NativeWorkers {
    /// L'emplacement du plugin, créé au premier usage de la session : son dossier de travail
    /// repart vide (restes d'une session coupée).
    fn slot(&self, app: &AppHandle, id: &str) -> Result<Arc<Slot>, NativeError> {
        let mut slots = lock(&self.slots);
        if let Some(slot) = slots.get(id) {
            return Ok(slot.clone());
        }
        let dir = work_dir(app, id)?;
        clear_dir(&dir);
        std::fs::create_dir_all(&dir)
            .map_err(|e| NativeError::new(codes::SPAWN_FAILED, e.to_string()))?;
        let slot = Arc::new(Slot {
            id: id.to_owned(),
            work_dir: dir,
            worker: Mutex::new(None),
            stop: AtomicBool::new(false),
            last_used: Mutex::new(Instant::now()),
            next_frames: AtomicU32::new(1),
        });
        slots.insert(id.to_owned(), slot.clone());
        drop(slots);
        // Le surveillant des workers inactifs démarre avec le premier plugin qui en a besoin.
        self.reaper.call_once(|| start_reaper(app.clone()));
        Ok(slot)
    }

    fn ids(&self) -> Vec<String> {
        lock(&self.slots).keys().cloned().collect()
    }
}

/// Arrête le worker d'un plugin (s'il tourne) et vide son dossier de travail. Un appel en cours
/// s'arrête avec l'erreur `stopped`.
pub fn stop(app: &AppHandle, id: &str) {
    // Désactivation, mise à jour, désinstallation, fermeture : le rendu en cours est annulé.
    crate::plugin_encode::cancel(app, id);
    crate::plugin_resources::cancel(app, id);
    let workers = app.state::<NativeWorkers>();
    let Some(slot) = lock(&workers.slots).remove(id) else {
        return;
    };
    slot.stop.store(true, Ordering::SeqCst);
    // Libre : on le tue ici ; occupé : l'appel en cours voit `stop` et le tue lui-même.
    if let Ok(mut worker) = slot.worker.try_lock()
        && let Some(mut process) = worker.take()
    {
        let status = process.kill();
        tracing::info!(extension = %id, %status, "worker natif arrêté");
    }
    clear_dir(&slot.work_dir);
}

/// Fermeture de l'app : tous les workers s'arrêtent.
pub fn stop_all(app: &AppHandle) {
    let ids = app.state::<NativeWorkers>().ids();
    for id in ids {
        stop(app, &id);
    }
}

/// Toutes les 5 s, arrête les workers (et vide les dossiers) sans appel depuis `IDLE`.
fn start_reaper(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("native-workers-idle".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(5));
                let workers = app.state::<NativeWorkers>();
                let idle: Vec<String> = lock(&workers.slots)
                    .values()
                    .filter(|slot| {
                        // Un appel en cours (verrou pris) ou un rendu ouvert n'est jamais « inactif ».
                        lock(&slot.last_used).elapsed() >= IDLE
                            && slot.worker.try_lock().is_ok()
                            && !crate::plugin_encode::has_session(&app, &slot.id)
                    })
                    .map(|slot| slot.id.clone())
                    .collect();
                for id in idle {
                    tracing::info!(extension = %id, "worker natif inactif depuis 60 s");
                    stop(&app, &id);
                }
            }
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "surveillant des workers natifs non lancé");
    }
}

/// Ce qu'il faut pour lancer le worker d'un plugin autorisé.
struct Launch {
    dir: PathBuf,
    program: PathBuf,
    /// Paquet signé à vérifier au lancement (faux en source de développement).
    signed_source: bool,
}

/// Les conditions d'un appel natif (voir l'en-tête du module).
fn allowed(app: &AppHandle, id: &str) -> Result<Launch, NativeError> {
    let refused = |why: &str| NativeError::new(codes::NOT_ALLOWED, why);
    let state = app.state::<Extensions>();
    let version = app_version(app);
    let (entry, dir, manifest) = with_registry(app, &state, |registry| {
        let entry = registry.list()?.into_iter().find(|e| e.id == id);
        let (dir, manifest) = registry.enabled_plugin(id)?;
        Ok((entry, dir, manifest))
    })
    .map_err(|e| refused(&e.to_string()))?;
    let Some(entry) = entry else {
        return Err(refused("not installed"));
    };
    if entry.kind != ExtensionKind::Plugin || !entry.enabled || !manifest.supports(&version) {
        return Err(refused(
            "the plugin is disabled or made for another version of Bobine",
        ));
    }
    if !entry.permissions.contains(&Permission::NativeWorker) {
        return Err(refused("the native:worker permission was not granted"));
    }
    let platform =
        current_platform().ok_or_else(|| NativeError::new(codes::NO_WORKER, "unknown platform"))?;
    let Some(relative) = manifest.native.get(platform) else {
        return Err(NativeError::new(
            codes::NO_WORKER,
            format!("no native program for {platform}"),
        ));
    };
    // Chemin déjà vérifié par `Manifest::parse` (relatif, sans `..`, présent dans le paquet).
    let program = dir.join(relative);
    let signed_source = !matches!(entry.source, Source::Dev { .. });
    Ok(Launch {
        dir,
        program,
        signed_source,
    })
}

/// Plugin activé, compatible, et TOUTES les permissions `needed` accordées (pas seulement
/// demandées par son manifeste).
pub fn plugin_allowed(
    app: &AppHandle,
    id: &str,
    needed: &[Permission],
    missing: &str,
) -> Result<(), NativeError> {
    let refused = |why: &str| NativeError::new(codes::NOT_ALLOWED, why);
    let state = app.state::<Extensions>();
    state
        .enabled_plugin(app, id)
        .map_err(|e| refused(&e.to_string()))?;
    let granted = with_registry(app, &state, |registry| {
        Ok(registry
            .list()?
            .into_iter()
            .find(|e| e.id == id)
            .is_some_and(|e| needed.iter().all(|p| e.permissions.contains(p))))
    })
    .map_err(|e| refused(&e.to_string()))?;
    if granted {
        Ok(())
    } else {
        Err(refused(missing))
    }
}

/// Les conditions d'une demande d'images (`media.frames`) : plugin activé, compatible, permission
/// `media:frames` accordée.
pub fn frames_allowed(app: &AppHandle, id: &str) -> Result<(), NativeError> {
    plugin_allowed(
        app,
        id,
        &[Permission::MediaFrames],
        "the media:frames permission was not granted",
    )
}

/// Le dossier de travail d'un plugin (créé s'il manque) ; compte comme une activité : le
/// worker n'est pas arrêté pour inactivité pendant que l'app lit ou écrit ce dossier.
pub fn plugin_work_dir(app: &AppHandle, id: &str) -> Result<PathBuf, NativeError> {
    Ok(used_slot(app, id)?.work_dir.clone())
}

fn used_slot(app: &AppHandle, id: &str) -> Result<Arc<Slot>, NativeError> {
    let slot = app.state::<NativeWorkers>().slot(app, id)?;
    *lock(&slot.last_used) = Instant::now();
    std::fs::create_dir_all(&slot.work_dir)
        .map_err(|e| NativeError::new(codes::SPAWN_FAILED, e.to_string()))?;
    Ok(slot)
}

/// Le dossier de travail d'un plugin pour y écrire des images, et le numéro du lot.
pub fn frames_slot(app: &AppHandle, id: &str) -> Result<(PathBuf, u32), NativeError> {
    let slot = used_slot(app, id)?;
    Ok((
        slot.work_dir.clone(),
        slot.next_frames.fetch_add(1, Ordering::SeqCst),
    ))
}

/// La signature d'un paquet installé, relue sur le disque juste avant de lancer son programme :
/// c'est bien le fichier publié par la marketplace qui s'exécute.
fn verify_signature(dir: &Path) -> Result<(), NativeError> {
    let package =
        Package::from_dir(dir).map_err(|e| NativeError::new(codes::NOT_ALLOWED, e.to_string()))?;
    package.verify(MARKETPLACE_KEYS).map_err(|_| {
        NativeError::new(
            codes::NOT_ALLOWED,
            "the package is not signed by the marketplace",
        )
    })
}

fn log_sink(id: &str) -> LogSink {
    let id = id.to_owned();
    Arc::new(move |line: &str| tracing::info!(extension = %id, "worker natif {line}"))
}

/// Appelle `method` du worker du plugin `id`, en le lançant s'il ne tourne pas.
fn call(
    app: &AppHandle,
    id: &str,
    method: &str,
    params: &serde_json::Value,
    timeout: Duration,
) -> Result<serde_json::Value, NativeError> {
    let launch = allowed(app, id)?;
    let workers = app.state::<NativeWorkers>();
    let slot = workers.slot(app, id)?;
    let mut guard = match slot.worker.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::WouldBlock) => {
            return Err(NativeError::new(
                codes::BUSY,
                "a native call is already running for this plugin",
            ));
        }
        // Un appel précédent a paniqué en tenant le verrou : on reprend la valeur telle quelle.
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
    };
    if slot.stop.load(Ordering::SeqCst) {
        return Err(NativeError::new(codes::STOPPED, "the plugin was stopped"));
    }
    // `is_none_or` : vrai s'il n'y a pas de worker, ou si celui qui est là ne tourne plus.
    if guard.as_mut().is_none_or(|w| !w.is_running()) {
        *guard = None;
        if launch.signed_source {
            verify_signature(&launch.dir)?;
        }
        // Ressources (lecture seule de fait) et données durables, à côté du dossier de travail.
        let dirs = crate::plugin_resources::worker_dirs(app, id)?;
        let env: Vec<(&str, &Path)> = dirs.iter().map(|(k, d)| (*k, d.as_path())).collect();
        let process = WorkerProcess::spawn(&launch.program, &slot.work_dir, &env, log_sink(id))?;
        tracing::info!(extension = %id, program = %launch.program.display(), "worker natif lancé");
        *guard = Some(process);
    }
    let Some(process) = guard.as_mut() else {
        return Err(NativeError::new(codes::SPAWN_FAILED, "no worker"));
    };

    let number = workers.calls.fetch_add(1, Ordering::SeqCst) + 1;
    let started = Instant::now();
    *lock(&slot.last_used) = started;
    let mut last_sent: Option<Instant> = None;
    let mut on_progress = |value: f64| {
        let due = last_sent.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY);
        if due || value >= 1.0 {
            last_sent = Some(Instant::now());
            let event = ExtensionNativeProgress {
                extension: id.to_owned(),
                call: number,
                value,
            };
            if let Err(e) = event.emit(app) {
                tracing::warn!(error = %e, "progression d'un appel natif non émise");
            }
        }
    };
    let result = process.call(method, params, timeout, &slot.stop, &mut on_progress);
    if !process.is_running() {
        // Tué (délai, arrêt) ou planté : relancé au prochain appel.
        *guard = None;
    }
    *lock(&slot.last_used) = Instant::now();
    crate::plugin_resources::trim_data(app, id);
    let ms = started.elapsed().as_millis() as u64;
    match &result {
        Ok(_) => tracing::info!(extension = %id, call = number, %method, ms, "appel natif terminé"),
        Err(e) => {
            tracing::warn!(extension = %id, call = number, %method, ms, code = %e.code, message = %e.message, "appel natif en échec")
        }
    }
    result
}

/// Méthode d'un worker : lettres, chiffres, `_`, `.` et `-`, 64 caractères au plus.
fn valid_method(method: &str) -> bool {
    !method.is_empty()
        && method.len() <= MAX_METHOD_LEN
        && method
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Délai d'un appel, en secondes, borné à 10 min.
fn timeout_of(seconds: Option<u32>) -> Duration {
    Duration::from_secs(u64::from(
        seconds.unwrap_or(DEFAULT_TIMEOUT_S).clamp(1, MAX_TIMEOUT_S),
    ))
}

/// Arrête le programme natif d'un plugin à sa demande (`native.stop` du pont, bouton Annuler d'un
/// panneau) : l'appel en cours finit en `stopped`, le rendu ouvert (`media.encode`) est annulé et
/// son fichier partiel supprimé. Le prochain appel relance le programme.
#[tauri::command]
#[specta::specta]
pub fn extension_native_stop(id: String, app: AppHandle) {
    stop(&app, &id);
}

/// Appelle le programme natif d'un plugin (`native.call` du pont). `params` et la réponse sont du
/// JSON en texte (l'UI fait `JSON.stringify` / `JSON.parse`).
#[tauri::command]
#[specta::specta]
pub async fn extension_native_call(
    id: String,
    method: String,
    params: String,
    timeout_s: Option<u32>,
    app: AppHandle,
) -> Result<String, NativeError> {
    if !valid_method(&method) {
        return Err(NativeError::new(
            codes::INVALID_PARAMS,
            "invalid method name",
        ));
    }
    if params.len() > MAX_PARAMS_BYTES {
        return Err(NativeError::new(
            codes::INVALID_PARAMS,
            "params are too big",
        ));
    }
    let params: serde_json::Value = if params.trim().is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&params)
            .map_err(|e| NativeError::new(codes::INVALID_PARAMS, e.to_string()))?
    };
    let timeout = timeout_of(timeout_s);
    // L'appel attend un autre processus : hors du thread de l'IPC.
    let value =
        tauri::async_runtime::spawn_blocking(move || call(&app, &id, &method, &params, timeout))
            .await
            .map_err(|e| NativeError::new(codes::WORKER_CRASHED, e.to_string()))??;
    Ok(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_method_name_is_short_and_plain() {
        assert!(valid_method("luma"));
        assert!(valid_method("track.points-v2"));
        assert!(!valid_method(""));
        assert!(!valid_method("a b"));
        assert!(!valid_method("../x"));
        assert!(!valid_method(&"a".repeat(65)));
    }

    #[test]
    fn a_call_waits_one_minute_by_default_and_ten_at_most() {
        assert_eq!(timeout_of(None), Duration::from_secs(60));
        assert_eq!(timeout_of(Some(0)), Duration::from_secs(1));
        assert_eq!(timeout_of(Some(5000)), Duration::from_secs(600));
    }
}
