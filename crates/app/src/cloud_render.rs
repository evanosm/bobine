//! Rendu cloud des plugins (`cloud.render.*`, `docs/plugins/cloud-gpu.md` §5) : un plugin
//! (Scaline, Smoothine) fait rendre un clip sur un GPU distant, payé en crédits.
//!
//! - Conditions revérifiées à chaque appel : plugin activé, compatible, permission `cloud:render`
//!   ACCORDÉE, paquet de la marketplace (ou source de développement), jamais un fichier installé à
//!   la main. Le plugin ne voit JAMAIS le jeton du compte : Bobine appelle l'API elle-même.
//! - `start` recopie la plage utilisée du média du clip sans réencodage
//!   (`editor_media::copy_video_range`, depuis l'image clé précédente) dans
//!   `<données>/cloud-uploads/`, réserve la tâche (`POST /gpu/jobs`) et rend son id. La suite vit
//!   dans un thread par tâche, qui continue si le panneau du plugin se ferme : envoi (PUT sur l'URL
//!   signée), suivi (`GET /gpu/jobs/:id` toutes les 3 s), téléchargement dans le dossier des rendus
//!   (comme `media.encode`, sous `.part`), import par le chemin habituel (sondage, empreinte,
//!   `ImportMedia` + `SetMediaInfo`, fichier HOSTILE), puis événement `done`.
//! - Annuler (`cancel`, plugin désactivé ou désinstallé, fermeture de l'app) : `DELETE` côté
//!   serveur, fichiers partiels supprimés. Aucune erreur rendue au plugin ne cite un chemin.

use crate::account::{config, fresh_session, send_raw};
use crate::extensions::{Extensions, with_registry};
use crate::native_worker::plugin_allowed;
use crate::plugin_encode::{file_stem, import_transaction, part_of, renders_dir};
use editor_account::gpu::{self, GpuRefusal, GpuSource};
use editor_account::{ApiRequest, AuthConfig};
use editor_core::ids::{ClipId, MediaId, new_id};
use editor_core::model::{ClipSource, MediaKind};
use editor_core::{Flicks, Rational};
use editor_extensions::Permission;
use editor_extensions::native::{NativeError, codes};
use editor_extensions::registry::Source;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// Sondage de l'état d'une tâche (le contrat demande 2 à 5 s).
const POLL_EVERY: Duration = Duration::from_secs(3);
/// Sans réponse du serveur pendant ce temps, la tâche est abandonnée (`offline`).
const OFFLINE_AFTER: Duration = Duration::from_secs(30 * 60);
/// Progression envoyée au plus toutes les 250 ms.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// Tâches suivies en même temps par l'app (le serveur limite aussi par offre).
const MAX_JOBS: usize = 4;
/// Plus gros résultat accepté (4K à 80 Mb/s pendant 80 min de ralenti ×8, avec de la marge).
const MAX_DOWNLOAD: u64 = 64 * 1024 * 1024 * 1024;
/// Paramètres d'un appel, en JSON.
const MAX_PARAMS: usize = 64 * 1024;
const MAX_LABEL: usize = 200;

/// `cloud.render.estimate` / `start` : le clip, l'opération et ses paramètres (JSON).
#[derive(Debug, Clone, Deserialize, Type)]
pub struct CloudRequest {
    pub clip: String,
    pub op: String,
    /// Paramètres de `op`, en JSON (validés ici puis par le serveur).
    pub params: String,
}

/// Réponse de `cloud.render.estimate` (§5.1).
#[derive(Debug, Clone, Serialize, Type)]
pub struct CloudEstimate {
    pub available: bool,
    /// `signed_out`, `no_credits`, `too_long`, `too_large`, `offline`, `plan`, `consent`,
    /// `too_many_jobs`, `too_many_cancels`, `daily_budget` (SDK 0.8.1).
    pub reason: Option<String>,
    pub credits: u32,
    pub credits_left: i32,
    pub eta_s: u32,
    /// Crédits débités au moins dès qu'une machine est demandée, même annulée (§7).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_credits: Option<u32>,
    /// `too_many_jobs`, `too_many_cancels` : secondes avant de réessayer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u32>,
    pub source: GpuSource,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct CloudStarted {
    pub job: String,
}

/// Étape d'une tâche, pour l'événement `cloud.progress`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CloudPhase {
    Upload,
    Queued,
    Render,
    Download,
    Import,
}

