//! Dictée à l'agent (V2, knowledge/12 « Voix ») : micro ouvert seulement pendant l'écoute,
//! vumètre, transcription locale (whisper.cpp) au relâchement. L'audio reste en mémoire et
//! n'est JAMAIS envoyé sur le réseau ni écrit sur le disque.
//!
//! Le modèle est chargé dès le début de l'écoute, en parallèle : au relâchement, il ne
//! reste que la transcription (mesurée < 1 s pour une phrase de 5 s, `bench/RESULTS.md`).
//! Il est libéré après chaque phrase : la RAM au repos ne change pas.

use crate::agent::load_settings;
use editor_ai::dictation::{self, Dictation};
use editor_ai::models::ModelId;
use editor_audio::AudioInput;
use serde::Serialize;
use specta::Type;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

/// Niveau du micro pendant l'écoute, dans [0, 1] (vumètre du bouton agent), ~20 fois par s.
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct VoiceLevel {
    pub level: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum VoiceErrorCode {
    /// Aucun modèle whisper installé (le télécharger depuis l'UI).
    MissingModel,
    NoMicrophone,
    NotListening,
    Failed,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct VoiceFailure {
    pub code: VoiceErrorCode,
    pub detail: String,
}

fn fail(code: VoiceErrorCode, detail: impl ToString) -> VoiceFailure {
    VoiceFailure {
        code,
        detail: detail.to_string(),
    }
}

/// Une écoute en cours.
struct Listening {
    input: AudioInput,
    /// Chargement du modèle, lancé avec l'écoute.
    model: JoinHandle<Result<Dictation, String>>,
    /// Arrête le thread du vumètre.
    stop_meter: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct Voice {
    listening: Mutex<Option<Listening>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Le plus petit modèle installé qui tient la latence : `base`, puis `small`, puis `tiny`
/// (knowledge/12 : « base ou small, à mesurer » ; `base` mesuré à 0,9 s pour 5 s de parole).
/// `medium` en dernier recours (plus lent, mais mieux que rien).
fn dictation_model(app: &AppHandle) -> Option<PathBuf> {
    let dir = crate::paths::data_dir(app).ok()?.join("models");
    [
        ModelId::WhisperBase,
        ModelId::WhisperSmall,
        ModelId::WhisperTiny,
        ModelId::WhisperMedium,
    ]
    .into_iter()
    .map(|id| id.path(&dir))
    .find(|path| path.exists())
}

/// Ouvre le micro et commence l'écoute. Sans effet si une écoute est déjà en cours.
#[tauri::command]
#[specta::specta]
pub fn start_listening(app: AppHandle, voice: State<'_, Voice>) -> Result<(), VoiceFailure> {
    let mut listening = lock(&voice.listening);
    if listening.is_some() {
        return Ok(());
    }
    let model_path = dictation_model(&app)
        .ok_or_else(|| fail(VoiceErrorCode::MissingModel, "no whisper model installed"))?;
    let input = AudioInput::open().map_err(|e| fail(VoiceErrorCode::NoMicrophone, e))?;
    let model = std::thread::spawn(move || Dictation::load(&model_path).map_err(|e| e.to_string()));
    let stop_meter = Arc::new(AtomicBool::new(false));
    let source = input.level_source();
    let stop = Arc::clone(&stop_meter);
    let meter_app = app.clone();
    // Vumètre : un niveau toutes les 50 ms, seulement pendant l'écoute (aucun coût sinon).
    std::thread::spawn(move || {
        while !stop.load(Ordering::Acquire) {
            let level = dictation::level(&lock(&source));
            if let Err(e) = (VoiceLevel { level }).emit(&meter_app) {
                tracing::warn!(error = %e, "niveau du micro non émis");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    *listening = Some(Listening {
        input,
        model,
        stop_meter,
    });
    Ok(())
}

/// Ferme le micro et transcrit ce qui a été dit. `language` : langue de l'interface, ignorée
/// si la détection automatique est activée dans les réglages.
#[tauri::command]
#[specta::specta]
pub async fn stop_listening(language: String, app: AppHandle) -> Result<String, VoiceFailure> {
    let session = lock(&app.state::<Voice>().listening).take();
    let Some(session) = session else {
        return Err(fail(VoiceErrorCode::NotListening, "not listening"));
    };
    session.stop_meter.store(true, Ordering::Release);
    let (rate, channels) = (session.input.sample_rate(), session.input.channels());
    // Le micro est fermé ici, avant la transcription.
    let samples = session.input.finish();
    let detect = load_settings(&app).voice_detect_language;
    let model = session.model;
    tauri::async_runtime::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let audio = dictation::to_whisper_format(&samples, rate, channels);
        let dictation = model
            .join()
            .map_err(|_| fail(VoiceErrorCode::Failed, "model thread panicked"))?
            .map_err(|e| fail(VoiceErrorCode::Failed, e))?;
        let language = (!detect).then(|| language.chars().take(2).collect::<String>());
        let text = dictation
            .transcribe(&audio, language.as_deref())
            .map_err(|e| fail(VoiceErrorCode::Failed, e))?;
        tracing::info!(
            seconds = audio.len() as f64 / 16_000.0,
            ms = started.elapsed().as_millis() as u64,
            "dictée transcrite"
        );
        Ok(text)
    })
    .await
    .map_err(|e| fail(VoiceErrorCode::Failed, e))?
}

/// Échap : ferme le micro et oublie ce qui a été dit.
#[tauri::command]
#[specta::specta]
pub fn cancel_listening(voice: State<'_, Voice>) {
    if let Some(session) = lock(&voice.listening).take() {
        session.stop_meter.store(true, Ordering::Release);
        drop(session.input);
    }
}
