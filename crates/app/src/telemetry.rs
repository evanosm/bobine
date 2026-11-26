//! Mesure d'usage (V8, knowledge/13 §9) : désactivée tant que l'utilisateur n'a pas dit oui.
//! Événements nommés et nettoyés par `editor-telemetry`, envoyés par lots à PostHog (région UE).
//!
//! Clé du projet PostHog posée à la compilation (`BOBINE_POSTHOG_KEY`, `BOBINE_POSTHOG_HOST`) ;
//! en dev, les variables d'environnement la remplacent. Sans clé : rien n'est envoyé.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use editor_telemetry::{EventName, EventProp, Queue};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tauri::{AppHandle, Manager, State};

const DEFAULT_HOST: &str = "https://eu.i.posthog.com";
const FLUSH_EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct TelemetrySettings {
    /// `None` : pas encore demandé ; l'UI pose la question au premier lancement.
    consent: Option<bool>,
    /// Identifiant aléatoire de l'installation (jamais lié à la machine ni à l'utilisateur).
    install_id: String,
}

/// État partagé : réglages et file d'attente.
#[derive(Default)]
pub struct Telemetry {
    settings: Mutex<Option<TelemetrySettings>>,
    queue: Mutex<Queue>,
}

fn setting(compiled: Option<&'static str>, name: &str) -> Option<String> {
    let runtime = if cfg!(debug_assertions) {
        std::env::var(name).ok()
    } else {
        None
    };
    runtime
        .or_else(|| compiled.map(str::to_string))
        .filter(|v| !v.trim().is_empty())
}

fn api_key() -> Option<String> {
    setting(option_env!("BOBINE_POSTHOG_KEY"), "BOBINE_POSTHOG_KEY")
}

fn host() -> String {
    setting(option_env!("BOBINE_POSTHOG_HOST"), "BOBINE_POSTHOG_HOST")
        .unwrap_or_else(|| DEFAULT_HOST.to_string())
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::paths::config_dir(app)?.join("telemetry.json"))
}

// `MutexGuard` empoisonné (un thread a paniqué en le tenant) : on reprend la valeur quand même.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Réglages lus une fois, créés au premier appel (avec un identifiant d'installation neuf).
fn settings(app: &AppHandle) -> TelemetrySettings {
    let state = app.state::<Telemetry>();
    let mut cached = lock(&state.settings);
    if let Some(s) = cached.as_ref() {
        return s.clone();
    }
    let loaded = settings_path(app)
        .ok()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str::<TelemetrySettings>(&text).ok())
        .filter(|s| !s.install_id.is_empty());
    let s = loaded.unwrap_or_else(|| {
        let fresh = TelemetrySettings {
            consent: None,
            install_id: editor_core::ids::new_id().to_lowercase(),
        };
        save(app, &fresh);
        fresh
    });
    *cached = Some(s.clone());
    s
}

fn save(app: &AppHandle, s: &TelemetrySettings) {
    let result = settings_path(app).and_then(|path| {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
        fs::write(path, text).map_err(|e| e.to_string())
    });
    if let Err(e) = result {
        tracing::warn!(error = %e, "réglages de mesure non enregistrés");
    }
}

fn enabled(app: &AppHandle) -> bool {
    api_key().is_some() && settings(app).consent == Some(true)
}

/// Propriétés ajoutées à chaque événement.
fn common() -> Map<String, Value> {
    let mut map = Map::new();
    // Un seul projet PostHog « Genez » : `product` et `surface` séparent les sources (site, app, api).
    map.insert("product".into(), json!("bobine"));
    map.insert("surface".into(), json!("app"));
    map.insert("app_version".into(), json!(env!("CARGO_PKG_VERSION")));
    map.insert("os".into(), json!(std::env::consts::OS));
    map.insert("arch".into(), json!(std::env::consts::ARCH));
    map.insert("plan".into(), json!(crate::account::current_plan()));
    map.insert("dev_build".into(), json!(cfg!(debug_assertions)));
    map
}