/// Nouvelles d'une tâche : `cloud.progress`, `cloud.done` ou `cloud.failed` côté plugin.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CloudUpdate {
    Progress {
        job: String,
        phase: CloudPhase,
        progress: f64,
        eta_s: Option<u32>,
        /// Phase `queued` : entrée dans la file (ISO 8601), pour le temps d'attente d'une machine.
        #[serde(skip_serializing_if = "Option::is_none")]
        queued_since: Option<String>,
    },
    /// Le média est importé dans le projet, pas encore posé sur le clip.
    Done {
        job: String,
        media: String,
        /// Point d'entrée dans le média reçu qui correspond au début du clip (flicks).
        source_in: Flicks,
        credits: u32,
    },
    Failed {
        job: String,
        code: String,
        message: String,
        refunded: bool,
    },
}

/// Événement Tauri relayé par `pluginHost.ts` au seul plugin `extension`.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ExtensionCloud {
    pub extension: String,
    pub update: CloudUpdate,
}

struct Job {
    extension: String,
    cancel: Arc<AtomicBool>,
}

/// Les tâches suivies, par id du serveur (géré par Tauri, `app.manage`).
#[derive(Default)]
pub struct CloudJobs(Mutex<HashMap<String, Job>>);

fn jobs(app: &AppHandle) -> std::sync::MutexGuard<'_, HashMap<String, Job>> {
    app.state::<CloudJobs>()
        .inner()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

fn refused(refusal: GpuRefusal) -> NativeError {
    NativeError {
        retry_after: refusal.retry_after,
        ..NativeError::new(&refusal.code, refusal.message)
    }
}

fn failed(code: &str, error: impl std::fmt::Display, message: &str) -> NativeError {
    tracing::warn!(%error, code, "rendu cloud : {message}");
    NativeError::new(code, message)
}

/// Plugin activé, `cloud:render` accordée, et paquet publié par la marketplace (ou en
/// développement) : un paquet installé depuis un fichier n'y a pas droit.
fn allowed(app: &AppHandle, id: &str) -> Result<(), NativeError> {
    plugin_allowed(
        app,
        id,
        &[Permission::CloudRender],
        "cloud.render needs the cloud:render permission",
    )?;
    let state = app.state::<Extensions>();
    let source = with_registry(app, &state, |registry| {
        Ok(registry
            .list()?
            .into_iter()
            .find(|e| e.id == id)
            .map(|e| e.source))
    })
    .map_err(|e| NativeError::new(codes::NOT_ALLOWED, e.to_string()))?;
    match source {
        Some(Source::Marketplace | Source::Dev { .. }) => Ok(()),
        _ => Err(NativeError::new(
            codes::NOT_ALLOWED,
            "cloud.render is reserved to plugins from the marketplace",
        )),
    }
}

/// Ce qu'il faut envoyer : le fichier du média, la plage utilisée par le clip, ce qu'on déclare.
struct Clip {
    project: String,
    path: PathBuf,
    start: Flicks,
    end: Flicks,
    width: u32,
    height: u32,
    fps: Rational,
    name: String,
}

fn resolve(app: &AppHandle, clip: &str) -> Result<Clip, NativeError> {
    let invalid = |m: &str| NativeError::new(codes::INVALID_PARAMS, m);
    let project = crate::project::current_project(app);
    let wanted = ClipId::new(clip.to_owned());
    let clip = project
        .sequences
        .iter()
        .flat_map(|s| s.tracks.iter())
        .flat_map(|t| t.clips.iter())
        .find(|c| c.id == wanted)
        .ok_or_else(|| invalid("unknown clip"))?;
    let ClipSource::Media { id } = &clip.source else {
        return Err(invalid("this clip shows no media"));
    };
    let asset = project.asset(id).ok_or_else(|| invalid("unknown media"))?;
    let info = asset
        .info
        .clone()
        .ok_or_else(|| NativeError::new("not_ready", "the media is still being analysed"))?;
    if info.kind != MediaKind::Video {
        return Err(NativeError::new("no_video", "this clip is not a video"));
    }
    let (start, end) = clip.material_range();
    let path = PathBuf::from(&asset.path);
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Clip {
        project: project.id.0.clone(),
        path,
        start: start.max(Flicks::ZERO),
        end: end.min(info.duration),
        width: info.width,
        height: info.height,
        fps: info.fps,
        name,
    })
}

/// Millisecondes entières, arrondies vers le haut (une durée déclarée n'est jamais sous-estimée).
pub(crate) fn millis(duration: Flicks) -> u64 {
    let per_ms = editor_core::time::FLICKS_PER_SECOND / 1000;
    u64::try_from(duration.0.max(0))
        .unwrap_or(0)
        .div_ceil(per_ms as u64)
}

fn declared(clip: &Clip, duration: Flicks) -> GpuSource {
    GpuSource {
        width: clip.width,
        height: clip.height,
        fps: clip.fps.as_f64(),
        duration_ms: millis(duration),
    }
}

