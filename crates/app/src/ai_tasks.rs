//! IA locale (M5, knowledge/06) côté app : modèles, transcription en arrière-plan, analyse de
//! la parole (VAD) et plan de suppression des silences.
//!
//! Les résultats sont gardés dans le cache des médias, indexés par empreinte de fichier
//! (`<empreinte>.transcript.json`, `<empreinte>.speech<n>.json`) : un média réimporté
//! retrouve son transcript. Le plan de suppression n'est JAMAIS appliqué ici : il part vers
//! l'UI en prévisualisation, et l'utilisateur décide (« l'IA propose, l'utilisateur dispose »).

use crate::media_tasks::{TaskState, file_key};
use crate::project;
use editor_ai::models::{ModelId, ModelInfo};
use editor_ai::silences::{self, Detection, MediaSpeech, SilenceParams, SilencePlan, Span};
use editor_ai::transcript::{SAMPLE_RATE, Transcript};
use editor_core::Flicks;
use editor_core::ids::{ClipId, MediaId};
use editor_core::model::Clip;
use editor_media::AudioDecoder;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// Étape d'une transcription en cours, pour l'afficher en mots simples.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TranscribeStage {
    /// Lecture et conversion du son.
    Preparing,
    /// Whisper écrit le texte (l'avancement de `TaskState::Running` vaut pour cette étape).
    Transcribing,
    /// Mots recalés sur la parole détectée (VAD).
    Aligning,
    Saving,
}

/// Ce qu'on sait d'une transcription en cours, en plus de son `TaskState`.
#[derive(Debug, Clone, Default)]
struct TranscribeDetail {
    stage: Option<TranscribeStage>,
    language: Option<String>,
}

/// État de l'IA pour un média (panneau Médias, panneau Transcription).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct AiMediaStatus {
    pub media: MediaId,
    pub transcript: TaskState,
    /// Étape en cours (`None` hors transcription).
    pub stage: Option<TranscribeStage>,
    /// Langue choisie ou détectée, dès qu'elle est connue.
    pub language: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct AiStatusChanged {
    pub statuses: Vec<AiMediaStatus>,
}

/// Avancement d'un téléchargement de modèle.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ModelDownload {
    pub model: ModelId,
    pub state: TaskState,
}

#[derive(Default)]
pub struct AiState {
    transcripts: Mutex<HashMap<MediaId, TaskState>>,
    details: Mutex<HashMap<MediaId, TranscribeDetail>>,
    cancel: Arc<AtomicBool>,
    /// Annulation du téléchargement de modèle en cours (un seul à la fois, depuis l'UI).
    download_cancel: Arc<AtomicBool>,
}

impl AiState {
    /// Une transcription tourne ou attend son tour (fermeture de l'app, `quit.rs`).
    pub fn is_transcribing(&self) -> bool {
        lock(&self.transcripts)
            .values()
            .any(|state| matches!(state, TaskState::Running { .. } | TaskState::Pending))
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn models_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::paths::data_dir(app)?.join("models"))
}

fn cache_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("media"))
}

pub(crate) fn transcript_path(app: &AppHandle, fingerprint: &str) -> Result<PathBuf, String> {
    Ok(transcript_file(&cache_dir(app)?, fingerprint))
}

pub(crate) fn speech_path(
    app: &AppHandle,
    fingerprint: &str,
    stream: u32,
) -> Result<PathBuf, String> {
    Ok(speech_file(&cache_dir(app)?, fingerprint, stream))
}

// L'empreinte vient du projet (peut-être partagé, ou d'un client MCP) : `file_key` la réduit à
// des caractères sûrs, sinon `../../x` ou un chemin absolu écrirait hors du cache.
fn transcript_file(dir: &Path, fingerprint: &str) -> PathBuf {
    dir.join(format!("{}.transcript.json", file_key(fingerprint)))
}

