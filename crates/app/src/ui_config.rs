//! Réglages d'affichage de l'utilisateur (knowledge/04) : layouts de panneaux et raccourcis.
//!
//! Ce sont des fichiers JSON dans le dossier de config de l'app, JAMAIS dans le projet ni via
//! `dispatch` (pas d'entrée d'historique). Le contenu est opaque pour Rust : l'UI le valide
//! et répare un fichier invalide (layout par défaut, sans crash).

use serde::{Deserialize, Serialize};
use specta::Type;
use std::fs;
use std::path::PathBuf;
use tauri::AppHandle;

/// Fichiers autorisés : l'UI ne peut pas écrire n'importe où sur le disque.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum UiConfigFile {
    /// Layout courant et layouts nommés.
    Layouts,
    /// Raccourcis personnalisés (surcharges des raccourcis par défaut).
    Shortcuts,
    /// Écran d'accueil (V1) : projets récents (vignette comprise), nouveautés vues.
    Recents,
    /// Bibliothèque d'easings de l'utilisateur (V5) : ses courbes enregistrées comme préréglages.
    Easings,
}

impl UiConfigFile {
    fn file_name(self) -> &'static str {
        match self {
            UiConfigFile::Layouts => "layouts.json",
            UiConfigFile::Shortcuts => "shortcuts.json",
            UiConfigFile::Recents => "recents.json",
            UiConfigFile::Easings => "easings.json",
        }
    }
}

fn config_path(app: &AppHandle, file: UiConfigFile) -> Result<PathBuf, String> {
    let dir = crate::paths::config_dir(app)?;
    Ok(dir.join(file.file_name()))
}

/// Contenu du fichier, `None` s'il n'existe pas encore.
#[tauri::command]
#[specta::specta]
pub fn read_ui_config(file: UiConfigFile, app: AppHandle) -> Option<String> {
    let path = config_path(&app, file).ok()?;
    fs::read_to_string(path).ok()
}

/// Écrit le fichier d'un coup : écriture dans un fichier temporaire puis renommage, pour ne
/// jamais laisser un fichier à moitié écrit si l'app s'arrête pendant l'écriture.
#[tauri::command]
#[specta::specta]
pub fn write_ui_config(file: UiConfigFile, contents: String, app: AppHandle) -> Result<(), String> {
    let path = config_path(&app, file)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let temporary = path.with_extension("json.part");
    fs::write(&temporary, contents).map_err(|e| e.to_string())?;
    fs::rename(&temporary, &path).map_err(|e| e.to_string())
}

/// Exporte la bibliothèque d'easings (V5) vers un fichier choisi dans la boîte « Enregistrer »
/// (prépare le partage de préréglages). Seulement un `.json`.
#[tauri::command]
#[specta::specta]
pub fn export_easings(path: String, contents: String) -> Result<(), String> {
    let path = PathBuf::from(path);
    if path.extension().and_then(|e| e.to_str()) != Some("json") {
        return Err("the easing library is exported as a .json file".into());
    }
    // Le chemin vient de la webview : on n'écrit qu'une bibliothèque d'easings, et on ne remplace
    // qu'une autre bibliothèque (jamais un réglage de l'app ou d'un plugin).
    if !is_easing_library(&contents) {
        return Err("not an easing library".into());
    }
    if let Ok(existing) = fs::read_to_string(&path)
        && !is_easing_library(&existing)
    {
        return Err("this file is not an easing library".into());
    }
    fs::write(&path, contents).map_err(|e| e.to_string())
}

/// Texte au format de `serializeLibrary` (`ui/src/project/easings.ts`) : `{ version, easings: [] }`.
fn is_easing_library(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text)
        .map(|v| v["version"].is_number() && v["easings"].is_array())
        .unwrap_or(false)
}
