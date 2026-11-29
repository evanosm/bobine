//! Partage d'un export par un lien (`docs/compte/partage.md` §4) : envoi multipart sur le stockage
//! cloud par l'API Bobine, puis un lien aux réglages proposés. Régler les liens, voir les vues et
//! gérer le stockage se fait sur le site (tableau de bord, `share_open_site`), pas dans l'app.
//! Requêtes construites par `editor_account::share`, envoyées avec le jeton du compte.
//!
//! - `share_upload` sonde le fichier (vidéo locale), ouvre l'envoi (`POST /share/files` : offre,
//!   quota et taille refusés tout de suite), puis un thread envoie les parts de 64 Mo sur des URL
//!   signées (demandées par lots de 100, renouvelées avant leur heure), 3 essais par part.
//! - Une part qui échoue trois fois met l'envoi en pause : les parts déjà parties sont gardées,
//!   `share_upload_resume` n'envoie que les autres. Annuler (ou fermer l'app) abandonne l'envoi
//!   côté serveur (`DELETE /share/files/:id/upload`).

use crate::account::{config, fresh_session, send_raw};
use crate::cloud_render::{eta, millis, transfer_agent};
use editor_account::share::{self, CreatedLink, ShareError, ShareErrorCode, ShareFileInfo};
use editor_account::{ApiRequest, AuthConfig};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// Essais par part avant la pause de l'envoi.
const TRIES_PER_PART: u32 = 3;
/// Les URL signées valent une heure : on les redemande au-delà de 45 min.
const URL_FRESH_FOR: Duration = Duration::from_secs(45 * 60);
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// Ce que l'UI reçoit au démarrage d'un envoi.
#[derive(Debug, Clone, Serialize, Type)]
pub struct ShareUploadStarted {
    /// Id local de la tâche (barre des tâches de fond, annuler, reprendre).
    pub task: String,
    pub file_id: String,
    pub name: String,
    pub bytes: u64,
}

/// Nouvelles d'un envoi.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ShareUploadUpdate {
    Progress {
        progress: f64,
        eta_s: Option<u32>,
    },
    /// Le fichier est en ligne ; le serveur prépare sa version web.
    Done {
        file_id: String,
    },
    /// En pause (`resumable`) ou abandonné.
    Failed {
        error: ShareError,
        resumable: bool,
    },
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ShareUploadEvent {
    pub task: String,
    pub update: ShareUploadUpdate,
}

/// Un envoi : ce qu'il faut pour le reprendre là où il s'est arrêté.
#[derive(Clone)]
struct Upload {
    path: PathBuf,
    file_id: String,
    bytes: u64,
    part_size: u64,
    /// Parts envoyées : numéro → ETag.
    done: BTreeMap<u32, String>,
}

struct Entry {
    cancel: Arc<AtomicBool>,
    /// `Some` quand l'envoi est en pause (une part a échoué trois fois).
    paused: Option<Upload>,
    file_id: String,
}

/// Les envois suivis, par id local (géré par Tauri, `app.manage`).
#[derive(Default)]
pub struct ShareUploads(Mutex<HashMap<String, Entry>>);

fn uploads(app: &AppHandle) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
    app.state::<ShareUploads>()
        .inner()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

fn emit(app: &AppHandle, task: &str, update: ShareUploadUpdate) {
    let event = ShareUploadEvent {
        task: task.to_owned(),
        update,
    };
    if let Err(e) = event.emit(app) {
        tracing::warn!(error = %e, "événement d'envoi non émis");
    }
}

/// Le service de comptes et un jeton frais.
fn account() -> Result<(AuthConfig, String), ShareError> {
    let config =
        config().ok_or_else(|| ShareError::new(ShareErrorCode::NotConfigured, "no account"))?;
    let session =
        fresh_session().ok_or_else(|| ShareError::new(ShareErrorCode::SignedOut, "signed out"))?;
    Ok((config, session.access_token))
}

