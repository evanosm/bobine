//! Dossiers de l'app (config, données, journaux).
//!
//! `EDITOR_CONFIG_DIR` (tous les builds, release compris : les mesures se font sur le binaire release) remplace les trois
//! dossiers par `<dossier>/config`, `<dossier>/data` et `<dossier>/logs` : une capture, un
//! essai ou une mesure ne touchent jamais aux réglages, récents et journaux de l'utilisateur.
//! Le cache des médias (proxys, waveforms) n'est pas concerné : il se reconstruit.

use std::path::PathBuf;
use tauri::{AppHandle, Manager};

/// Dossier isolé demandé par `EDITOR_CONFIG_DIR`, s'il y en a un.
fn isolated(kind: &str) -> Option<PathBuf> {
    let root = std::env::var_os("EDITOR_CONFIG_DIR")?;
    Some(PathBuf::from(root).join(kind))
}

/// Réglages de l'utilisateur : layouts, raccourcis, récents, réglages IA et d'export.
pub fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    match isolated("config") {
        Some(dir) => Ok(dir),
        None => app.path().app_config_dir().map_err(|e| e.to_string()),
    }
}

/// Données : modèles IA, fichier de récupération, adresse du serveur MCP.
pub fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    match isolated("data") {
        Some(dir) => Ok(dir),
        None => app.path().app_data_dir().map_err(|e| e.to_string()),
    }
}

/// Bruitages embarqués (`editor-sounds`), extraits ici au démarrage : dossier « Bruitages » du
/// navigateur de fichiers, et fichiers que Bob importe par `place_sound`.
pub fn sounds_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(data_dir(app)?.join("sounds"))
}

/// Rendus des plugins (Scaline) :`<Vidéos>/Bobine/Rendus`, repli `<données>/Rendus`. Sous
/// `EDITOR_CONFIG_DIR`, `<dossier>/renders` : un essai n'écrit rien dans les vidéos de l'utilisateur.
pub fn renders_dir(app: &AppHandle) -> Result<PathBuf, String> {
    if let Some(dir) = isolated("renders") {
        return Ok(dir);
    }
    match app.path().video_dir() {
        Ok(videos) => Ok(videos.join("Bobine").join("Rendus")),
        Err(_) => Ok(data_dir(app)?.join("Rendus")),
    }
}

pub fn log_dir(app: &AppHandle) -> Result<PathBuf, String> {
    match isolated("logs") {
        Some(dir) => Ok(dir),
        None => app.path().app_log_dir().map_err(|e| e.to_string()),
    }
}
