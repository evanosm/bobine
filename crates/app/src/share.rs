//! Partage d'un export par un lien (`docs/compte/partage.md` §4, §8, §9) : version web faite sur
//! la machine, envoi multipart sur le stockage cloud par l'API Bobine, puis un lien aux réglages
//! proposés. Régler les liens, voir les vues et gérer le stockage se fait sur le site (tableau de
//! bord, `share_open_site`), pas dans l'app. Requêtes construites par `editor_account::share`,
//! envoyées avec le jeton du compte.
//!
//! - `share_upload` rend tout de suite une tâche ; un thread sonde l'export (`inspect_for_web`) :
//!   déjà lisible par les navigateurs, il part tel quel (ou recopié en MP4 `faststart` sans
//!   réencodage) ; sinon la version web est fabriquée par l'encodeur H.264 des exports (matériel
//!   d'abord, jamais libx264), phase « préparation » avec son avancement. Offre, taille et stockage
//!   sont vérifiés AVANT un réencodage. Affiche JPEG tirée en local.
//! - Puis `POST /share/files` (`web_ready`), événement `Opened` (l'UI crée le lien), parts de 64 Mo
//!   sur des URL signées (lots de 100, renouvelées avant leur heure, 3 essais par part), PUT de
//!   l'affiche, `complete` : le fichier est aussitôt prêt à regarder.
//! - Une part qui échoue trois fois met l'envoi en pause : les parts déjà parties sont gardées,
//!   `share_upload_resume` n'envoie que les autres. Annuler (ou fermer l'app) abandonne l'envoi
//!   côté serveur (`DELETE /share/files/:id/upload`). Les fichiers fabriqués (`<données>/share-work`)
//!   sont supprimés à la fin, à l'abandon et à la fermeture de l'app.

use crate::account::{config, fresh_session, send_raw};
use crate::cloud_render::{eta, millis, transfer_agent};
use editor_account::share::{self, CreatedLink, ShareError, ShareErrorCode, ShareFileInfo};
use editor_account::{ApiRequest, AuthConfig};
use editor_media::WebPlan;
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

/// Ce que l'UI reçoit au démarrage d'un partage (le fichier en ligne vient ensuite : `Opened`).
#[derive(Debug, Clone, Serialize, Type)]
pub struct ShareUploadStarted {
    /// Id local de la tâche (barre des tâches de fond, annuler, reprendre).
    pub task: String,
    pub name: String,
    /// Taille de l'export choisi (la version web envoyée peut être plus petite).
    pub bytes: u64,
}

/// Nouvelles d'un partage.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ShareUploadUpdate {
    /// Fabrication de la version web sur la machine (réencodage ou recopie).
    Preparing {
        progress: f64,
    },
    /// Fichier ouvert côté serveur : le lien peut être créé. `bytes` = ce qui part.
    Opened {
        file_id: String,
        bytes: u64,
    },
    Progress {
        progress: f64,
        eta_s: Option<u32>,
    },
    /// Le fichier est en ligne, version web comprise.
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
    /// Fichier envoyé : l'export lui-même ou sa version web fabriquée.
    path: PathBuf,
    file_id: String,
    bytes: u64,
    part_size: u64,
    /// Parts envoyées : numéro → ETag.
    done: BTreeMap<u32, String>,
    /// Affiche JPEG et son PUT signé (§9), envoyée avant `complete`.
    poster: Option<(PathBuf, String)>,
}