/// Corps JSON d'une réponse 2xx, sinon refus en code stable (`network` sans réseau).
fn call(request: &ApiRequest) -> Result<Value, ShareError> {
    match send_raw(request) {
        Ok((status, body)) if (200..300).contains(&status) => Ok(body),
        Ok((status, body)) => Err(share::refusal(status, &body)),
        Err(e) => Err(ShareError::new(ShareErrorCode::Network, e.detail)),
    }
}

/// Lance un appel réseau hors du fil de Tauri (les requêtes sont bloquantes).
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ShareError> + Send + 'static,
) -> Result<T, ShareError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| ShareError::new(ShareErrorCode::Server, e.to_string()))?
}

/// Sonde un export : fichier local régulier, avec une image (pas un son seul).
fn describe(path: &Path) -> Result<ShareFileInfo, ShareError> {
    let unreadable =
        |e: &dyn std::fmt::Display| ShareError::new(ShareErrorCode::Invalid, e.to_string());
    let meta = std::fs::metadata(path).map_err(|e| unreadable(&e))?;
    if !meta.is_file() {
        return Err(ShareError::new(ShareErrorCode::Invalid, "not a file"));
    }
    let probe = editor_media::probe(path).map_err(|e| unreadable(&e))?;
    let video = probe
        .video
        .as_ref()
        .ok_or_else(|| ShareError::new(ShareErrorCode::Invalid, "not a video"))?;
    let (width, height) = video.display_size();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(ShareFileInfo {
        name: share::clean_name(&name),
        bytes: meta.len(),
        duration_ms: millis(probe.duration),
        width,
        height,
        fps: video.fps.as_f64(),
    })
}

fn start(app: &AppHandle, path: &Path) -> Result<ShareUploadStarted, ShareError> {
    let info = describe(path)?;
    let (config, token) = account()?;
    let body = call(&share::create_file(&config, &token, &info))?;
    let opened = share::parse_upload_start(&body, info.bytes)?;
    let task = editor_core::ids::new_id();
    let upload = Upload {
        path: path.to_path_buf(),
        file_id: opened.file_id.clone(),
        bytes: info.bytes,
        part_size: opened.part_size,
        done: BTreeMap::new(),
    };
    launch(app, &task, upload);
    tracing::info!(%task, file = %opened.file_id, bytes = info.bytes, "envoi d'un export lancé");
    Ok(ShareUploadStarted {
        task,
        file_id: opened.file_id,
        name: info.name,
        bytes: info.bytes,
    })
}

fn launch(app: &AppHandle, task: &str, upload: Upload) {
    let cancel = Arc::new(AtomicBool::new(false));
    uploads(app).insert(
        task.to_owned(),
        Entry {
            cancel: cancel.clone(),
            paused: None,
            file_id: upload.file_id.clone(),
        },
    );
    let app = app.clone();
    let task = task.to_owned();
    std::thread::spawn(move || run(&app, &task, upload, &cancel));
}

/// Ce que le thread rend : fini, en pause (reprenable) ou abandonné.
enum Outcome {
    Done,
    Paused(Upload, ShareError),
    Stopped(ShareError),
}

fn run(app: &AppHandle, task: &str, upload: Upload, cancel: &AtomicBool) {
    let file_id = upload.file_id.clone();
    match send_parts(app, task, upload, cancel) {
        Outcome::Done => {
            uploads(app).remove(task);
            emit(app, task, ShareUploadUpdate::Done { file_id });
        }
        Outcome::Paused(upload, error) => {
            if let Some(entry) = uploads(app).get_mut(task) {
                entry.paused = Some(upload);
            }
            tracing::info!(%task, code = ?error.code, "envoi en pause");
            emit(
                app,
                task,
                ShareUploadUpdate::Failed {
                    error,
                    resumable: true,
                },
            );
        }
        Outcome::Stopped(error) => {
            uploads(app).remove(task);
            abort_remote(&file_id);
            if error.code == ShareErrorCode::Cancelled {
                emit(app, task, ShareUploadUpdate::Cancelled);
            } else {
                tracing::info!(%task, code = ?error.code, "envoi abandonné");
                emit(
                    app,
                    task,
                    ShareUploadUpdate::Failed {
                        error,
                        resumable: false,
                    },
                );
            }
        }
    }
}

