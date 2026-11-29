//! Ressources des plugins (lot 0.6.6-R), côté app : QUI peut les télécharger, QUAND, et ce qu'en
//! voit le programme natif. Validation, rangement et téléchargement sont dans
//! `editor_extensions::{resources, download}`.
//!
//! - Seul un plugin installé, activé et compatible, qui DÉCLARE des ressources dans son manifeste,
//!   y a accès. Pas de permission en plus : un plugin ne s'installe que signé (marketplace ou
//!   fichier) ou en mode développeur, la somme de chaque fichier est dans son manifeste signé, et
//!   l'accord de l'utilisateur est demandé avant le premier téléchargement.
//! - Accord : demandé par l'UI (dialog, `extension_resources_consent`), gardé dans l'index des
//!   ressources pour CETTE version des ressources (`resources::consent_key`). Sans lui, `fetch`
//!   répond `refused`.
//! - Un téléchargement à la fois par plugin (`busy` sinon), annulable (`extension_resources_cancel`,
//!   et `native_worker::stop` quand le plugin est désactivé, mis à jour ou désinstallé), progression
//!   émise (`ExtensionResourcesProgress`) : barre des tâches de fond ET événement `resources` du plugin.
//! - Programme natif : `BOBINE_RESOURCES_DIR` (ressources prêtes, à lire seulement) et
//!   `BOBINE_DATA_DIR` (données gardées entre sessions et mises à jour, plafonnées à 1 Go).

use crate::extensions::{Extensions, with_registry};
use editor_extensions::download::{self, Target};
use editor_extensions::native::{NativeError, codes as native_codes, current_platform};
use editor_extensions::resources::{
    self, DATA_ENV, MAX_DATA_BYTES, RESOURCES_ENV, Resource, Store, codes,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// Au plus une progression par tranche de ce temps (sauf la dernière).
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// Où en est une ressource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ResourceStatus {
    Missing,
    Downloading,
    Ready,
    /// Le dernier téléchargement de cette session a échoué (`error` dit pourquoi).
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ResourceState {
    pub id: String,
    pub path: String,
    pub size: u64,
    pub state: ResourceStatus,
    /// Octets reçus (téléchargement en cours ou interrompu).
    pub downloaded: u64,
    /// Code de la dernière erreur (`network`, `checksum`…), si `failed`.
    pub error: Option<String>,
}

/// Les ressources d'un plugin pour cette plateforme.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ResourcesView {
    pub items: Vec<ResourceState>,
    /// L'utilisateur a accepté CETTE version des ressources.
    pub consented: bool,
    /// Version des ressources, à rendre à `extension_resources_consent`.
    pub key: String,
}

/// Avancement d'un téléchargement de ressources (tous les fichiers demandés ensemble).
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ExtensionResourcesProgress {
    pub extension: String,
    /// Ressource en cours.
    pub resource: String,
    pub downloaded: u64,
    pub total: u64,
}

/// Un téléchargement en cours.
struct Running {
    cancel: AtomicBool,
    /// Ressource → octets reçus.
    received: Mutex<HashMap<String, u64>>,
}

/// Téléchargements en cours et échecs de la session, gérés par Tauri (`app.manage`).
#[derive(Default)]
pub struct PluginResources {
    running: Mutex<HashMap<String, Arc<Running>>>,
    /// (plugin, ressource) → code de la dernière erreur.
    failed: Mutex<HashMap<(String, String), String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

fn extensions_root(app: &AppHandle) -> Result<PathBuf, NativeError> {
    crate::paths::data_dir(app)
        .map(|d| d.join("extensions"))
        .map_err(|e| NativeError::new(native_codes::NOT_ALLOWED, e))
}

/// Les ressources déclarées par un plugin activé et compatible, pour cette plateforme.
fn declared(app: &AppHandle, id: &str) -> Result<(Store, Vec<Resource>), NativeError> {
    let refused = |why: String| NativeError::new(native_codes::NOT_ALLOWED, why);
    let (_, manifest) = app
        .state::<Extensions>()
        .enabled_plugin(app, id)
        .map_err(|e| refused(e.to_string()))?;
    let platform = current_platform().unwrap_or("");
    let list: Vec<Resource> = resources::for_platform(&manifest.resources, platform)
        .into_iter()
        .cloned()
        .collect();
    if list.is_empty() {
        return Err(refused(
            "the plugin declares no resources for this platform".to_owned(),
        ));
    }
    Ok((Store::new(&extensions_root(app)?, id), list))
}

/// Les ressources demandées (`None` : toutes) ; un id inconnu est refusé.
fn pick<'a>(
    list: &'a [Resource],
    ids: &Option<Vec<String>>,
) -> Result<Vec<&'a Resource>, NativeError> {
    let Some(ids) = ids else {
        return Ok(list.iter().collect());
    };
    ids.iter()
        .map(|id| {
            list.iter().find(|r| &r.id == id).ok_or_else(|| {
                NativeError::new(codes::UNKNOWN_RESOURCE, format!("unknown resource `{id}`"))
            })
        })
        .collect()
}

