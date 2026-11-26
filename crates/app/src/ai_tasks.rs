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

/// État de l'IA pour un média (panneau Médias, panneau Transcription).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct AiMediaStatus {
    pub media: MediaId,
    pub transcript: TaskState,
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
    decode_speech_prefix(path, stream, usize::MAX)
}

/// Comme `decode_speech_audio`, en s'arrêtant après `max_samples` (détection de langue).
fn decode_speech_prefix(path: &Path, stream: u32, max_samples: usize) -> Result<Vec<f32>, String> {
    let mut decoder =
        AudioDecoder::open(path, stream as usize, SAMPLE_RATE, 1).map_err(|e| e.to_string())?;
    let mut samples = Vec::new();
    while samples.len() < max_samples
        && let Some(chunk) = decoder.next_chunk().map_err(|e| e.to_string())?
    {
        samples.extend(chunk.samples);
    }
    Ok(samples)
}

/// Langues probables d'un média (avant sa transcription, pour la faire confirmer) : 5 au plus,
/// de la plus probable à la moins. Lit au plus les 3 premières minutes.
#[tauri::command]
#[specta::specta]
pub async fn detect_language(
    media: MediaId,
    model: ModelId,
    app: AppHandle,
) -> Result<Vec<editor_ai::transcript::LanguageGuess>, String> {
    let project = project::current_project(&app);
    let asset = project.asset(&media).ok_or("unknown media")?.clone();
    let model_path = model.path(&models_dir(&app)?);
    if !model_path.exists() {
        return Err("model_missing".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let samples = decode_speech_prefix(Path::new(&asset.path), 0, 180 * SAMPLE_RATE as usize)?;
        let guesses = editor_ai::transcript::detect_language(&model_path, &samples)
            .map_err(|e| e.to_string())?;
        tracing::info!(?guesses, "langue détectée");
        Ok(guesses)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn emit_statuses(app: &AppHandle) {
    let state = app.state::<AiState>();
    let statuses = lock(&state.transcripts)
        .iter()
        .map(|(media, transcript)| AiMediaStatus {
            media: media.clone(),
            transcript: transcript.clone(),
        })
        .collect();
    if let Err(e) = (AiStatusChanged { statuses }).emit(app) {
        tracing::warn!(error = %e, "événement AiStatusChanged non émis");
    }
}

fn set_status(app: &AppHandle, media: &MediaId, status: TaskState) {
    lock(&app.state::<AiState>().transcripts).insert(media.clone(), status);
    emit_statuses(app);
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
            let cached = transcript_path(&app, &asset.fingerprint).is_ok_and(|p| p.exists());
            AiMediaStatus {
                media: asset.id.clone(),
                transcript: known.unwrap_or(if cached {
                    TaskState::Ready
                } else {
                    TaskState::NotNeeded
                }),
            }
        })
        .collect()
}

/// Transcrit un média en arrière-plan (clic droit > Transcrire). Le modèle doit être installé.
#[tauri::command]
#[specta::specta]
pub fn transcribe_media(
    media: MediaId,
    model: ModelId,
    // Langue confirmée par l'utilisateur (`fr`, `en`…) ; `None` = détection automatique.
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
    std::thread::Builder::new()
        .name("transcribe".into())
        .spawn(move || {
            let started = std::time::Instant::now();
            let result = (|| -> Result<Transcript, String> {
                let samples = decode_speech_audio(Path::new(&asset.path), 0)?;
                let progress_app = app.clone();
                let progress_media = media.clone();
                let mut last = std::time::Instant::now();
                let transcript = editor_ai::transcript::transcribe(
                    &model_path,
                    &samples,
                    language.as_deref(),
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
                let mut transcript = transcript;
                let path = Path::new(&asset.path);
                match speech_of(&app, path, &asset.fingerprint, 0, Detection::Vad) {
                    Ok((speech, _)) => {
                        editor_ai::transcript::align_to_speech(&mut transcript, &speech)
                    }
                    Err(e) => tracing::warn!(error = %e, "recalage sur la parole impossible"),
                }
                write_json(&transcript_path(&app, &asset.fingerprint)?, &transcript)?;
                Ok(transcript)
            })();
            match result {
                Ok(t) => {
                    tracing::info!(
                        seconds = started.elapsed().as_secs_f64(),
                        words = t.words().len(),
                        language = t.language,
                        "transcription terminée"
                    );
                    set_status(&app, &media, TaskState::Ready);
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

#[cfg(test)]
mod tests {
    use super::*;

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