struct Entry {
    cancel: Arc<AtomicBool>,
    /// `Some` quand l'envoi est en pause (une part a échoué trois fois).
    paused: Option<Upload>,
    /// `None` pendant la préparation (rien d'ouvert côté serveur).
    file_id: Option<String>,
    /// Dossier des fichiers fabriqués pour ce partage.
    work: PathBuf,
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
        Ok((status, body)) => {
            // Accord du compte manquant : la page s'ouvre (une fois par session).
            crate::account::note_consent_refusal(status, &body);
            Err(share::refusal(status, &body))
        }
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

/// Dossier des fichiers fabriqués pour les partages (version web, affiche).
fn work_root(app: &AppHandle) -> PathBuf {
    crate::paths::data_dir(app)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("share-work")
}

fn start(app: &AppHandle, path: &Path) -> Result<ShareUploadStarted, ShareError> {
    let info = describe(path)?;
    // Sans compte, inutile de fabriquer quoi que ce soit.
    account()?;
    let task = editor_core::ids::new_id();
    let work = work_root(app).join(&task);
    let cancel = Arc::new(AtomicBool::new(false));
    uploads(app).insert(
        task.clone(),
        Entry {
            cancel: cancel.clone(),
            paused: None,
            file_id: None,
            work: work.clone(),
        },
    );
    let (app2, task2, source) = (app.clone(), task.clone(), path.to_path_buf());
    std::thread::spawn(move || {
        let outcome = prepare_and_open(&app2, &task2, &source, &work, &cancel)
            .map(|upload| send_parts(&app2, &task2, upload, &cancel));
        let outcome = outcome.unwrap_or_else(Outcome::Stopped);
        settle(&app2, &task2, outcome);
    });
    tracing::info!(%task, bytes = info.bytes, "partage d'un export lancé");
    Ok(ShareUploadStarted {
        task,
        name: info.name,
        bytes: info.bytes,
    })
}

/// Avancement de la préparation, limité à un message toutes les 250 ms.
fn preparing(app: &AppHandle, task: &str) -> impl FnMut(f64) {
    let (app, task) = (app.clone(), task.to_owned());
    let mut last: Option<Instant> = None;
    move |progress| {
        if last.is_some_and(|at| at.elapsed() < PROGRESS_EVERY) && progress < 1.0 {
            return;
        }
        last = Some(Instant::now());
        emit(&app, &task, ShareUploadUpdate::Preparing { progress });
    }
}

/// Taille prévue d'une version web fabriquée (débit visé, son compris), pour les refus d'avance.
fn estimated_web_bytes(duration_ms: u64) -> u64 {
    let bits = editor_media::WEB_BITRATE + editor_media::WEB_AUDIO_BITRATE;
    duration_ms.saturating_mul(bits) / 8_000
}

/// Ce qui part, après préparation si besoin : le fichier lui-même ou sa version web.
fn prepare(
    app: &AppHandle,
    task: &str,
    source: &Path,
    work: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf, ShareError> {
    let invalid =
        |e: &dyn std::fmt::Display| ShareError::new(ShareErrorCode::Invalid, e.to_string());
    let facts = editor_media::inspect_for_web(source).map_err(|e| invalid(&e))?;
    let plan = editor_media::web_plan(&facts);
    tracing::info!(%task, ?plan, codec = %facts.video_codec, "version web d'un partage");
    if plan == WebPlan::AsIs {
        return Ok(source.to_path_buf());
    }
    std::fs::create_dir_all(work).map_err(|e| invalid(&e))?;
    let web = work.join("web.mp4");
    let mut progress = preparing(app, task);
    progress(0.0);
    if plan == WebPlan::Remux {
        editor_media::remux_faststart(source, &web).map_err(|e| invalid(&e))?;
        progress(1.0);
        return Ok(web);
    }
    // Réencodage : offre, taille et stockage vérifiés d'abord (plusieurs minutes pour rien sinon).
    let info = describe(source)?;
    let (config, token) = account()?;
    check_before(
        &config,
        &token,
        crate::account::current_plan(),
        estimated_web_bytes(info.duration_ms),
    )?;
    let probe = editor_media::probe(source).map_err(|e| invalid(&e))?;
    let fps = probe
        .video
        .map(|v| v.fps)
        .unwrap_or(editor_core::Rational::new_unchecked(30, 1));
    let (width, height) = editor_media::web_size(facts.width, facts.height);
    let encoders = editor_media::available_video_encoders();
    let video = editor_media::web_encoder(&encoders, width, height, editor_media::web_fps(fps))
        .ok_or_else(|| ShareError::new(ShareErrorCode::Invalid, "no h264 encoder"))?;
    tracing::info!(%task, encoder = %video.encoder, width, height, "réencodage pour le web");
    let stop = || cancel.load(Ordering::SeqCst);
    editor_media::transcode_for_web(source, &web, &video, &mut progress, &stop).map_err(|e| {
        if editor_media::web_cancelled(&e) {
            ShareError::new(ShareErrorCode::Cancelled, "cancelled")
        } else {
            invalid(&e)
        }
    })?;
    Ok(web)
}

/// Prépare la version web et son affiche, puis ouvre l'envoi côté serveur.
fn prepare_and_open(
    app: &AppHandle,
    task: &str,
    source: &Path,
    work: &Path,
    cancel: &AtomicBool,
) -> Result<Upload, ShareError> {
    let sent = prepare(app, task, source, work, cancel)?;
    if cancel.load(Ordering::SeqCst) {
        return Err(ShareError::new(ShareErrorCode::Cancelled, "cancelled"));
    }
    // Affiche : sans elle, la page montre une image neutre ; pas une raison d'arrêter.
    let poster_file = work.join("poster.jpg");
    let poster_ok = std::fs::create_dir_all(work).is_ok()
        && editor_media::poster_jpeg(&sent, &poster_file)
            .inspect_err(|e| tracing::warn!(%task, error = %e, "affiche non tirée"))
            .is_ok();
    let mut info = describe(&sent)?;
    // Le nom affiché reste celui de l'export (la version web s'appelle `web.mp4`).
    info.name = describe(source)?.name;
    let (config, token) = account()?;
    let body = call(&share::create_file(&config, &token, &info))?;
    let opened = share::parse_upload_start(&body, info.bytes)?;
    if let Some(entry) = uploads(app).get_mut(task) {
        entry.file_id = Some(opened.file_id.clone());
    }
    emit(
        app,
        task,
        ShareUploadUpdate::Opened {
            file_id: opened.file_id.clone(),
            bytes: info.bytes,
        },
    );
    tracing::info!(%task, file = %opened.file_id, bytes = info.bytes, "envoi ouvert");
    Ok(Upload {
        path: sent,
        file_id: opened.file_id,
        bytes: info.bytes,
        part_size: opened.part_size,
        done: BTreeMap::new(),
        poster: opened
            .poster_url
            .filter(|_| poster_ok)
            .map(|url| (poster_file, url)),
    })
}

fn launch(app: &AppHandle, task: &str, upload: Upload) {
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(entry) = uploads(app).get_mut(task) {
        entry.cancel = cancel.clone();
        entry.paused = None;
    }
    let app = app.clone();
    let task = task.to_owned();
    std::thread::spawn(move || {
        let outcome = send_parts(&app, &task, upload, &cancel);
        settle(&app, &task, outcome);
    });
}

/// Ce que le thread rend : fini, en pause (reprenable) ou abandonné.
enum Outcome {
    Done(String),
    Paused(Upload, ShareError),
    Stopped(ShareError),
}

/// Supprime les fichiers fabriqués d'un partage (rien si l'export est parti tel quel).
fn clean_work(work: &Path) {
    if work.exists()
        && let Err(e) = std::fs::remove_dir_all(work)
    {
        tracing::warn!(error = %e, "fichiers de partage non supprimés");
    }
}

fn settle(app: &AppHandle, task: &str, outcome: Outcome) {
    match outcome {
        Outcome::Done(file_id) => {
            if let Some(entry) = uploads(app).remove(task) {
                clean_work(&entry.work);
            }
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
            if let Some(entry) = uploads(app).remove(task) {
                clean_work(&entry.work);
                if let Some(file_id) = entry.file_id {
                    abort_remote(&file_id);
                }
            }
            if error.code == ShareErrorCode::Cancelled {
                emit(app, task, ShareUploadUpdate::Cancelled);
            } else {
                tracing::info!(%task, code = ?error.code, "partage abandonné");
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
    if let Some((file, url)) = &upload.poster {
        // Au mieux : sans affiche, la page garde une image neutre.
        if let Err(e) = put_poster(file, url) {
            tracing::warn!(%task, detail = %e.detail, "affiche non envoyée");
        }
    }
    let parts: Vec<(u32, String)> = upload
        .done
        .iter()
        .map(|(n, etag)| (*n, etag.clone()))
        .collect();
    let finished = account().and_then(|(config, token)| {
        call(&share::complete(&config, &token, &upload.file_id, &parts)?)
    });
    match finished {
        Ok(_) => Outcome::Done(upload.file_id),
        Err(e) if transient(&e) => Outcome::Paused(upload, e),
        Err(e) => Outcome::Stopped(e),
    }
}

/// PUT de l'affiche JPEG sur son URL signée (§9), deux essais.
fn put_poster(file: &Path, url: &str) -> Result<(), ShareError> {
    let bytes =
        std::fs::read(file).map_err(|e| ShareError::new(ShareErrorCode::Invalid, e.to_string()))?;
    let mut last = ShareError::new(ShareErrorCode::Network, "poster");
    for _ in 0..2 {
        match transfer_agent()
            .put(url)
            .header("content-type", "image/jpeg")
            .send(&bytes[..])
        {
            Ok(r) if r.status().is_success() => return Ok(()),
            Ok(r) => {
                last = ShareError::new(ShareErrorCode::Network, format!("poster {}", r.status()))
            }
            Err(e) => last = ShareError::new(ShareErrorCode::Network, e.to_string()),
        }
    }
    Err(last)
}

/// Fermeture de l'app : chaque partage, en préparation, en cours ou en pause, est abandonné
/// côté serveur et ses fichiers fabriqués supprimés.
pub fn cancel_all(app: &AppHandle) {
    let ids: Vec<String> = {
        let all = uploads(app);
        for entry in all.values() {
            entry.cancel.store(true, Ordering::SeqCst);
        }
        all.values().filter_map(|e| e.file_id.clone()).collect()
    };
    for file_id in ids {
        abort_remote(&file_id);
    }
    clean_work(&work_root(app));
}

// ---------------------------------------------------------------------------------------
// Commandes de l'UI (`components/share`)
// ---------------------------------------------------------------------------------------

/// Partage un export : rend la tâche tout de suite (fichier illisible ou sans compte : erreur),
/// la suite (préparation, ouverture, envoi, refus du serveur) arrive par `ShareUploadEvent`.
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

/// Annule un partage : en préparation ou en cours, le thread s'arrête (fichiers supprimés, envoi
/// abandonné côté serveur) ; en pause, tout est abandonné tout de suite.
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
            all.remove(&task)
        } else {
            None
        }
    };
    if let Some(entry) = paused {
        clean_work(&entry.work);
        if let Some(file_id) = entry.file_id {
            blocking(move || {
                abort_remote(&file_id);
                Ok(())
            })
            .await?;
        }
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

/// État de la version web d'un fichier (`GET /share/files/:id`).
fn web_state(
    config: &AuthConfig,
    token: &str,
    file_id: &str,
) -> Result<share::ShareWebState, ShareError> {
    share::parse_web_state(&call(&share::file_status(config, token, file_id)?)?)
}

/// Refus prévisible d'un export de `bytes` octets à partager, d'après les compteurs du serveur.
fn check_before(
    config: &AuthConfig,
    token: &str,
    plan: editor_account::Plan,
    bytes: u64,
) -> Result<(), ShareError> {
    if plan == editor_account::Plan::Free {
        return Err(ShareError::new(ShareErrorCode::Plan, "plan"));
    }
    let space = share::parse_space(&call(&share::list_files(config, token))?)?;
    match share::refusal_before(plan, &space, bytes) {
        Some(refused) => Err(refused),
        None => Ok(()),
    }
}

/// « Exporter et partager » (§8) : refus d'offre, de connexion, de taille, de stockage ou de
/// liens annoncé AVANT le rendu, d'après la taille estimée par les réglages d'export.
#[tauri::command]
#[specta::specta]
pub async fn share_preflight(bytes: u64) -> Result<(), ShareError> {
    blocking(move || {
        let (config, token) = account()?;
        check_before(&config, &token, crate::account::current_plan(), bytes)
    })
    .await
}

/// Où en est la version web d'un fichier envoyé : l'UI la suit jusqu'à `ready` ou `failed`.
#[tauri::command]
#[specta::specta]
pub async fn share_web_state(file_id: String) -> Result<share::ShareWebState, ShareError> {
    blocking(move || {
        let (config, token) = account()?;
        web_state(&config, &token, &file_id)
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
    fn a_reencoded_minute_is_estimated_at_the_web_bitrate_before_any_work() {
        // 60 s × (8 Mb/s + 160 kb/s) / 8 = 61,2 Mo.
        assert_eq!(estimated_web_bytes(60_000), 61_200_000);
    }

    #[test]
    fn the_files_made_for_a_share_are_removed_with_their_folder() {
        let work = std::env::temp_dir().join("bobine-share-work-test");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("web.mp4"), b"x").unwrap();
        std::fs::write(work.join("poster.jpg"), b"x").unwrap();
        clean_work(&work);
        assert!(!work.exists());
        // Export parti tel quel : aucun dossier, rien à faire.
        clean_work(&work);
    }

    #[test]
    fn only_passing_failures_pause_an_upload() {
        let e = |code| ShareError::new(code, "");
        assert!(transient(&e(ShareErrorCode::Network)));
        assert!(transient(&e(ShareErrorCode::Unavailable)));
        assert!(!transient(&e(ShareErrorCode::Quota)));
        assert!(!transient(&e(ShareErrorCode::SignedOut)));
    }

    /// Faux serveur de l'API : répond, dans l'ordre, une réponse `(statut, corps)` par
    /// requête et rend les lignes de requête reçues (`GET /api/share/files/f1`).
    fn fake_api(
        answers: Vec<(u16, &'static str)>,
    ) -> (AuthConfig, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (status, body) in answers {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                seen.push(line.trim().rsplit_once(' ').unwrap().0.to_owned());
                // En-têtes lus jusqu'à la ligne vide (aucun corps en GET).
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                }
                let mut stream = stream;
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            seen
        });
        let config = AuthConfig {
            supabase_url: "http://127.0.0.1".into(),
            anon_key: "anon".into(),
            api_url: format!("http://127.0.0.1:{port}/api"),
        };
        (config, server)
    }

    #[test]
    fn the_web_version_is_followed_on_the_single_file_route_until_ready() {
        let (config, server) = fake_api(vec![
            (200, r#"{"id":"f1","web":"uploading"}"#),
            (200, r#"{"id":"f1","web":"pending"}"#),
            (
                200,
                r#"{"id":"f1","web":"ready","poster_url":"https://r2.example/p.jpg"}"#,
            ),
            (404, r#"{"error":{"code":"not_found"}}"#),
        ]);
        let states: Vec<_> = (0..4).map(|_| web_state(&config, "acc", "f1")).collect();
        assert_eq!(states[0], Ok(share::ShareWebState::Uploading));
        assert_eq!(states[1], Ok(share::ShareWebState::Pending));
        assert_eq!(states[2], Ok(share::ShareWebState::Ready));
        assert_eq!(
            states[3].clone().unwrap_err().code,
            ShareErrorCode::NotFound
        );
        let seen = server.join().unwrap();
        assert!(
            seen.iter().all(|l| l == "GET /api/share/files/f1"),
            "{seen:?}"
        );
    }

    #[test]
    fn a_full_storage_or_a_free_plan_is_refused_before_the_render() {
        use editor_account::Plan;
        let (config, server) = fake_api(vec![
            (
                200,
                r#"{"used":9500000000,"limit":10000000000,"links_active":0,"links_limit":3,"files":[]}"#,
            ),
            (
                200,
                r#"{"used":0,"limit":200000000000,"links_active":12,"links_limit":null,"files":[]}"#,
            ),
        ]);
        let full = check_before(&config, "acc", Plan::Starter, 800_000_000).unwrap_err();
        assert_eq!(
            (full.code, full.used, full.limit),
            (
                ShareErrorCode::Quota,
                Some(9_500_000_000),
                Some(10_000_000_000)
            )
        );
        assert_eq!(check_before(&config, "acc", Plan::Pro, 800_000_000), Ok(()));
        // Gratuit : refusé sans appeler le serveur (il n'a répondu qu'aux deux premières).
        assert_eq!(
            check_before(&config, "acc", Plan::Free, 1)
                .unwrap_err()
                .code,
            ShareErrorCode::Plan
        );
        assert_eq!(server.join().unwrap(), vec!["GET /api/share/files"; 2]);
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