fn view(
    app: &AppHandle,
    id: &str,
    store: &Store,
    list: &[Resource],
    wanted: &[&Resource],
) -> ResourcesView {
    let state = app.state::<PluginResources>();
    let running = lock(&state.running).get(id).cloned();
    let failed = lock(&state.failed).clone();
    let items = wanted
        .iter()
        .map(|r| {
            let received = running
                .as_ref()
                .and_then(|run| lock(&run.received).get(&r.id).copied());
            let error = failed.get(&(id.to_owned(), r.id.clone())).cloned();
            let (state, downloaded) = if store.is_ready(r) {
                (ResourceStatus::Ready, r.size)
            } else if let Some(bytes) = received {
                (ResourceStatus::Downloading, bytes)
            } else if error.is_some() {
                (ResourceStatus::Failed, store.partial_len(r))
            } else {
                (ResourceStatus::Missing, store.partial_len(r))
            };
            ResourceState {
                id: r.id.clone(),
                path: r.path.clone(),
                size: r.size,
                state,
                downloaded,
                error: if state == ResourceStatus::Failed {
                    error
                } else {
                    None
                },
            }
        })
        .collect();
    let all: Vec<&Resource> = list.iter().collect();
    let key = resources::consent_key(&all);
    ResourcesView {
        items,
        consented: store.consent().as_deref() == Some(key.as_str()),
        key,
    }
}

/// État des ressources d'un plugin (`resources.status` du pont).
#[tauri::command]
#[specta::specta]
pub async fn extension_resources_status(
    id: String,
    ids: Option<Vec<String>>,
    app: AppHandle,
) -> Result<ResourcesView, NativeError> {
    let (store, list) = declared(&app, &id)?;
    let wanted = pick(&list, &ids)?;
    Ok(view(&app, &id, &store, &list, &wanted))
}

/// L'utilisateur accepte le téléchargement des ressources de ce plugin, dans la version `key`
/// qu'il a vue (une mise à jour arrivée entre-temps redemande l'accord). Appelé par le dialog de
/// l'UI seulement : un plugin n'a pas accès aux commandes de Tauri.
#[tauri::command]
#[specta::specta]
pub async fn extension_resources_consent(
    id: String,
    key: String,
    app: AppHandle,
) -> Result<(), NativeError> {
    let (store, list) = declared(&app, &id)?;
    let all: Vec<&Resource> = list.iter().collect();
    if resources::consent_key(&all) != key {
        return Err(NativeError::new(
            codes::REFUSED,
            "the resources changed, ask again",
        ));
    }
    store
        .set_consent(&key)
        .map_err(|e| NativeError::new(codes::NETWORK, e.to_string()))?;
    tracing::info!(extension = %id, "ressources de plugin acceptées");
    Ok(())
}

/// Télécharge les ressources manquantes (`resources.fetch` du pont), une à une ; répond quand
/// tout est prêt ou à la première erreur.
#[tauri::command]
#[specta::specta]
pub async fn extension_resources_fetch(
    id: String,
    ids: Option<Vec<String>>,
    app: AppHandle,
) -> Result<ResourcesView, NativeError> {
    tauri::async_runtime::spawn_blocking(move || fetch(&app, &id, &ids))
        .await
        .map_err(|e| NativeError::new(codes::NETWORK, e.to_string()))?
}