/// Ajoute un événement à la file (rien si l'utilisateur n'a pas accepté).
pub fn track(app: &AppHandle, name: EventName, properties: Map<String, Value>) {
    if !enabled(app) {
        return;
    }
    let state = app.state::<Telemetry>();
    let full = {
        let mut queue = lock(&state.queue);
        queue.push(editor_telemetry::Event {
            name,
            properties: editor_telemetry::sanitize(properties),
            timestamp: editor_telemetry::rfc3339(now()),
        });
        queue.len() >= editor_telemetry::BATCH_SIZE
    };
    if full {
        let app = app.clone();
        std::thread::spawn(move || flush(&app));
    }
}

/// Relie l'historique anonyme de l'appareil au compte (à la connexion).
pub fn identify(app: &AppHandle, account_id: &str) {
    let (Some(key), true) = (api_key(), enabled(app)) else {
        return;
    };
    let body = editor_telemetry::identify_body(
        &key,
        &settings(app).install_id,
        account_id,
        &editor_telemetry::rfc3339(now()),
    );
    std::thread::spawn(move || {
        if let Err(e) = post(&body) {
            tracing::debug!(error = %e, "liaison de la mesure au compte non envoyée");
        }
    });
}

fn post(body: &Value) -> Result<(), String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .new_agent();
    agent
        .post(format!("{}/batch/", host().trim_end_matches('/')))
        .send_json(body)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Envoie ce qui attend, lot par lot. Un échec remet le lot dans la file (réessayé plus tard).
pub fn flush(app: &AppHandle) {
    let Some(key) = api_key() else { return };
    if !enabled(app) {
        return;
    }
    let state = app.state::<Telemetry>();
    let distinct_id = settings(app).install_id;
    let common = common();
    loop {
        let batch = lock(&state.queue).take_batch();
        if batch.is_empty() {
            return;
        }
        let body = editor_telemetry::batch_body(&key, &distinct_id, &common, &batch);
        if let Err(e) = post(&body) {
            tracing::debug!(error = %e, "mesure non envoyée, nouvel essai plus tard");
            lock(&state.queue).put_back(batch);
            return;
        }
    }
}

/// Envoi régulier en arrière-plan, et l'événement de lancement.
pub fn start_background(app: AppHandle) {
    track(&app, EventName::AppStarted, Map::new());
    let spawned = std::thread::Builder::new()
        .name("telemetry".into())
        .spawn(move || {
            loop {
                std::thread::sleep(FLUSH_EVERY);
                flush(&app);
            }
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "thread de mesure non démarré");
    }
}

// --- Commandes ----------------------------------------------------------------------------

/// `None` : l'UI doit poser la question (premier lancement) ; `Some` : réponse donnée.
#[tauri::command]
#[specta::specta]
pub fn get_telemetry_consent(app: AppHandle) -> Option<bool> {
    settings(&app).consent
}

/// Oui ou non à la mesure. Non : tout ce qui attend est effacé.
#[tauri::command]
#[specta::specta]
pub fn set_telemetry_consent(consent: bool, app: AppHandle, state: State<'_, Telemetry>) {
    let mut s = settings(&app);
    s.consent = Some(consent);
    save(&app, &s);
    *lock(&state.settings) = Some(s);
    if !consent {
        lock(&state.queue).clear();
    }
}

/// Événement venu de l'UI (liste fermée, propriétés nettoyées).
#[tauri::command]
#[specta::specta]
pub fn track_event(name: EventName, properties: HashMap<String, EventProp>, app: AppHandle) {
    track(&app, name, editor_telemetry::to_properties(properties));
}

/// Identifiant aléatoire de l'installation, joint aux retours envoyés par l'utilisateur.
pub(crate) fn install_id(app: &AppHandle) -> String {
    settings(app).install_id
}