/// `DELETE /share/files/:id/upload`, au mieux (le serveur nettoie aussi les envois oubliés).
fn abort_remote(file_id: &str) {
    let Ok((config, token)) = account() else {
        return;
    };
    if let Ok(request) = share::abort_upload(&config, &token, file_id)
        && let Err(e) = call(&request)
    {
        tracing::warn!(file = %file_id, code = ?e.code, "abandon de l'envoi refusé");
    }
}

/// Erreur passagère (réseau, serveur indisponible) : l'envoi se met en pause au lieu de
/// s'arrêter.
fn transient(error: &ShareError) -> bool {
    matches!(
        error.code,
        ShareErrorCode::Network | ShareErrorCode::Unavailable | ShareErrorCode::Server
    )
}

/// URL signées des parts encore à envoyer, avec leur heure de délivrance.
struct Urls {
    known: HashMap<u32, (String, Instant)>,
}

impl Urls {
    /// URL fraîche de `number` ; sinon, en demande un lot (100 au plus, à partir de `number`).
    fn get(&mut self, upload: &Upload, number: u32, force: bool) -> Result<String, ShareError> {
        if !force
            && let Some((url, at)) = self.known.get(&number)
            && at.elapsed() < URL_FRESH_FOR
        {
            return Ok(url.clone());
        }
        let count = share::part_count(upload.bytes, upload.part_size);
        let wanted: Vec<u32> = (u64::from(number)..=count)
            .filter_map(|n| u32::try_from(n).ok())
            .filter(|n| !upload.done.contains_key(n))
            .take(share::MAX_PARTS_PER_CALL)
            .collect();
        let (config, token) = account()?;
        let request = share::request_parts(&config, &token, &upload.file_id, &wanted)?;
        let urls = share::parse_part_urls(&call(&request)?, &wanted)?;
        let now = Instant::now();
        for (n, url) in urls {
            self.known.insert(n, (url, now));
        }
        self.known
            .get(&number)
            .map(|(url, _)| url.clone())
            .ok_or_else(|| ShareError::new(ShareErrorCode::Server, "missing part url"))
    }
}

/// Progression de tout l'envoi, limitée à une toutes les 250 ms.
struct Progress<'a> {
    app: &'a AppHandle,
    task: &'a str,
    total: u64,
    /// Octets des parts finies avant cette session (reprise).
    already: u64,
    began: Instant,
    last: Option<Instant>,
}

impl Progress<'_> {
    fn send(&mut self, sent: u64) {
        if self.last.is_some_and(|at| at.elapsed() < PROGRESS_EVERY) {
            return;
        }
        self.last = Some(Instant::now());
        let fraction = sent as f64 / self.total.max(1) as f64;
        // Le débit ne compte que ce qui part pendant cette session.
        let session_eta = eta(
            self.began,
            sent.saturating_sub(self.already),
            self.total.saturating_sub(self.already),
        );
        emit(
            self.app,
            self.task,
            ShareUploadUpdate::Progress {
                progress: fraction.clamp(0.0, 1.0),
                eta_s: session_eta,
            },
        );
    }
}

/// Lit une part du fichier en comptant les octets (progression, annulation).
struct PartReader<'a, 'b> {
    inner: std::io::Take<std::fs::File>,
    sent: u64,
    before: u64,
    progress: &'a mut Progress<'b>,
    cancel: &'a AtomicBool,
}

impl Read for PartReader<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("cancelled"));
        }
        let n = self.inner.read(buf)?;
        self.sent += n as u64;
        self.progress.send(self.before + self.sent);
        Ok(n)
    }
}