fn fetch(
    app: &AppHandle,
    id: &str,
    ids: &Option<Vec<String>>,
) -> Result<ResourcesView, NativeError> {
    let (store, list) = declared(app, id)?;
    let wanted = pick(&list, ids)?;
    let missing: Vec<&Resource> = wanted
        .iter()
        .copied()
        .filter(|r| !store.is_ready(r))
        .collect();
    if missing.is_empty() {
        return Ok(view(app, id, &store, &list, &wanted));
    }
    if !view(app, id, &store, &list, &wanted).consented {
        return Err(NativeError::new(
            codes::REFUSED,
            "the user has not agreed to download these resources",
        ));
    }
    let state = app.state::<PluginResources>();
    let running = {
        let mut map = lock(&state.running);
        if map.contains_key(id) {
            return Err(NativeError::new(
                codes::BUSY,
                "a download is already running for this plugin",
            ));
        }
        let running = Arc::new(Running {
            cancel: AtomicBool::new(false),
            received: Mutex::new(HashMap::new()),
        });
        map.insert(id.to_owned(), running.clone());
        running
    };
    let result = download_all(app, id, &store, &missing, &running);
    lock(&state.running).remove(id);
    match result {
        Ok(()) => Ok(view(app, id, &store, &list, &wanted)),
        Err((resource, error)) => {
            tracing::warn!(extension = %id, %resource, code = %error.code, message = %error.message, "ressource de plugin non téléchargée");
            if error.code != codes::CANCELLED {
                lock(&state.failed).insert((id.to_owned(), resource), error.code.clone());
            }
            Err(error)
        }
    }
}

fn download_all(
    app: &AppHandle,
    id: &str,
    store: &Store,
    missing: &[&Resource],
    running: &Running,
) -> Result<(), (String, NativeError)> {
    let total: u64 = missing.iter().map(|r| r.size).sum();
    let left: u64 = missing
        .iter()
        .map(|r| r.size.saturating_sub(store.partial_len(r)))
        .sum();
    crate::disk_space::check(&[(store.dir().to_path_buf(), left)]).map_err(|e| {
        let first = missing.first().map(|r| r.id.clone()).unwrap_or_default();
        (first, NativeError::new(codes::DISK_FULL, e.message))
    })?;
    let agent = download::agent();
    let mut before = 0u64;
    for r in missing {
        let fail = |e: NativeError| (r.id.clone(), e);
        // Fichier d'une ancienne version (autre somme) : plus « prêt » pendant qu'on le remplace.
        store
            .forget(r)
            .map_err(|e| fail(NativeError::new(codes::NETWORK, e.to_string())))?;
        lock(&running.received).insert(r.id.clone(), store.partial_len(r));
        let started = Instant::now();
        let mut last_sent: Option<Instant> = None;
        let mut on_progress = |done: u64| {
            lock(&running.received).insert(r.id.clone(), done);
            let due = last_sent.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY);
            if due || done >= r.size {
                last_sent = Some(Instant::now());
                let event = ExtensionResourcesProgress {
                    extension: id.to_owned(),
                    resource: r.id.clone(),
                    downloaded: before + done,
                    total,
                };
                if let Err(e) = event.emit(app) {
                    tracing::warn!(error = %e, "progression d'une ressource non émise");
                }
            }
        };
        let target = Target {
            url: &r.url,
            file: &store.file(r),
            partial: &store.partial(r),
            size: r.size,
            sha256: &r.sha256,
        };
        download::download(
            &agent,
            &target,
            &resources::is_allowed_url,
            &running.cancel,
            &mut on_progress,
        )
        .map_err(|e| fail(NativeError::new(e.code(), e.message())))?;
        store
            .mark_ready(r)
            .map_err(|e| fail(NativeError::new(codes::NETWORK, e.to_string())))?;
        lock(&app.state::<PluginResources>().failed).remove(&(id.to_owned(), r.id.clone()));
        tracing::info!(extension = %id, resource = %r.id, bytes = r.size, ms = started.elapsed().as_millis() as u64, "ressource de plugin téléchargée");
        before += r.size;
    }
    Ok(())
}

/// Annule le téléchargement en cours d'un plugin (bouton Annuler des tâches de fond, plugin
/// arrêté). Le fichier partiel reste : le prochain `fetch` reprend où il s'était arrêté.
pub fn cancel(app: &AppHandle, id: &str) {
    if let Some(running) = lock(&app.state::<PluginResources>().running).get(id) {
        running.cancel.store(true, Ordering::SeqCst);
    }
}