fn parse_params(request: &CloudRequest) -> Result<Value, NativeError> {
    if request.params.len() > MAX_PARAMS {
        return Err(NativeError::new(
            codes::INVALID_PARAMS,
            "params are too big",
        ));
    }
    let params: Value = serde_json::from_str(&request.params)
        .map_err(|_| NativeError::new(codes::INVALID_PARAMS, "params must be JSON"))?;
    gpu::check_op(&request.op, &params).map_err(refused)
}

/// Le service de comptes et un jeton frais, sinon `signed_out`.
fn account() -> Result<(AuthConfig, String), GpuRefusal> {
    let config = config().ok_or_else(|| GpuRefusal::new("signed_out", "no account service"))?;
    let session = fresh_session().ok_or_else(|| GpuRefusal::new("signed_out", "not signed in"))?;
    Ok((config, session.access_token))
}

/// Envoie une requête de l'API : corps JSON d'une réponse 2xx, sinon refus en code stable
/// (`offline` sans réseau).
fn call(request: &ApiRequest) -> Result<Value, GpuRefusal> {
    match send_raw(request) {
        Ok((status, body)) if (200..300).contains(&status) => Ok(body),
        Ok((status, body)) => {
            // Accord du compte manquant : la page s'ouvre (une fois par session).
            crate::account::note_consent_refusal(status, &body);
            Err(gpu::refusal(status, &body))
        }
        Err(e) => Err(GpuRefusal::new("offline", e.detail)),
    }
}

fn estimate(
    app: &AppHandle,
    id: &str,
    request: &CloudRequest,
) -> Result<CloudEstimate, NativeError> {
    allowed(app, id)?;
    let params = parse_params(request)?;
    let clip = resolve(app, &request.clip)?;
    let source = declared(&clip, clip.end - clip.start);
    let unavailable = |reason: &str, source: GpuSource| CloudEstimate {
        available: false,
        reason: Some(reason.to_owned()),
        credits: 0,
        credits_left: 0,
        eta_s: 0,
        min_credits: None,
        retry_after: None,
        source,
    };
    if let Some(reason) = gpu::local_limit(&source) {
        return Ok(unavailable(reason, source));
    }
    let (config, token) = match account() {
        Ok(account) => account,
        Err(e) => return Ok(unavailable(&e.code, source)),
    };
    match call(&gpu::estimate(
        &config,
        &token,
        &request.op,
        &params,
        &source,
    )) {
        Ok(body) => {
            let e = gpu::parse_estimate(&body).map_err(refused)?;
            Ok(CloudEstimate {
                available: e.allowed,
                reason: e.reason,
                credits: e.credits,
                credits_left: e.credits_left,
                eta_s: e.eta_s,
                min_credits: e.min_credits,
                retry_after: e.retry_after,
                source,
            })
        }
        // Refus de l'API (accord manquant, trop de rendus cette heure-ci, pause du jour) :
        // une indisponibilité, avec l'attente avant de réessayer.
        Err(e) => match gpu::reason_of(&e) {
            Some(reason) => Ok(CloudEstimate {
                retry_after: e.retry_after,
                ..unavailable(reason, source)
            }),
            None => Err(refused(e)),
        },
    }
}

/// Dossier des copies à envoyer (supprimées après l'envoi).
fn uploads_dir(app: &AppHandle) -> Result<PathBuf, NativeError> {
    let dir = crate::paths::data_dir(app)
        .map_err(|e| failed("write_failed", e, "no folder for the upload"))?
        .join("cloud-uploads");
    std::fs::create_dir_all(&dir)
        .map_err(|e| failed("write_failed", e, "no folder for the upload"))?;
    Ok(dir)
}

/// Tout ce que le thread d'une tâche doit savoir.
struct Context {
    app: AppHandle,
    extension: String,
    job: String,
    config: AuthConfig,
    upload: PathBuf,
    upload_url: String,
    credits: u32,
    label: String,
    project: String,
    name: String,
    op: String,
    /// Écart entre le début du fichier envoyé et le début du clip, et durée du fichier envoyé.
    offset: Flicks,
    copied: Flicks,
    /// Matière du clip (`end − start`), qui doit tenir dans le résultat.
    span: Flicks,
    cancel: Arc<AtomicBool>,
}