fn speech_file(dir: &Path, fingerprint: &str, stream: u32) -> PathBuf {
    dir.join(format!("{}.speech{stream}.json", file_key(fingerprint)))
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let partial = path.with_extension("json.part");
    std::fs::write(
        &partial,
        serde_json::to_string(value).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(&partial, path).map_err(|e| e.to_string())
}

/// Le son d'un média, en 16 kHz mono (le format de Whisper et de la VAD).
fn decode_speech_audio(path: &Path, stream: u32) -> Result<Vec<f32>, String> {
    let mut decoder =
        AudioDecoder::open(path, stream as usize, SAMPLE_RATE, 1).map_err(|e| e.to_string())?;
    let mut samples = Vec::new();
    while let Some(chunk) = decoder.next_chunk().map_err(|e| e.to_string())? {
        samples.extend(chunk.samples);
    }
    Ok(samples)
}

fn status_of(app: &AppHandle, media: &MediaId, transcript: TaskState) -> AiMediaStatus {
    let detail = lock(&app.state::<AiState>().details)
        .get(media)
        .cloned()
        .unwrap_or_default();
    AiMediaStatus {
        media: media.clone(),
        transcript,
        stage: detail.stage,
        language: detail.language,
    }
}

fn emit_statuses(app: &AppHandle) {
    let state = app.state::<AiState>();
    let known: Vec<(MediaId, TaskState)> = lock(&state.transcripts)
        .iter()
        .map(|(media, transcript)| (media.clone(), transcript.clone()))
        .collect();
    let statuses = known
        .into_iter()
        .map(|(media, transcript)| status_of(app, &media, transcript))
        .collect();
    if let Err(e) = (AiStatusChanged { statuses }).emit(app) {
        tracing::warn!(error = %e, "événement AiStatusChanged non émis");
    }
}

fn set_status(app: &AppHandle, media: &MediaId, status: TaskState) {
    lock(&app.state::<AiState>().transcripts).insert(media.clone(), status);
    emit_statuses(app);
}

/// Change l'étape affichée d'une transcription (et la langue si elle est donnée).
fn set_stage(app: &AppHandle, media: &MediaId, stage: TranscribeStage, language: Option<String>) {
    let state = app.state::<AiState>();
    let mut details = lock(&state.details);
    let detail = details.entry(media.clone()).or_default();
    detail.stage = Some(stage);
    if language.is_some() {
        detail.language = language;
    }
    drop(details);
    emit_statuses(app);
}

/// Statut d'un média hors transcription en cours : transcript en cache, ou rien.
fn idle_status(app: &AppHandle, asset_fingerprint: &str) -> TaskState {
    if transcript_path(app, asset_fingerprint).is_ok_and(|p| p.exists()) {
        TaskState::Ready
    } else {
        TaskState::NotNeeded
    }
}

// --- Modèles -------------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub fn get_ai_models(app: AppHandle) -> Result<Vec<ModelInfo>, String> {
    let dir = models_dir(&app)?;
    Ok(ModelId::ALL.iter().map(|m| m.info(&dir)).collect())
}