#[tauri::command]
#[specta::specta]
pub fn extension_resources_cancel(id: String, app: AppHandle) {
    cancel(&app, &id);
}

/// Supprime des ressources (`resources.remove` du pont) ; elles se retéléchargent au prochain
/// `fetch`, sans redemander l'accord.
#[tauri::command]
#[specta::specta]
pub async fn extension_resources_remove(
    id: String,
    ids: Option<Vec<String>>,
    app: AppHandle,
) -> Result<ResourcesView, NativeError> {
    let (store, list) = declared(&app, &id)?;
    let wanted = pick(&list, &ids)?;
    if lock(&app.state::<PluginResources>().running).contains_key(&id) {
        return Err(NativeError::new(
            codes::BUSY,
            "a download is running for this plugin",
        ));
    }
    // Le programme natif peut tenir une bibliothèque ouverte (Windows ne la supprime pas).
    crate::native_worker::stop(&app, &id);
    for r in &wanted {
        store
            .remove(r)
            .map_err(|e| NativeError::new(codes::NETWORK, e.to_string()))?;
    }
    Ok(view(&app, &id, &store, &list, &wanted))
}

/// Après installation ou mise à jour : retire ce que la nouvelle version ne déclare plus.
pub fn prune(app: &AppHandle, id: &str, declared: &[Resource]) {
    let Ok(root) = extensions_root(app) else {
        return;
    };
    let platform = current_platform().unwrap_or("");
    let here = resources::for_platform(declared, platform);
    if let Err(e) = Store::new(&root, id).prune(&here) {
        tracing::warn!(extension = %id, error = %e, "ressources anciennes non retirées");
    }
}

/// Au lancement : ressources et données des plugins désinstallés (désinstallation coupée).
pub fn remove_orphans(app: &AppHandle) {
    let state = app.state::<Extensions>();
    if let Err(e) = with_registry(app, &state, |registry| registry.remove_orphan_files()) {
        tracing::warn!(error = %e, "ressources orphelines non retirées");
    }
}

/// Dossiers donnés au programme natif d'un plugin : (variable, dossier), créés s'ils manquent.
pub fn worker_dirs(app: &AppHandle, id: &str) -> Result<Vec<(&'static str, PathBuf)>, NativeError> {
    let root = extensions_root(app)?;
    let dirs = vec![
        (RESOURCES_ENV, Store::new(&root, id).dir().to_path_buf()),
        (DATA_ENV, resources::data_dir(&root, id)),
    ];
    for (_, dir) in &dirs {
        std::fs::create_dir_all(dir)
            .map_err(|e| NativeError::new(native_codes::SPAWN_FAILED, e.to_string()))?;
    }
    Ok(dirs)
}

/// Après un appel natif : le dossier de données reste sous 1 Go (les plus anciens fichiers partent).
pub fn trim_data(app: &AppHandle, id: &str) {
    let Ok(root) = extensions_root(app) else {
        return;
    };
    let removed = resources::trim_dir(&resources::data_dir(&root, id), MAX_DATA_BYTES);
    if removed > 0 {
        tracing::warn!(extension = %id, removed, "données du plugin au-delà de 1 Go : fichiers anciens retirés");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resource(id: &str) -> Resource {
        Resource {
            id: id.to_owned(),
            path: format!("{id}/model.onnx"),
            url: format!("https://github.com/genez/x/releases/download/ia-1/{id}"),
            size: 10,
            sha256: "a".repeat(64),
            platform: None,
        }
    }

    #[test]
    fn requested_resources_are_all_by_default_and_an_unknown_id_is_refused() {
        let list = vec![resource("edgetam"), resource("xfeat")];
        assert_eq!(pick(&list, &None).unwrap().len(), 2);
        let one = pick(&list, &Some(vec!["xfeat".into()])).unwrap();
        assert_eq!(one[0].id, "xfeat");
        let error = pick(&list, &Some(vec!["tapnext".into()])).unwrap_err();
        assert_eq!(error.code, codes::UNKNOWN_RESOURCE);
    }
}