fn start(
    app: &AppHandle,
    id: &str,
    request: &CloudRequest,
    label: &str,
) -> Result<CloudStarted, NativeError> {
    allowed(app, id)?;
    let label = label.trim();
    if label.is_empty() || label.chars().count() > MAX_LABEL {
        return Err(NativeError::new(
            codes::INVALID_PARAMS,
            "a label of 1 to 200 characters is required",
        ));
    }
    let params = parse_params(request)?;
    let clip = resolve(app, &request.clip)?;
    if let Some(reason) = gpu::local_limit(&declared(&clip, clip.end - clip.start)) {
        return Err(NativeError::new(
            reason,
            "this clip is over the cloud limits",
        ));
    }
    let (config, token) = account().map_err(refused)?;
    if jobs(app).len() >= MAX_JOBS {
        return Err(NativeError::new(
            codes::BUSY,
            "too many cloud renders at once",
        ));
    }

    // Copie de la plage, sans réencodage. Place prévue : la part du fichier source, plus 10 %.
    let dir = uploads_dir(app)?;
    if jobs(app).is_empty() {
        clear_leftovers(&dir);
    }
    let upload = dir.join(format!("{}.mkv", new_id()));
    if let Ok(size) = std::fs::metadata(&clip.path).map(|m| m.len())
        && let Some(info) = editor_media::probe(&clip.path)
            .ok()
            .map(|p| p.to_media_info())
        && info.duration.0 > 0
    {
        let share = (i128::from(size) * i128::from((clip.end - clip.start).0)
            / i128::from(info.duration.0)) as u64;
        crate::disk_space::check(&[(dir.clone(), share + share / 10)])?;
    }
    let copied = editor_media::copy_video_range(&clip.path, &upload, clip.start, clip.end)
        .map_err(|e| failed("copy_failed", e, "the clip could not be prepared"))?;
    let discard = |e: NativeError| {
        let _ = std::fs::remove_file(&upload);
        e
    };
    if copied.bytes > gpu::MAX_BYTES {
        return Err(discard(NativeError::new(
            "too_large",
            "the clip is over 2 GB",
        )));
    }
    let source = declared(&clip, copied.duration);
    if let Some(reason) = gpu::local_limit(&source) {
        return Err(discard(NativeError::new(
            reason,
            "this clip is over the cloud limits",
        )));
    }
    let created = call(&gpu::create_job(
        &config,
        &token,
        &request.op,
        &params,
        &source,
        millis(clip.end - clip.start),
        copied.bytes,
    ))
    .and_then(|body| gpu::parse_created_job(&body))
    .map_err(|e| discard(refused(e)))?;

    let cancel = Arc::new(AtomicBool::new(false));
    jobs(app).insert(
        created.job_id.clone(),
        Job {
            extension: id.to_owned(),
            cancel: cancel.clone(),
        },
    );
    let context = Context {
        app: app.clone(),
        extension: id.to_owned(),
        job: created.job_id.clone(),
        config,
        upload,
        upload_url: created.upload_url,
        credits: created.credits,
        label: label.to_owned(),
        project: clip.project,
        name: clip.name,
        op: request.op.clone(),
        offset: copied.offset,
        copied: copied.duration,
        span: clip.end - clip.start,
        cancel,
    };
    let job = created.job_id.clone();
    let spawned = std::thread::Builder::new()
        .name(format!("cloud-{job}"))
        .spawn(move || run(context));
    if let Err(e) = spawned {
        jobs(app).remove(&job);
        return Err(failed("failed", e, "the cloud render could not start"));
    }
    tracing::info!(extension = %id, %job, op = %request.op, bytes = copied.bytes, "rendu cloud lancé");
    Ok(CloudStarted { job })
}

/// Copies restées d'une session précédente (app fermée pendant un envoi).
fn clear_leftovers(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

// ---------------------------------------------------------------------------------------
// Thread d'une tâche
// ---------------------------------------------------------------------------------------

/// Fin d'une tâche en échec : code pour le plugin, et crédits rendus ou non.
struct Failure {
    code: String,
    message: String,
    refunded: bool,
}

impl Failure {
    fn new(code: &str, message: &str, refunded: bool) -> Failure {
        Failure {
            code: code.to_owned(),
            message: message.to_owned(),
            refunded,
        }
    }
}

fn emit(context: &Context, update: CloudUpdate) {
    let event = ExtensionCloud {
        extension: context.extension.clone(),
        update,
    };
    if let Err(e) = event.emit(&context.app) {
        tracing::warn!(error = %e, "événement de rendu cloud non émis");
    }
}

/// Progression limitée à une toutes les `PROGRESS_EVERY` (sauf changement d'étape).
struct Progress<'a> {
    context: &'a Context,
    last: Option<(Instant, CloudPhase)>,
    /// Entrée dans la file, lue au suivi (phase `queued`).
    queued_since: Option<String>,
}

impl Progress<'_> {
    fn send(&mut self, phase: CloudPhase, progress: f64, eta_s: Option<u32>) {
        let due = match self.last {
            Some((at, last_phase)) => last_phase != phase || at.elapsed() >= PROGRESS_EVERY,
            None => true,
        };
        if !due {
            return;
        }
        self.last = Some((Instant::now(), phase));
        emit(
            self.context,
            CloudUpdate::Progress {
                job: self.context.job.clone(),
                phase,
                progress: progress.clamp(0.0, 1.0),
                eta_s,
                queued_since: (phase == CloudPhase::Queued)
                    .then(|| self.queued_since.clone())
                    .flatten(),
            },
        );
    }
}

