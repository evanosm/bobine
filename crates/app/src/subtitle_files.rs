//! Sous-titres SRT et VTT (0.6.3) : lire un fichier en piste de sous-titres, écrire une piste en
//! fichier. L'import calcule la commande `AddCaptions` côté Rust (le fichier est HOSTILE : taille
//! plafonnée par `persist::read_limited`) ; l'UI la pose en UNE transaction annulable. Bob et le
//! MCP n'ont aucun accès à ces commandes : un fichier ne vient jamais d'une proposition.

use crate::project;
use editor_core::command::AddCaptions;
use editor_core::ids::TrackId;
use editor_core::persist::read_limited;
use editor_core::subtitles::{self, Format, MAX_FILE_BYTES};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;
use tauri::AppHandle;

/// Format d'un fichier de sous-titres.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleFormat {
    Srt,
    Vtt,
}

impl From<SubtitleFormat> for Format {
    fn from(format: SubtitleFormat) -> Format {
        match format {
            SubtitleFormat::Srt => Format::Srt,
            SubtitleFormat::Vtt => Format::Vtt,
        }
    }
}

/// Ce que donne la lecture d'un fichier de sous-titres.
#[derive(Debug, Clone, Serialize, Type)]
pub struct SubtitleImport {
    /// La commande qui pose la piste ; `None` si le fichier ne contient aucune entrée valable.
    pub command: Option<AddCaptions>,
    /// Entrées posées.
    pub count: u32,
    /// Entrées ignorées (mal formées, vides, fin avant le début, au-delà du plafond).
    pub skipped: u32,
}

/// Lit `path` (.srt ou .vtt) et prépare la piste de sous-titres de la séquence active.
#[tauri::command]
#[specta::specta]
pub async fn plan_subtitle_import(
    path: String,
    track: TrackId,
    id_prefix: String,
    name: String,
    app: AppHandle,
) -> Result<SubtitleImport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = read_limited(Path::new(&path), MAX_FILE_BYTES, &["srt", "vtt"])
            .map_err(|e| e.to_string())?;
        let parsed = subtitles::parse(&subtitles::decode(&bytes));
        let project = project::current_project(&app);
        let sequence = project.active().ok_or("no active sequence")?;
        let look = editor_ai::captions::default_look(sequence, false);
        let planned = subtitles::import_command(
            &parsed.cues,
            sequence.fps,
            &track,
            &name,
            &id_prefix,
            Some(look),
        );
        Ok(match planned {
            Some((command, dropped)) => SubtitleImport {
                count: command.items.len() as u32,
                skipped: parsed.skipped + dropped,
                command: Some(command),
            },
            None => SubtitleImport {
                command: None,
                count: 0,
                skipped: parsed.skipped,
            },
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Écrit la piste de sous-titres `track` de la séquence active dans `path` (`.srt` ou `.vtt`
/// selon `format`). Renvoie le nombre d'entrées écrites ; une piste vide est une erreur (`empty`).
#[tauri::command]
#[specta::specta]
pub async fn export_subtitles(
    track: TrackId,
    format: SubtitleFormat,
    path: String,
    app: AppHandle,
) -> Result<u32, String> {
    let format = Format::from(format);
    let extension = Path::new(&path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extension != format.extension() {
        return Err("unexpected file extension".into());
    }
    let project = project::current_project(&app);
    let sequence = project.active().ok_or("no active sequence")?;
    let found = sequence
        .tracks
        .iter()
        .find(|t| t.id == track)
        .ok_or("no such track")?;
    let cues = subtitles::cues_of_track(found);
    if cues.is_empty() {
        return Err("empty".into());
    }
    let text = subtitles::write(&cues, format);
    let count = cues.len() as u32;
    tauri::async_runtime::spawn_blocking(move || std::fs::write(&path, text))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    Ok(count)
}