/// PUT d'une part sur son URL signée ; rend l'ETag de R2.
fn put_part(
    upload: &Upload,
    number: u32,
    url: &str,
    before: u64,
    progress: &mut Progress<'_>,
    cancel: &AtomicBool,
) -> Result<String, ShareError> {
    let network =
        |e: &dyn std::fmt::Display| ShareError::new(ShareErrorCode::Network, e.to_string());
    let (offset, len) = share::part_range(number, upload.bytes, upload.part_size);
    let mut file = std::fs::File::open(&upload.path)
        .map_err(|e| ShareError::new(ShareErrorCode::Invalid, e.to_string()))?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| ShareError::new(ShareErrorCode::Invalid, e.to_string()))?;
    let mut reader = PartReader {
        inner: file.take(len),
        sent: 0,
        before,
        progress,
        cancel,
    };
    // Longueur annoncée : une URL signée de R2 refuse un envoi par morceaux (`chunked`).
    let response = transfer_agent()
        .put(url)
        .header("content-length", len.to_string())
        .send(ureq::SendBody::from_reader(&mut reader))
        .map_err(|e| network(&e))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(ShareError::new(
            ShareErrorCode::Network,
            format!("part {number} answered {status}"),
        ));
    }
    response
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .and_then(share::clean_etag)
        .ok_or_else(|| ShareError::new(ShareErrorCode::Server, "part without etag"))
}