fn run(context: Context) {
    let outcome = drive(&context);
    let _ = std::fs::remove_file(&context.upload);
    jobs(&context.app).remove(&context.job);
    match outcome {
        Ok((media, source_in, credits)) => {
            tracing::info!(job = %context.job, %media, "rendu cloud importé");
            emit(
                &context,
                CloudUpdate::Done {
                    job: context.job.clone(),
                    media: media.0,
                    source_in,
                    credits,
                },
            );
        }
        Err(f) => {
            tracing::info!(job = %context.job, code = %f.code, refunded = f.refunded, "rendu cloud en échec");
            emit(
                &context,
                CloudUpdate::Failed {
                    job: context.job.clone(),
                    code: f.code,
                    message: f.message,
                    refunded: f.refunded,
                },
            );
        }
    }
}

fn cancelled(context: &Context) -> bool {
    context.cancel.load(Ordering::SeqCst)
}

/// Annule côté serveur. Remboursé = rien débité (`credits` de la réponse à 0) ; sans réponse,
/// vrai si le calcul n'a pas commencé (le serveur ne débite rien avant).
fn cancel_remote(context: &Context, started: bool) -> bool {
    let token = fresh_session().map(|s| s.access_token).unwrap_or_default();
    match call(&gpu::cancel_job(&context.config, &token, &context.job)) {
        Ok(body) => refunded_by(&body, !started),
        Err(e) => {
            tracing::warn!(job = %context.job, code = %e.code, "annulation du rendu cloud refusée");
            !started
        }
    }
}

/// `GET` / `DELETE /gpu/jobs/:id` rendent `credits` : débit final une fois la tâche finie. Rien
/// débité = remboursé ; champ absent : `otherwise`.
pub fn refunded_by(body: &Value, otherwise: bool) -> bool {
    body.get("credits")
        .and_then(Value::as_u64)
        .map_or(otherwise, |debited| debited == 0)
}

fn stop(context: &Context, started: bool) -> Failure {
    let refunded = cancel_remote(context, started);
    Failure::new("cancelled", "the cloud render was cancelled", refunded)
}

/// Envoi, suivi, téléchargement et import : le média importé et son point d'entrée.
fn drive(context: &Context) -> Result<(MediaId, Flicks, u32), Failure> {
    let mut progress = Progress {
        context,
        last: None,
        queued_since: None,
    };

    // 1. Envoi du fichier recopié.
    progress.send(CloudPhase::Upload, 0.0, None);
    if let Err(e) = put_file(context, &mut progress) {
        if cancelled(context) {
            return Err(stop(context, false));
        }
        tracing::warn!(job = %context.job, error = %e, "envoi du rendu cloud en échec");
        let refunded = cancel_remote(context, false);
        return Err(Failure::new(
            "upload_failed",
            "the clip could not be sent",
            refunded,
        ));
    }
    let _ = std::fs::remove_file(&context.upload);
    let mut sent = Err(GpuRefusal::new("offline", ""));
    for _ in 0..3 {
        let token = fresh_session().map(|s| s.access_token).unwrap_or_default();
        sent = call(&gpu::uploaded(&context.config, &token, &context.job));
        if !matches!(&sent, Err(e) if e.code == "offline" || e.code == "server") {
            break;
        }
        wait(context, POLL_EVERY);
    }
    if let Err(e) = sent {
        let refunded = cancel_remote(context, false);
        return Err(Failure::new(
            &e.code,
            "the cloud render could not start",
            refunded,
        ));
    }

    // 2. Suivi jusqu'à la fin du calcul.
    let mut started = false;
    let mut last_answer = Instant::now();
    let (download_url, credits) = loop {
        if cancelled(context) {
            return Err(stop(context, started));
        }
        let token = fresh_session().map(|s| s.access_token).unwrap_or_default();
        let answer = call(&gpu::job_status(&context.config, &token, &context.job))
            .and_then(|body| gpu::parse_job_status(&body));
        match answer {
            Ok(status) => {
                last_answer = Instant::now();
                match status.state {
                    gpu::JobState::Uploading | gpu::JobState::Queued => {
                        progress.queued_since = status.queued_since.clone();
                        progress.send(CloudPhase::Queued, 0.0, status.eta_s);
                    }
                    gpu::JobState::Running => {
                        started = true;
                        progress.send(CloudPhase::Render, status.progress, status.eta_s);
                    }
                    gpu::JobState::Done => {
                        if let Some(url) = status.download_url {
                            // Débit final (le prix annoncé si le serveur ne le donne pas).
                            break (url, status.credits.unwrap_or(context.credits));
                        }
                    }
                    gpu::JobState::Failed => {
                        let code = status.error.unwrap_or_else(|| "render_failed".to_owned());
                        // `no_capacity` : aucune machine en 10 min, crédits rendus en entier (§7).
                        let refunded =
                            code == "no_capacity" || status.credits.is_none_or(|c| c == 0);
                        return Err(Failure::new(&code, "the cloud render failed", refunded));
                    }
                    gpu::JobState::Cancelled => {
                        let refunded = status.credits.is_none_or(|c| c == 0);
                        return Err(Failure::new(
                            "cancelled",
                            "the cloud render was cancelled",
                            refunded,
                        ));
                    }
                }
            }
            Err(e) if e.code == "unknown_job" => {
                return Err(Failure::new(
                    "unknown_job",
                    "the cloud render is gone",
                    true,
                ));
            }
            Err(e) => {
                tracing::debug!(job = %context.job, code = %e.code, "suivi du rendu cloud sans réponse");
                if last_answer.elapsed() >= OFFLINE_AFTER {
                    let refunded = cancel_remote(context, started);
                    return Err(Failure::new(
                        "offline",
                        "no news from the cloud render",
                        refunded,
                    ));
                }
            }
        }
        wait(context, POLL_EVERY);
    };

    // 3. Téléchargement dans le dossier des rendus, sous `.part`.
    let dir = renders_dir(&context.app).map_err(|e| Failure::new(&e.code, &e.message, false))?;
    let stem = file_stem(&format!("{} {}", context.name, op_suffix(&context.op)));
    let path = free_mp4(&dir, &stem);
    let part = part_of(&path);
    progress.send(CloudPhase::Download, 0.0, None);
    if let Err(e) = get_file(context, &download_url, &part, &mut progress) {
        let _ = std::fs::remove_file(&part);
        if cancelled(context) {
            return Err(stop(context, true));
        }
        return Err(e);
    }
    std::fs::rename(&part, &path).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        tracing::warn!(error = %e, "rendu cloud non enregistré");
        Failure::new("write_failed", "the render could not be saved", false)
    })?;

    // 4. Import par le chemin habituel : sondé comme tout média reçu (fichier hostile).
    progress.send(CloudPhase::Import, 0.0, None);
    let (media, source_in) = import(context, &path).inspect_err(|f| {
        // Un autre projet ouvert : le rendu, payé, reste dans le dossier des rendus.
        if f.code != "project_changed" {
            let _ = std::fs::remove_file(&path);
        }
    })?;
    Ok((media, source_in, credits))
}