/// Télécharge un modèle (après confirmation de l'utilisateur, taille affichée par l'UI).
#[tauri::command]
#[specta::specta]
pub fn download_model(model: ModelId, app: AppHandle) -> Result<(), String> {
    let dir = models_dir(&app)?;
    let cancel = Arc::clone(&app.state::<AiState>().download_cancel);
    cancel.store(false, Ordering::SeqCst);
    std::thread::Builder::new()
        .name("model-download".into())
        .spawn(move || {
            let emit = |state: TaskState| {
                let _ = (ModelDownload { model, state }).emit(&app);
            };
            let mut last = std::time::Instant::now();
            let mut progress = |p: f32| {
                if last.elapsed().as_millis() > 200 {
                    emit(TaskState::Running { progress: p });
                    last = std::time::Instant::now();
                }
            };
            let cancelled = || cancel.load(Ordering::SeqCst);
            match editor_ai::models::download(model, &dir, &mut progress, &cancelled) {
                Ok(_) => emit(TaskState::Ready),
                // L'UI reconnaît ce message et n'affiche pas d'erreur : c'est l'utilisateur qui a annulé.
                Err(editor_ai::models::DownloadError::Cancelled) => emit(TaskState::Failed {
                    message: DOWNLOAD_CANCELLED.into(),
                }),
                Err(e) => emit(TaskState::Failed {
                    message: e.to_string(),
                }),
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Message de `TaskState::Failed` d'un téléchargement annulé par l'utilisateur.
const DOWNLOAD_CANCELLED: &str = "cancelled";

/// Arrête le téléchargement de modèle en cours (le fichier partiel est supprimé).
#[tauri::command]
#[specta::specta]
pub fn cancel_model_download(app: AppHandle) {
    app.state::<AiState>()
        .download_cancel
        .store(true, Ordering::SeqCst);
}

// --- Transcription -------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub fn get_ai_statuses(app: AppHandle) -> Vec<AiMediaStatus> {
    let project = project::current_project(&app);
    project
        .media
        .iter()
        .map(|asset| {
            let known = lock(&app.state::<AiState>().transcripts)
                .get(&asset.id)
                .cloned();
            let transcript = known.unwrap_or_else(|| idle_status(&app, &asset.fingerprint));
            status_of(&app, &asset.id, transcript)
        })
        .collect()
}

/// Arrête la transcription en cours ; le média retrouve son état d'avant (transcript en cache ou rien).
#[tauri::command]
#[specta::specta]
pub fn cancel_transcription(app: AppHandle) {
    app.state::<AiState>().cancel.store(true, Ordering::SeqCst);
}

/// Transcrit un média en arrière-plan (clic droit > Transcrire). Le modèle doit être installé.
#[tauri::command]
#[specta::specta]
pub fn transcribe_media(
    media: MediaId,
    model: ModelId,
    // Langue choisie par l'utilisateur (`fr`, `en`…) ; `None` = Whisper la détecte (voir `transcript::transcribe`).
    language: Option<String>,
    app: AppHandle,
) -> Result<(), String> {
    let project = project::current_project(&app);
    let asset = project.asset(&media).ok_or("unknown media")?.clone();
    let model_path = model.path(&models_dir(&app)?);
    if !model_path.exists() {
        return Err("model_missing".into());
    }
    let running = matches!(
        lock(&app.state::<AiState>().transcripts).get(&media),
        Some(TaskState::Running { .. } | TaskState::Pending)
    );
    if running {
        return Ok(());
    }
    set_status(&app, &media, TaskState::Pending);
    let cancel = Arc::clone(&app.state::<AiState>().cancel);
    cancel.store(false, Ordering::SeqCst);
    std::thread::Builder::new()
        .name("transcribe".into())
        .spawn(move || {
            let started = std::time::Instant::now();
            let stop = Arc::clone(&cancel);
            let result = (|| -> Result<Transcript, String> {
                set_status(&app, &media, TaskState::Running { progress: 0.0 });
                set_stage(&app, &media, TranscribeStage::Preparing, None);
                let samples = decode_speech_audio(Path::new(&asset.path), 0)?;
                let progress_app = app.clone();
                let progress_media = media.clone();
                let mut last = std::time::Instant::now();
                let transcript = editor_ai::transcript::transcribe_reporting(
                    &model_path,
                    &samples,
                    language.as_deref(),
                    |code| {
                        set_stage(
                            &app,
                            &media,
                            TranscribeStage::Transcribing,
                            Some(code.to_owned()),
                        )
                    },
                    move |p| {
                        if last.elapsed().as_millis() > 300 {
                            set_status(
                                &progress_app,
                                &progress_media,
                                TaskState::Running { progress: p },
                            );
                            last = std::time::Instant::now();
                        }
                    },
                    move || cancel.load(Ordering::SeqCst),
                )
                .map_err(|e| e.to_string())?;
                // Mots recalés sur la parole détectée (VAD) : un mot ne déborde plus sur le silence
                // qui précède ou suit une phrase.
                set_stage(&app, &media, TranscribeStage::Aligning, None);
                let mut transcript = transcript;
                let path = Path::new(&asset.path);
                match speech_of(&app, path, &asset.fingerprint, 0, Detection::Vad) {
                    Ok((speech, _)) => {
                        editor_ai::transcript::align_to_speech(&mut transcript, &speech)
                    }
                    Err(e) => tracing::warn!(error = %e, "recalage sur la parole impossible"),
                }
                set_stage(&app, &media, TranscribeStage::Saving, None);
                write_json(&transcript_path(&app, &asset.fingerprint)?, &transcript)?;
                Ok(transcript)
            })();
            lock(&app.state::<AiState>().details).remove(&media);
            match result {
                Ok(t) => {
                    tracing::info!(
                        seconds = started.elapsed().as_secs_f64(),
                        words = t.words().len(),
                        language = t.language,
                        "transcription terminée"
                    );
                    set_status(&app, &media, TaskState::Ready);
                    // Signaux mesurés d'avance (même thread de fond) : Bob les trouve prêts.
                    signals_of(&app, &media);
                }
                // Arrêtée par l'utilisateur (`cancel_transcription`) : pas une erreur.
                Err(_) if stop.load(Ordering::SeqCst) => {
                    set_status(&app, &media, idle_status(&app, &asset.fingerprint));
                }
                Err(message) => {
                    tracing::warn!(message, "transcription en échec");
                    set_status(&app, &media, TaskState::Failed { message });
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn get_transcript(media: MediaId, app: AppHandle) -> Option<Transcript> {
    transcript_of(&app, &media)
}

/// Le transcript d'un média, s'il a été transcrit (aussi utilisé par l'agent).
pub fn transcript_of(app: &AppHandle, media: &MediaId) -> Option<Transcript> {
    let project = project::current_project(app);
    let asset = project.asset(media)?;
    read_json(&transcript_path(app, &asset.fingerprint).ok()?)
}

/// Cherche une phrase dans les transcripts de tous les médias du projet (layout Dérush, V1).
/// Les temps sont ceux des médias ; cliquer un résultat ouvre le média à ce mot.
#[tauri::command]
#[specta::specta]
pub async fn search_transcripts(
    query: String,
    app: AppHandle,
) -> Result<Vec<editor_ai::queries::TranscriptHit>, String> {
    // Lire les transcripts du cache touche au disque : hors du thread principal.
    tauri::async_runtime::spawn_blocking(move || {
        let project = project::current_project(&app);
        let transcripts: Vec<_> = project
            .media
            .iter()
            .filter_map(|m| Some((m.id.clone(), transcript_of(&app, &m.id)?)))
            .collect();
        editor_ai::queries::search_transcripts(&transcripts, &query, 200)
    })
    .await
    .map_err(|e| e.to_string())
}

// --- Suppression des silences --------------------------------------------------------------

/// Paramètres par défaut pour la langue donnée (`fr`, `en`).
#[tauri::command]
#[specta::specta]
pub fn default_silence_params(language: String) -> SilenceParams {
    SilenceParams::defaults(&language)
}

/// Parole détectée dans un flux audio d'un média : VAD Silero (téléchargée au besoin, moins
/// de 1 Mo), sinon seuil d'énergie. Gardée en cache.
fn speech_of(
    app: &AppHandle,
    path: &Path,
    fingerprint: &str,
    stream: u32,
    detection: Detection,
) -> Result<(Vec<Span>, f64), String> {
    let cache = speech_path(app, fingerprint, stream)?;
    let samples = decode_speech_audio(path, stream)?;
    let duration = samples.len() as f64 / f64::from(SAMPLE_RATE);
    if let Detection::Rms { threshold_db } = detection {
        return Ok((
            silences::rms_speech(&samples, SAMPLE_RATE, threshold_db),
            duration,
        ));
    }
    if let Some(speech) = read_json::<Vec<Span>>(&cache) {
        return Ok((speech, duration));
    }
    let dir = models_dir(app)?;
    let model = ModelId::SileroVad.path(&dir);
    if !model.exists()
        && let Err(e) =
            editor_ai::models::download(ModelId::SileroVad, &dir, &mut |_| {}, &|| false)
    {
        // Hors ligne : repli sur le seuil d'énergie (−40 dB, knowledge/06).
        tracing::warn!(error = %e, "modèle VAD indisponible, repli sur le seuil RMS");
        return Ok((silences::rms_speech(&samples, SAMPLE_RATE, -40.0), duration));
    }
    let speech = editor_ai::vad::detect_speech(&model, &samples).map_err(|e| e.to_string())?;
    write_json(&cache, &speech)?;
    Ok((speech, duration))
}

/// Calcule le plan de suppression des silences (et des hésitations si un transcript existe)
/// pour les clips visés. N'applique rien : l'UI le montre en prévisualisation.
#[tauri::command]
#[specta::specta]
pub async fn plan_silence_removal(
    targets: Vec<ClipId>,
    params: SilenceParams,
    app: AppHandle,
) -> Result<SilencePlan, String> {
    let busy = app.state::<crate::quit::Work>().begin_silences();
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = busy;
        compute_silence_plan(&app, &targets, &params)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Calcule le plan de suppression des silences (analyse en cache si déjà faite). Bloquant :
/// à appeler hors du thread principal. Utilisé par la commande ci-dessus et par l'agent.
pub fn compute_silence_plan(
    app: &AppHandle,
    targets: &[ClipId],
    params: &SilenceParams,
) -> Result<SilencePlan, String> {
    let project = project::current_project(app);
    let sequence = project.active().ok_or("no active sequence")?.clone();
    let started = std::time::Instant::now();
    // Une analyse par (média, flux audio) utilisé par les clips visés.
    let mut analyses: HashMap<(MediaId, u32), MediaSpeech> = HashMap::new();
    let clips: Vec<Clip> = sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter(|c| targets.contains(&c.id))
        .cloned()
        .collect();
    for clip in &clips {
        // Texte (V3) : pas de son, rien à analyser.
        let Some(media) = clip.media() else {
            continue;
        };
        let key = (media.clone(), clip.audio_stream);
        if analyses.contains_key(&key) {
            continue;
        }
        let Some(asset) = project.asset(media) else {
            continue;
        };
        let has_audio = asset
            .info
            .as_ref()
            .is_some_and(|i| i.kind == editor_core::model::MediaKind::Audio || i.audio_streams > 0);
        if !has_audio {
            continue;
        }
        let (speech, duration) = speech_of(
            app,
            Path::new(&asset.path),
            &asset.fingerprint,
            clip.audio_stream,
            params.detection,
        )?;
        let words = transcript_path(app, &asset.fingerprint)
            .ok()
            .and_then(|p| read_json::<Transcript>(&p))
            .map(|t| t.words());
        analyses.insert(
            key,
            MediaSpeech {
                duration,
                speech,
                words,
            },
        );
    }
    // Un clip vidéo lié suit le son de son clip audio : on prend le flux 0 de son média.
    let spans_for = |clip: &Clip| {
        let Some(media) = clip.media() else {
            return Vec::new();
        };
        let key = (media.clone(), clip.audio_stream);
        let fallback = (media.clone(), 0);
        analyses
            .get(&key)
            .or_else(|| analyses.get(&fallback))
            .map(|m| silences::spans_to_remove(m, params))
            .unwrap_or_default()
    };
    let plan = silences::plan(
        &sequence,
        targets,
        &spans_for,
        params.mode,
        &format!("sil-{}", editor_core::ids::new_id()),
    );
    tracing::info!(
        ms = started.elapsed().as_millis() as u64,
        cuts = plan.cuts.len(),
        removed = plan.removed_seconds,
        "plan de suppression des silences"
    );
    Ok(plan)
}

/// Signaux d'un média (`editor_ai::signals` : plans, mouvement, volume, rythme), gardés à côté de
/// son transcript par empreinte.
fn signals_path(app: &AppHandle, fingerprint: &str) -> Result<PathBuf, String> {
    Ok(cache_dir(app)?.join(format!("{}.signals.json", file_key(fingerprint))))
}

/// Image réduite en niveaux de gris (`signals::FRAME_WIDTH` × `FRAME_HEIGHT`), moyenne de chaque
/// bloc du plan Y.
fn shrink_luma(frame: &editor_media::VideoFrame) -> Vec<u8> {
    use editor_ai::signals::{FRAME_HEIGHT, FRAME_WIDTH};
    let (w, h) = (frame.width.max(1) as usize, frame.height.max(1) as usize);
    let bytes = frame.layout.bytes_per_sample() as usize;
    let mut out = Vec::with_capacity((FRAME_WIDTH * FRAME_HEIGHT) as usize);
    for by in 0..FRAME_HEIGHT as usize {
        let y0 = by * h / FRAME_HEIGHT as usize;
        let y1 = ((by + 1) * h / FRAME_HEIGHT as usize).max(y0 + 1);
        for bx in 0..FRAME_WIDTH as usize {
            let x0 = bx * w / FRAME_WIDTH as usize;
            let x1 = ((bx + 1) * w / FRAME_WIDTH as usize).max(x0 + 1);
            let (mut sum, mut n) = (0u64, 0u64);
            // Un pixel sur deux dans chaque sens : assez pour une moyenne, deux fois moins de lectures.
            for y in (y0..y1.min(h)).step_by(2) {
                for x in (x0..x1.min(w)).step_by(2) {
                    // Échantillon 16 bits (P010) : l'octet de poids fort suffit.
                    let at = (y * w + x) * bytes + bytes - 1;
                    if let Some(v) = frame.y.get(at) {
                        sum += u64::from(*v);
                        n += 1;
                    }
                }
            }
            out.push((sum / n.max(1)) as u8);
        }
    }
    out
}

/// Décode le média une fois (image à `signals::FRAME_RATE` par seconde, son en 16 kHz) et mesure
/// ses signaux. Un média sans image ou sans son garde l'autre moitié.
fn measure_signals(path: &Path) -> Result<editor_ai::signals::Signals, String> {
    use editor_ai::signals;
    let samples = decode_speech_audio(path, 0).unwrap_or_default();
    let mut frames: Vec<Vec<u8>> = Vec::new();
    if let Ok(mut decoder) =
        editor_media::VideoDecoder::open(path, editor_media::DecoderOptions::default())
    {
        let step = editor_core::Flicks(
            (editor_core::time::FLICKS_PER_SECOND as f64 / signals::FRAME_RATE) as i64,
        );
        let mut next: Option<editor_core::Flicks> = None;
        while let Some(frame) = decoder.next_frame().map_err(|e| e.to_string())? {
            let due = *next.get_or_insert(frame.pts);
            if frame.pts < due {
                continue;
            }
            let frame = frame.into_cpu().map_err(|e| e.to_string())?;
            let small = shrink_luma(&frame);
            // Une image par pas de temps, même si la vidéo saute (débit variable).
            let mut at = due;
            while at <= frame.pts {
                frames.push(small.clone());
                at = at + step;
            }
            next = Some(at);
        }
    }
    if frames.is_empty() && samples.is_empty() {
        return Err("no picture nor sound to measure".into());
    }
    Ok(signals::measure(&frames, &samples, SAMPLE_RATE))
}

/// Les signaux du média : lus dans le cache, sinon mesurés (en local, sans modèle) et gardés.
/// Bloquant (environ une minute pour 45 min de vidéo) : fait d'avance après la transcription.
pub fn signals_of(app: &AppHandle, media: &MediaId) -> Option<editor_ai::signals::Signals> {
    let project = project::current_project(app);
    let asset = project.asset(media)?.clone();
    let path = signals_path(app, &asset.fingerprint).ok()?;
    let saved: Option<editor_ai::signals::Signals> = read_json(&path);
    if let Some(saved) = saved.filter(|s| s.version == editor_ai::signals::VERSION) {
        return Some(saved);
    }
    let started = std::time::Instant::now();
    let measured = measure_signals(Path::new(&asset.path))
        .inspect_err(|e| tracing::warn!(error = %e, "signaux du média non mesurés"))
        .ok()?;
    tracing::info!(
        seconds = started.elapsed().as_secs_f64(),
        shots = measured.shots.len(),
        "signaux du média mesurés"
    );
    if let Err(e) = write_json(&path, &measured) {
        tracing::warn!(error = %e, "signaux du média non gardés");
    }
    Some(measured)
}

/// Sommaire d'un média (`editor_ai::outline`), gardé à côté de son transcript par empreinte.
fn outline_path(app: &AppHandle, fingerprint: &str) -> Result<PathBuf, String> {
    Ok(cache_dir(app)?.join(format!("{}.outline.json", file_key(fingerprint))))
}

/// Le sommaire du média : lu dans le cache, sinon fait par `config` (un petit modèle, une fois
/// par média) et gardé. Sans `config` (MCP, estimation), seulement le cache.
pub fn outline_of(
    app: &AppHandle,
    media: &MediaId,
    config: Option<&editor_ai::llm::LlmConfig>,
) -> Option<editor_ai::outline::Outline> {
    let project = project::current_project(app);
    let asset = project.asset(media)?;
    let path = outline_path(app, &asset.fingerprint).ok()?;
    let saved: Option<editor_ai::outline::Outline> = read_json(&path);
    if let Some(saved) = saved.filter(|o| o.version == editor_ai::outline::VERSION) {
        return Some(saved);
    }
    let transcript = transcript_of(app, media)?;
    let transport = editor_ai::llm::HttpTransport::new(std::time::Duration::from_secs(120));
    let config = config?;
    let measured = signals_of(app, media);
    let (outline, _) =
        editor_ai::outline::generate(config, &transport, &transcript, measured.as_ref())
            .inspect_err(|e| tracing::warn!(error = %e, "sommaire du média non fait"))
            .ok()?;
    if let Ok(json) = serde_json::to_vec(&outline)
        && let Err(e) = std::fs::write(&path, json)
    {
        tracing::warn!(error = %e, "sommaire du média non gardé");
    }
    Some(outline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_shrunk_to_the_signal_size_by_averaging_its_luma() {
        // 128 × 72, moitié gauche noire, moitié droite blanche.
        let (w, h) = (128u32, 72u32);
        let y: Vec<u8> = (0..w * h)
            .map(|i| if i % w < w / 2 { 0 } else { 255 })
            .collect();
        let frame = editor_media::VideoFrame {
            pts: editor_core::Flicks(0),
            width: w,
            height: h,
            layout: editor_media::PixelLayout::Nv12,
            y,
            uv: Vec::new(),
            color: editor_media::ColorInfo::default(),
            rotation_degrees: 0,
            surface: None,
        };
        let small = shrink_luma(&frame);
        let width = editor_ai::signals::FRAME_WIDTH as usize;
        assert_eq!(
            small.len(),
            width * editor_ai::signals::FRAME_HEIGHT as usize
        );
        assert_eq!((small[0], small[width - 1]), (0, 255));
    }

    #[test]
    fn a_fingerprint_from_a_shared_project_never_leaves_the_cache_folder() {
        let dir = Path::new("/cache/media");
        for fingerprint in ["../../x", "/abs/path", r"..\..\x", r"C:\Windows\x"] {
            for path in [
                transcript_file(dir, fingerprint),
                speech_file(dir, fingerprint, 0),
            ] {
                assert_eq!(
                    path.parent(),
                    Some(dir),
                    "{fingerprint} → {}",
                    path.display()
                );
                assert!(!path.to_string_lossy().contains(".."), "{}", path.display());
            }
        }
    }

    #[test]
    fn a_real_fingerprint_keeps_its_cache_file_name() {
        let dir = Path::new("cache");
        assert_eq!(
            transcript_file(dir, "1048576-0123456789abcdef"),
            dir.join("1048576-0123456789abcdef.transcript.json")
        );
    }
}

// --- Mises en page (2026-11-30) ------------------------------------------------------------

/// Les commandes d'une mise en page (`layout.stack2`, `stack3`, `side2`, `facecam`) sur ces clips,
/// dans l'ordre des cases : le MÊME calcul que l'outil `apply_preset` de Bob (`editor_ai::layouts`).
/// L'UI les pose dans UNE transaction (annulable). `Err` : message de Bob, non traduit.
#[tauri::command]
#[specta::specta]
pub fn plan_layout(
    name: String,
    clips: Vec<ClipId>,
    id_prefix: String,
    app: AppHandle,
) -> Result<Vec<editor_core::command::Command>, String> {
    let project = project::current_project(&app);
    let fps = project.active().ok_or("no active sequence")?.fps;
    let input = serde_json::json!({
        "preset": format!("layout.{name}"),
        "clips": clips.iter().map(|c| c.0.clone()).collect::<Vec<_>>(),
    });
    let (_, commands, _) = editor_ai::presets::build(&project, &input, &id_prefix, Flicks::ZERO)?;
    editor_ai::commands::decode(&commands, fps)
}

// --- Sous-titres (0.6.3) -------------------------------------------------------------------

/// Ce que « Générer les sous-titres » peut faire maintenant : poser `command`, ou d'abord
/// transcrire `missing` (une ligne et une action dans l'UI).
#[derive(Debug, Clone, Serialize, Type)]
pub struct CaptionPlan {
    /// Médias parlés de la séquence qui n'ont pas de transcript.
    pub missing: Vec<MediaId>,
    /// La commande qui pose la piste, quand tout est transcrit.
    pub command: Option<editor_core::command::AddCaptions>,
    /// Nombre de sous-titres de `command`.
    pub count: u32,
}

/// Prépare les sous-titres de la séquence active, calés sur les mots des transcripts
/// (`editor_ai::captions::generate`, le même calcul que l'outil `add_captions` de Bob). L'UI
/// pose `command` dans UNE transaction (annulable).
#[tauri::command]
#[specta::specta]
pub async fn plan_captions(
    track: editor_core::ids::TrackId,
    id_prefix: String,
    name: String,
    uppercase: bool,
    max_words: Option<u32>,
    app: AppHandle,
) -> Result<CaptionPlan, String> {
    // Lire les transcripts du cache touche au disque : hors du thread principal.
    tauri::async_runtime::spawn_blocking(move || {
        let project = project::current_project(&app);
        let sequence = project.active().ok_or("no active sequence")?;
        let spoken: Vec<MediaId> =
            editor_ai::captions::spoken_media(sequence, Flicks::ZERO, sequence.duration())
                .into_iter()
                .filter(|m| {
                    project
                        .asset(m)
                        .and_then(|a| a.info.as_ref())
                        .is_some_and(|i| i.audio_streams > 0)
                })
                .collect();
        if spoken.is_empty() {
            return Err("no_speech".to_string());
        }
        let mut words: HashMap<String, Vec<editor_ai::transcript::Word>> = HashMap::new();
        let mut missing = Vec::new();
        for media in &spoken {
            match transcript_of(&app, media) {
                Some(transcript) => {
                    words.insert(media.0.clone(), transcript.words());
                }
                None => missing.push(media.clone()),
            }
        }
        if !missing.is_empty() {
            return Ok(CaptionPlan {
                missing,
                command: None,
                count: 0,
            });
        }
        let command = editor_ai::captions::generate(
            sequence,
            None,
            &editor_ai::caption_looks::CaptionLook {
                words: max_words.map(|n| n.clamp(1, 12) as usize),
                ..editor_ai::captions::plain_look(sequence, uppercase)
            },
            &track,
            &name,
            &id_prefix,
            &|media| words.get(media).cloned(),
        )?;
        Ok(CaptionPlan {
            missing,
            count: command.items.len() as u32,
            command: Some(command),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Visages d'un média (`editor_ai::faces`), gardés à côté de son transcript par empreinte.
fn faces_path(app: &AppHandle, fingerprint: &str) -> Result<PathBuf, String> {
    Ok(cache_dir(app)?.join(format!("{}.faces.json", file_key(fingerprint))))
}

/// Les visages du média : lus dans le cache, sinon mesurés par YuNet dans un processus enfant
/// (`faces.rs`) et gardés. Bloquant (de l'ordre d'une minute pour 45 min de vidéo) : fait à la
/// première demande de recadrage (Bob, MCP ou geste de l'app).
pub fn faces_of(app: &AppHandle, media: &MediaId) -> Result<editor_ai::faces::Faces, String> {
    let project = project::current_project(app);
    let asset = project.asset(media).ok_or("unknown media")?.clone();
    let path = faces_path(app, &asset.fingerprint)?;
    let saved: Option<editor_ai::faces::Faces> = read_json(&path);
    if let Some(saved) = saved.filter(|f| f.version == editor_ai::faces::VERSION) {
        return Ok(saved);
    }
    // Délai : une minute plus la durée du média (le décodage va bien plus vite), une heure au plus.
    let seconds = asset
        .info
        .as_ref()
        .map(|i| i.duration.0 / editor_core::time::FLICKS_PER_SECOND)
        .unwrap_or(0)
        .clamp(0, 3600) as u64;
    let timeout = std::time::Duration::from_secs((60 + seconds).min(3600));
    let started = std::time::Instant::now();
    let measured = crate::faces::detect_in_child(
        Path::new(&asset.path),
        &path.with_extension("part"),
        timeout,
    )
    .inspect_err(|e| tracing::warn!(error = %e, "visages du média non mesurés"))?;
    tracing::info!(
        seconds = started.elapsed().as_secs_f64(),
        images = measured.frames.len(),
        "visages du média mesurés"
    );
    if let Err(e) = write_json(&path, &measured) {
        tracing::warn!(error = %e, "visages du média non gardés");
    }
    Ok(measured)
}

/// Le recadrage vertical des clips choisis, prêt à poser en UNE transaction par l'UI.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ReframePlan {
    pub commands: Vec<editor_core::command::Command>,
    /// Clips recadrés.
    pub count: u32,
}

/// Prépare le recadrage sur le visage des clips vidéo `clips` de la séquence active (le même
/// calcul que `apply_preset` `layout.reframe` de Bob, `editor_ai::reframe`). Erreurs rendues
/// comme des codes pour l'UI : `not_wider`, `no_face`, `analysis_failed`, `no_video`.
#[tauri::command]
#[specta::specta]
pub async fn plan_reframe(clips: Vec<ClipId>, app: AppHandle) -> Result<ReframePlan, String> {
    // L'analyse décode le média : hors du thread principal.
    tauri::async_runtime::spawn_blocking(move || {
        let project = project::current_project(&app);
        let sequence = project.active().ok_or("no_video")?;
        let mut commands = Vec::new();
        let mut count = 0;
        for id in &clips {
            let Some(clip) = sequence
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .find(|c| &c.id == id)
            else {
                continue;
            };
            let Some(media) = clip.media() else {
                continue;
            };
            let has_picture = project
                .asset(media)
                .and_then(|a| a.info.as_ref())
                .is_some_and(|i| i.width > 0 && i.height > 0);
            if !has_picture {
                continue;
            }
            let faces = faces_of(&app, media).map_err(|_| "analysis_failed".to_string())?;
            let (built, _) = editor_ai::reframe::build(
                sequence,
                &project,
                clip,
                &faces,
                editor_ai::faces::Follow::Auto,
                None,
            )
            .map_err(|e| {
                if e.contains("not wider") {
                    "not_wider".to_string()
                } else if e.contains("no face") {
                    "no_face".to_string()
                } else {
                    e
                }
            })?;
            for command in built {
                commands.push(serde_json::from_value(command).map_err(|e| e.to_string())?);
            }
            count += 1;
        }
        if count == 0 {
            return Err("no_video".to_string());
        }
        Ok(ReframePlan { commands, count })
    })
    .await
    .map_err(|e| e.to_string())?
}

// --- Suivi d'une zone (2026-11-30) ---------------------------------------------------------

/// Suit une zone d'un média dans un processus enfant (`tracking.rs`). Bloquant (quelques
/// secondes pour une minute de vidéo) : Bob, le MCP et le geste « Suivre une zone ».
pub fn track_region(
    app: &AppHandle,
    media: &MediaId,
    request: &editor_ai::track::Request,
) -> Result<editor_ai::track::Track, String> {
    let project = project::current_project(app);
    let asset = project.asset(media).ok_or("unknown media")?.clone();
    let started = std::time::Instant::now();
    let track = crate::tracking::track_in_child(Path::new(&asset.path), request, &cache_dir(app)?)
        .inspect_err(|e| tracing::warn!(error = %e, "zone non suivie"))?;
    tracing::info!(
        seconds = started.elapsed().as_secs_f64(),
        images = track.points.len(),
        "zone suivie"
    );
    Ok(track)
}

/// Le nul animé qui suit une zone, prêt à poser en UNE transaction par l'UI.
#[derive(Debug, Clone, Serialize, Type)]
pub struct TrackPlan {
    pub commands: Vec<editor_core::command::Command>,
    /// Le nul créé.
    pub null: ClipId,
    /// Plage suivie (temps de la séquence).
    pub start: Flicks,
    pub end: Flicks,
    /// Pourquoi le suivi s'arrête de chaque côté.
    pub before: editor_ai::track::End,
    pub after: editor_ai::track::End,
}

/// Prépare « Suivre une zone » : la zone `region` (centre et taille en fractions du cadre de la
/// séquence) du clip `clip` à l'instant `at` de la séquence, suivie puis rendue en objet nul
/// animé (le MÊME calcul que `apply_preset` `track` de Bob, `editor_ai::track_null`). Erreurs
/// rendues comme des codes pour l'UI : `no_video`, `outside`, `too_small`, `no_detail`,
/// `lost_at_once`, `analysis_failed`.
#[tauri::command]
#[specta::specta]
pub async fn plan_track(
    clip: ClipId,
    at: Flicks,
    region: editor_ai::track::Region,
    id_prefix: String,
    app: AppHandle,
) -> Result<TrackPlan, String> {
    // Le suivi décode le média : hors du thread principal.
    tauri::async_runtime::spawn_blocking(move || {
        let project = project::current_project(&app);
        let sequence = project.active().ok_or("no_video")?;
        let target = editor_core::parenting::find_clip(sequence, &clip).ok_or("no_video")?;
        let media = target.media().ok_or("no_video")?;
        let request = editor_ai::track_null::request(&project, sequence, target, at, region)
            .map_err(|e| {
                if e.contains("outside") {
                    "outside".to_string()
                } else {
                    "no_video".to_string()
                }
            })?;
        let track = track_region(&app, media, &request).map_err(|e| {
            if e.contains("too small") {
                "too_small".to_string()
            } else if e.contains("no detail") {
                "no_detail".to_string()
            } else {
                "analysis_failed".to_string()
            }
        })?;
        let (built, summary) =
            editor_ai::track_null::build(&project, sequence, target, &track, at, &id_prefix)
                .map_err(|_| "lost_at_once".to_string())?;
        Ok(TrackPlan {
            commands: editor_ai::commands::decode(&built, sequence.fps)?,
            null: ClipId(summary.null),
            start: summary.start,
            end: summary.end,
            before: summary.before,
            after: summary.after,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