/// Attend `duration`, en regardant l'annulation toutes les 100 ms.
fn wait(cancel: &AtomicBool, duration: Duration) {
    let until = Instant::now() + duration;
    while Instant::now() < until && !cancel.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn send_parts(app: &AppHandle, task: &str, mut upload: Upload, cancel: &AtomicBool) -> Outcome {
    let cancelled = || ShareError::new(ShareErrorCode::Cancelled, "cancelled");
    let count = share::part_count(upload.bytes, upload.part_size);
    let part_len = |n: u32| share::part_range(n, upload.bytes, upload.part_size).1;
    let already: u64 = upload.done.keys().map(|n| part_len(*n)).sum();
    let mut progress = Progress {
        app,
        task,
        total: upload.bytes,
        already,
        began: Instant::now(),
        last: None,
    };
    let mut urls = Urls {
        known: HashMap::new(),
    };
    let mut sent = already;
    for number in (1..=count).filter_map(|n| u32::try_from(n).ok()) {
        if upload.done.contains_key(&number) {
            continue;
        }
        let mut last_error = None;
        for attempt in 1..=TRIES_PER_PART {
            if cancel.load(Ordering::SeqCst) {
                return Outcome::Stopped(cancelled());
            }
            // Un nouvel essai redemande l'URL : elle a pu expirer.
            let result = urls
                .get(&upload, number, attempt > 1)
                .and_then(|url| put_part(&upload, number, &url, sent, &mut progress, cancel));
            match result {
                Ok(etag) => {
                    upload.done.insert(number, etag);
                    sent += part_len(number);
                    last_error = None;
                    break;
                }
                Err(_) if cancel.load(Ordering::SeqCst) => {
                    return Outcome::Stopped(cancelled());
                }
                Err(e) if transient(&e) => {
                    tracing::info!(%task, number, attempt, detail = %e.detail, "part à renvoyer");
                    last_error = Some(e);
                    wait(cancel, Duration::from_secs(u64::from(attempt) * 2));
                }
                // Refus de l'API (compte, offre, fichier effacé) : pas la peine d'insister.
                Err(e) => return Outcome::Stopped(e),
            }
        }
        if let Some(e) = last_error {
            return Outcome::Paused(upload, e);
        }
    }
    progress.last = None;
    progress.send(upload.bytes);
    let parts: Vec<(u32, String)> = upload
        .done
        .iter()
        .map(|(n, etag)| (*n, etag.clone()))
        .collect();
    let finished = account().and_then(|(config, token)| {
        call(&share::complete(&config, &token, &upload.file_id, &parts)?)
    });
    match finished {
        Ok(_) => Outcome::Done,
        Err(e) if transient(&e) => Outcome::Paused(upload, e),
        Err(e) => Outcome::Stopped(e),
    }
}

/// Fermeture de l'app : chaque envoi, en cours ou en pause, est abandonné côté serveur.
pub fn cancel_all(app: &AppHandle) {
    let ids: Vec<String> = {
        let all = uploads(app);
        for entry in all.values() {
            entry.cancel.store(true, Ordering::SeqCst);
        }
        all.values().map(|e| e.file_id.clone()).collect()
    };
    for file_id in ids {
        abort_remote(&file_id);
    }
}

// ---------------------------------------------------------------------------------------
// Commandes de l'UI (`components/share`)
// ---------------------------------------------------------------------------------------

/// Envoie un export sur le stockage cloud. Refus immédiats (offre, quota, taille) en erreur ;
/// la suite arrive par `ShareUploadEvent`.
#[tauri::command]
#[specta::specta]
pub async fn share_upload(path: String, app: AppHandle) -> Result<ShareUploadStarted, ShareError> {
    blocking(move || start(&app, Path::new(&path))).await
}

/// Reprend un envoi en pause : seules les parts manquantes partent.
#[tauri::command]
#[specta::specta]
pub fn share_upload_resume(task: String, app: AppHandle) -> Result<(), ShareError> {
    let upload = uploads(&app)
        .get_mut(&task)
        .and_then(|entry| entry.paused.take())
        .ok_or_else(|| ShareError::new(ShareErrorCode::NotFound, "no paused upload"))?;
    launch(&app, &task, upload);
    Ok(())
}

/// Annule un envoi : en cours, le thread s'arrête et l'abandonne côté serveur ; en pause, il
/// est abandonné tout de suite.
#[tauri::command]
#[specta::specta]
pub async fn share_upload_cancel(task: String, app: AppHandle) -> Result<(), ShareError> {
    let paused = {
        let mut all = uploads(&app);
        let entry = all
            .get(&task)
            .ok_or_else(|| ShareError::new(ShareErrorCode::NotFound, "no upload"))?;
        entry.cancel.store(true, Ordering::SeqCst);
        if entry.paused.is_some() {
            all.remove(&task).map(|e| e.file_id)
        } else {
            None
        }
    };
    if let Some(file_id) = paused {
        blocking(move || {
            abort_remote(&file_id);
            Ok(())
        })
        .await?;
        emit(&app, &task, ShareUploadUpdate::Cancelled);
    }
    Ok(())
}

/// Crée le lien d'un fichier en ligne avec les réglages proposés ; `expires_at` (ISO 8601) est
/// calculé par l'UI (30 jours). Le reste se règle sur le site.
#[tauri::command]
#[specta::specta]
pub async fn share_create_link(
    file_id: String,
    expires_at: String,
) -> Result<CreatedLink, ShareError> {
    blocking(move || {
        let (config, token) = account()?;
        share::parse_created_link(&call(&share::create_link(
            &config,
            &token,
            &file_id,
            &expires_at,
        )?)?)
    })
    .await
}

/// Ouvre le tableau de bord du site (`/dashboard?file=<id>`, sinon `#cloud`) : liens,
/// réglages, vues et stockage s'y gèrent.
#[tauri::command]
#[specta::specta]
pub fn share_open_site(file_id: Option<String>) -> Result<(), ShareError> {
    let file = file_id.as_deref().filter(|id| share::is_id(id));
    let url = crate::account::cloud_page_url(file)
        .ok_or_else(|| ShareError::new(ShareErrorCode::NotConfigured, "no site address"))?;
    crate::feedback::open_url(&url).map_err(|e| ShareError::new(ShareErrorCode::Network, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_passing_failures_pause_an_upload() {
        let e = |code| ShareError::new(code, "");
        assert!(transient(&e(ShareErrorCode::Network)));
        assert!(transient(&e(ShareErrorCode::Unavailable)));
        assert!(!transient(&e(ShareErrorCode::Quota)));
        assert!(!transient(&e(ShareErrorCode::SignedOut)));
    }

    #[test]
    fn a_folder_or_a_missing_file_is_not_shared() {
        let dir = std::env::temp_dir();
        assert_eq!(describe(&dir).unwrap_err().code, ShareErrorCode::Invalid);
        let missing = dir.join("bobine-share-missing.mp4");
        assert_eq!(
            describe(&missing).unwrap_err().code,
            ShareErrorCode::Invalid
        );
    }
}