/// `<stem>.mp4` libre dans `dir` (ni le fichier ni son `.part`), sinon `<stem> 2.mp4`… Le
/// résultat du rendu cloud est un MP4 HEVC 10 bits.
fn free_mp4(dir: &Path, stem: &str) -> PathBuf {
    let taken = |p: &Path| p.exists() || part_of(p).exists();
    let first = dir.join(format!("{stem}.mp4"));
    if !taken(&first) {
        return first;
    }
    (2u32..)
        .map(|n| dir.join(format!("{stem} {n}.mp4")))
        .find(|p| !taken(p))
        .unwrap_or(first)
}

/// Suffixe du nom du fichier reçu (`clip upscale.mp4`).
fn op_suffix(op: &str) -> &str {
    op.rsplit('.').next().unwrap_or("cloud")
}

/// Attend `duration`, par pas courts pour réagir vite à une annulation.
fn wait(context: &Context, duration: Duration) {
    let until = Instant::now() + duration;
    while Instant::now() < until && !cancelled(context) {
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn import(context: &Context, path: &Path) -> Result<(MediaId, Flicks), Failure> {
    let unreadable = |e: &dyn std::fmt::Display| {
        tracing::warn!(error = %e, "rendu cloud illisible");
        Failure::new("import_failed", "the render could not be read back", false)
    };
    let info = editor_media::probe(path)
        .map_err(|e| unreadable(&e))?
        .to_media_info();
    if info.kind != MediaKind::Video {
        return Err(unreadable(&"not a video"));
    }
    let fingerprint = editor_media::fingerprint(path).map_err(|e| unreadable(&e))?;
    // Le projet a changé depuis le lancement : le fichier reste dans le dossier des rendus.
    if crate::project::current_project(&context.app).id.0 != context.project {
        return Err(Failure::new(
            "project_changed",
            "another project is open: the render was kept in the renders folder",
            false,
        ));
    }
    let (media, transaction) = import_transaction(path, &fingerprint, info.clone(), &context.label);
    crate::project::apply(&context.app, &transaction).map_err(|e| {
        tracing::warn!(error = %e, "rendu cloud non importé");
        Failure::new("import_failed", "the render could not be imported", false)
    })?;
    Ok((
        media,
        source_in(context.offset, context.copied, context.span, info.duration),
    ))
}

/// Point d'entrée dans le résultat. Même durée que le fichier envoyé (à 5 % près) : l'écart tel
/// quel ; sinon (ralenti rendu plus long) l'écart à la même proportion. Un résultat plus court d'une
/// image ou deux (dernière image perdue à l'encodage) recule l'entrée pour que la matière du clip y
/// tienne : sinon `ReplaceClipMedia` refuse (`BeyondMediaEnd`) un rendu payé et importé.
pub fn source_in(offset: Flicks, copied: Flicks, span: Flicks, result: Flicks) -> Flicks {
    if copied.0 <= 0 || result.0 <= 0 {
        return offset;
    }
    let scale =
        |t: Flicks| Flicks((i128::from(t.0) * i128::from(result.0) / i128::from(copied.0)) as i64);
    let (start, used) = if (result.0 - copied.0).abs() * 20 <= copied.0 {
        (offset, span)
    } else {
        (scale(offset), scale(span))
    };
    if start + used > result {
        return Flicks((result - used).0.max(0));
    }
    start
}

pub(crate) fn transfer_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        // URL signée : aucune redirection suivie (elle pourrait mener n'importe où).
        .max_redirects(0)
        .build()
        .new_agent()
}

/// Lit le fichier envoyé en comptant les octets (progression, annulation).
struct Counting<'a, 'b> {
    file: std::fs::File,
    sent: u64,
    total: u64,
    began: Instant,
    progress: &'a mut Progress<'b>,
    cancel: &'a AtomicBool,
}

impl Read for Counting<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("cancelled"));
        }
        let n = self.file.read(buf)?;
        self.sent += n as u64;
        let fraction = self.sent as f64 / self.total.max(1) as f64;
        self.progress.send(
            CloudPhase::Upload,
            fraction,
            eta(self.began, self.sent, self.total),
        );
        Ok(n)
    }
}

/// Temps restant d'un transfert au débit moyen observé.
pub(crate) fn eta(began: Instant, done: u64, total: u64) -> Option<u32> {
    let elapsed = began.elapsed().as_secs_f64();
    if done == 0 || elapsed < 1.0 || total < done {
        return None;
    }
    let rate = done as f64 / elapsed;
    Some(((total - done) as f64 / rate).ceil() as u32)
}

fn put_file(context: &Context, progress: &mut Progress<'_>) -> Result<(), String> {
    let file = std::fs::File::open(&context.upload).map_err(|e| e.to_string())?;
    let total = file.metadata().map_err(|e| e.to_string())?.len();
    let mut reader = Counting {
        file,
        sent: 0,
        total,
        began: Instant::now(),
        progress,
        cancel: &context.cancel,
    };
    // Longueur annoncée : une URL signée de R2 refuse un envoi par morceaux (`chunked`).
    let response = transfer_agent()
        .put(&context.upload_url)
        .header("content-length", total.to_string())
        .send(ureq::SendBody::from_reader(&mut reader))
        .map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(format!("upload answered {status}"))
    }
}

fn get_file(
    context: &Context,
    url: &str,
    part: &Path,
    progress: &mut Progress<'_>,
) -> Result<(), Failure> {
    let lost = |e: &dyn std::fmt::Display| {
        tracing::warn!(job = %context.job, error = %e, "téléchargement du rendu cloud en échec");
        Failure::new(
            "download_failed",
            "the render could not be downloaded",
            false,
        )
    };
    let mut response = transfer_agent().get(url).call().map_err(|e| lost(&e))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(lost(&format!("download answered {status}")));
    }
    let total = response.body().content_length();
    if let Some(total) = total {
        if total > MAX_DOWNLOAD {
            return Err(lost(&"result too big"));
        }
        if let Some(parent) = part.parent() {
            crate::disk_space::check(&[(parent.to_owned(), total)])
                .map_err(|e| Failure::new(&e.code, &e.message, false))?;
        }
    }
    let mut reader = response
        .body_mut()
        .with_config()
        .limit(MAX_DOWNLOAD)
        .reader();
    let mut file = std::fs::File::create(part).map_err(|e| lost(&e))?;
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut received: u64 = 0;
    let began = Instant::now();
    loop {
        if cancelled(context) {
            return Err(Failure::new(
                "cancelled",
                "the cloud render was cancelled",
                false,
            ));
        }
        let n = reader.read(&mut buffer).map_err(|e| lost(&e))?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n]).map_err(|e| lost(&e))?;
        received += n as u64;
        if let Some(total) = total {
            progress.send(
                CloudPhase::Download,
                received as f64 / total.max(1) as f64,
                eta(began, received, total),
            );
        }
    }
    file.sync_all().map_err(|e| lost(&e))?;
    if total.is_some_and(|t| t != received) {
        return Err(lost(&"truncated download"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Annulations venues de l'app
// ---------------------------------------------------------------------------------------

/// Plugin désactivé ou désinstallé : ses tâches s'arrêtent (le thread annule côté serveur).
pub fn cancel_plugin(app: &AppHandle, id: &str) {
    for job in jobs(app).values().filter(|j| j.extension == id) {
        job.cancel.store(true, Ordering::SeqCst);
    }
}

/// Fermeture de l'app : les threads vont mourir, on annule chaque tâche côté serveur ici
/// (sinon le calcul se paierait sans que personne ne télécharge le résultat).
pub fn cancel_all(app: &AppHandle) {
    let ids: Vec<String> = {
        let all = jobs(app);
        for job in all.values() {
            job.cancel.store(true, Ordering::SeqCst);
        }
        all.keys().cloned().collect()
    };
    if ids.is_empty() {
        return;
    }
    let (Some(config), Some(session)) = (config(), fresh_session()) else {
        return;
    };
    for job in ids {
        let _ = send_raw(&gpu::cancel_job(&config, &session.access_token, &job));
        tracing::info!(%job, "rendu cloud annulé à la fermeture");
    }
}

// ---------------------------------------------------------------------------------------
// Commandes de l'UI (`pluginHost.ts`)
// ---------------------------------------------------------------------------------------

/// `cloud.render.estimate` : prix et disponibilité d'un rendu cloud du clip.
#[tauri::command]
#[specta::specta]
pub async fn extension_cloud_estimate(
    id: String,
    request: CloudRequest,
    app: AppHandle,
) -> Result<CloudEstimate, NativeError> {
    tauri::async_runtime::spawn_blocking(move || estimate(&app, &id, &request))
        .await
        .map_err(|e| failed("failed", e, "the estimate stopped"))?
}

/// `cloud.render.start` : recopie la plage, réserve la tâche, puis la suit en fond. `label` :
/// libellé d'historique de l'import final (nommé d'après le plugin par l'UI).
#[tauri::command]
#[specta::specta]
pub async fn extension_cloud_start(
    id: String,
    request: CloudRequest,
    label: String,
    app: AppHandle,
) -> Result<CloudStarted, NativeError> {
    tauri::async_runtime::spawn_blocking(move || start(&app, &id, &request, &label))
        .await
        .map_err(|e| failed("failed", e, "the cloud render stopped"))?
}

/// `cloud.render.cancel` : arrête une tâche du plugin (événement `failed` `cancelled` ensuite).
#[tauri::command]
#[specta::specta]
pub async fn extension_cloud_cancel(
    id: String,
    job: String,
    app: AppHandle,
) -> Result<(), NativeError> {
    allowed(&app, &id)?;
    match jobs(&app).get(&job) {
        Some(j) if j.extension == id => {
            j.cancel.store(true, Ordering::SeqCst);
            Ok(())
        }
        _ => Err(NativeError::new("unknown_job", "no such cloud render")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: i64) -> Flicks {
        Flicks::from_time_base(value, Rational::new_unchecked(1, 1000))
    }

    #[test]
    fn a_result_as_long_as_the_upload_keeps_the_offset() {
        assert_eq!(source_in(ms(400), ms(2000), ms(1600), ms(2033)), ms(400));
    }

    #[test]
    fn a_slow_motion_result_stretches_the_offset_in_proportion() {
        assert_eq!(source_in(ms(400), ms(2000), ms(1600), ms(8000)), ms(1600));
    }

    #[test]
    fn a_result_one_frame_short_moves_the_entry_back_so_the_clip_still_fits() {
        // Recopie depuis l'image clé 400 ms avant le clip, rendu plus court d'une image à 60 im./s.
        assert_eq!(source_in(ms(400), ms(5400), ms(5000), ms(5383)), ms(383));
    }

    #[test]
    fn declared_durations_are_rounded_up_to_the_millisecond() {
        assert_eq!(millis(ms(1500)), 1500);
        assert_eq!(millis(Flicks(ms(1500).0 + 1)), 1501);
        assert_eq!(millis(Flicks(-5)), 0);
    }

    #[test]
    fn nothing_debited_after_a_cancel_means_refunded() {
        assert!(refunded_by(
            &serde_json::json!({ "status": "cancelled", "credits": 0 }),
            false
        ));
        assert!(!refunded_by(
            &serde_json::json!({ "status": "cancelled", "credits": 37 }),
            true
        ));
        assert!(refunded_by(&serde_json::json!({}), true));
    }

    #[test]
    fn the_result_file_is_named_after_the_operation() {
        assert_eq!(op_suffix("scaline.upscale"), "upscale");
        assert_eq!(op_suffix("smoothine.blur"), "blur");
    }
}
