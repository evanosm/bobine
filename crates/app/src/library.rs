//! Panneau Médias (M3) : import de fichiers sans les placer, et vignettes pour la timeline
//! et la vue grille.
//!
//! L'import ne fait que lire les fichiers (probe, empreinte) puis envoie UNE transaction
//! `ImportMedia` + `SetMediaInfo` : une seule étape d'annulation, quel que soit le nombre
//! de fichiers. Le placement sur la timeline est fait par l'UI, avec `dispatch`.

use crate::folder_import::{self, MediaScan};
use crate::media_tasks::MediaTasks;
use crate::project;
use editor_core::command::{ImportMedia, ImportedAsset, SetMediaInfo};
use editor_core::ids::{MediaId, new_id};
use editor_core::model::MediaKind;
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Command, Flicks, Origin, Transaction};
use editor_media::MediaError;
use serde::Serialize;
use specta::Type;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// Un fichier refusé à l'import, avec la raison (traduite par l'UI à partir de son `code`).
#[derive(Debug, Clone, Serialize, Type)]
pub struct ImportFailure {
    pub path: String,
    pub error: MediaError,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct ImportReport {
    /// Médias créés par cet import.
    pub imported: Vec<MediaId>,
    pub failed: Vec<ImportFailure>,
    /// Fichiers déjà dans le projet (même chemin, ou même empreinte qu'un fichier encore là) :
    /// pas réimportés, leur média existant est repris.
    pub existing: Vec<MediaId>,
    /// Tous les médias de l'import (nouveaux et existants), dans l'ordre des chemins reçus :
    /// l'ordre dans lequel l'UI les pose sur la timeline.
    pub ordered: Vec<MediaId>,
}

/// Ce que l'import fait d'un chemin : média déjà connu, à créer, ou fichier illisible.
enum Probed {
    Known(MediaId),
    /// Chemin, sondage, empreinte et faits lus dans le fichier (SVG, page HyperFrames).
    New(String, editor_media::ProbeInfo, String, MediaFacts),
    Failed(String, MediaError),
}

/// Ce que l'app lit dans un fichier en plus de la sonde : descriptif d'un SVG (0.6-D), réglages
/// d'une page HyperFrames (0.9). Envoyés dans la transaction de l'import, jamais par Bob.
#[derive(Debug, Clone, Default)]
pub struct MediaFacts {
    pub vector: Option<editor_core::svg::VectorInfo>,
    pub composition: Option<editor_core::composition::CompositionInfo>,
}

impl MediaFacts {
    /// Commandes qui posent ces faits sur le média importé.
    pub fn commands(self, media: &MediaId) -> Vec<Command> {
        let mut out = Vec::new();
        if let Some(vector) = self.vector {
            out.push(Command::SetMediaVector(editor_core::svg::SetMediaVector {
                media: media.clone(),
                vector,
            }));
        }
        if let Some(composition) = self.composition {
            out.push(Command::SetMediaComposition(
                editor_core::composition::SetMediaComposition {
                    media: media.clone(),
                    composition,
                },
            ));
        }
        out
    }
}

/// Sonde un fichier à importer : un SVG (0.6-D) ou une page HyperFrames (0.9) est lu et vérifié
/// en entier, ses faits partent avec l'import. Le même chemin pour tous les imports.
pub fn probe_for_import(
    file: &std::path::Path,
) -> Result<(editor_media::ProbeInfo, MediaFacts), MediaError> {
    if editor_media::is_svg(file) {
        let (info, vector) = editor_media::probe_svg(file)?;
        let facts = MediaFacts {
            vector: Some(vector),
            ..Default::default()
        };
        return Ok((info, facts));
    }
    if editor_media::is_composition(file) {
        // Sans programme de rendu (release avant le lot 2f), une composition ne pourrait ni
        // s'afficher ni s'exporter : refusée à l'import plutôt que cassée dans le projet.
        if !crate::compositions::available() {
            return Err(MediaError::UnsupportedCodec {
                path: file.to_path_buf(),
                codec: "html".into(),
            });
        }
        let (info, composition) = editor_media::probe_composition(file)?;
        let facts = MediaFacts {
            composition: Some(composition),
            ..Default::default()
        };
        return Ok((info, facts));
    }
    editor_media::probe(file).map(|info| (info, MediaFacts::default()))
}

/// Importe des fichiers dans le projet. `label` est le libellé de l'historique, traduit par
/// l'UI. Les fichiers illisibles sont listés dans `failed`, les autres sont importés ; un
/// fichier déjà dans le projet n'est pas importé une seconde fois (0.3, import de dossiers).
#[tauri::command]
#[specta::specta]
pub async fn import_files(
    paths: Vec<String>,
    label: String,
    app: AppHandle,
) -> Result<ImportReport, String> {
    let project = project::current_project(&app);
    let known_paths: HashMap<String, MediaId> = project
        .media
        .iter()
        .map(|m| (m.path.clone(), m.id.clone()))
        .collect();
    let known_prints: Vec<(String, String, MediaId)> = project
        .media
        .iter()
        .map(|m| (m.fingerprint.clone(), m.path.clone(), m.id.clone()))
        .collect();
    // Empreinte et probe lisent le disque : hors du thread principal.
    let probed = tauri::async_runtime::spawn_blocking(move || {
        let mut seen: Vec<String> = Vec::new();
        let mut out: Vec<Probed> = Vec::new();
        for path in paths {
            if let Some(id) = known_paths.get(&path) {
                out.push(Probed::Known(id.clone()));
                continue;
            }
            let file = PathBuf::from(&path);
            let fingerprint = match editor_media::fingerprint(&file) {
                Ok(f) => f,
                Err(e) => {
                    let error = MediaError::Open {
                        path: file.clone(),
                        message: e.to_string(),
                    };
                    out.push(Probed::Failed(path, error));
                    continue;
                }
            };
            // Même contenu qu'un média du projet dont le fichier est encore là (un média hors
            // ligne ne doit pas « avaler » le fichier qu'on importe à sa nouvelle place).
            let twin = known_prints.iter().find(|(print, other, _)| {
                *print == fingerprint && editor_media::is_local_file(std::path::Path::new(other))
            });
            if let Some((_, _, id)) = twin {
                out.push(Probed::Known(id.clone()));
                continue;
            }
            // Le même fichier deux fois dans la liste (un dossier et son contenu déposés ensemble).
            if seen.contains(&fingerprint) {
                continue;
            }
            match probe_for_import(&file) {
                Ok((info, facts)) => {
                    seen.push(fingerprint.clone());
                    out.push(Probed::New(path, info, fingerprint, facts));
                }
                Err(error) => out.push(Probed::Failed(path, error)),
            }
        }
        out
    })
    .await
    .map_err(|e| e.to_string())?;

    let mut report = ImportReport {
        imported: Vec::new(),
        failed: Vec::new(),
        existing: Vec::new(),
        ordered: Vec::new(),
    };
    let mut assets = Vec::new();
    let mut infos = Vec::new();
    for item in probed {
        match item {
            Probed::Known(id) => {
                if !report.existing.contains(&id) {
                    report.existing.push(id.clone());
                }
                report.ordered.push(id);
            }
            Probed::New(path, info, fingerprint, facts) => {
                let id = MediaId::new(new_id());
                assets.push(ImportedAsset {
                    id: id.clone(),
                    path,
                    fingerprint,
                });
                infos.push(Command::SetMediaInfo(SetMediaInfo {
                    media: id.clone(),
                    info: info.to_media_info(),
                }));
                infos.extend(facts.commands(&id));
                report.imported.push(id.clone());
                report.ordered.push(id);
            }
            Probed::Failed(path, error) => report.failed.push(ImportFailure { path, error }),
        }
    }
    if assets.is_empty() {
        return Ok(report);
    }
    let mut commands = vec![Command::ImportMedia(ImportMedia { assets })];
    commands.extend(infos);
    let transaction = Transaction {
        label,
        origin: Origin::User,
        commands,
    };
    project::apply(&app, &transaction).map_err(|e| e.to_string())?;
    Ok(report)
}

/// Remplace chaque dossier de la liste par les médias qu'il contient, sous-dossiers compris
/// (0.3, import de dossiers) ; un fichier reste tel quel. Lecture seule, hors du thread principal.
#[tauri::command]
#[specta::specta]
pub async fn expand_media_paths(paths: Vec<String>) -> Result<MediaScan, String> {
    tauri::async_runtime::spawn_blocking(move || folder_import::expand(&paths))
        .await
        .map_err(|e| e.to_string())
}

/// Date d'un fichier de média : création (tournage, copie), sinon modification.
#[derive(Debug, Clone, Serialize, Type)]
pub struct MediaFileDate {
    pub media: MediaId,
    /// Millisecondes depuis 1970.
    pub date_ms: i64,
}

/// Dates des fichiers des médias du projet, pour le tri « Date » du panneau Médias (0.3).
/// Lecture seule, rien n'est gardé dans le projet ; un fichier absent ou distant est omis.
#[tauri::command]
#[specta::specta]
pub async fn get_media_file_dates(app: AppHandle) -> Vec<MediaFileDate> {
    let project = project::current_project(&app);
    tauri::async_runtime::spawn_blocking(move || {
        project
            .media
            .iter()
            .filter_map(|m| {
                let path = std::path::Path::new(&m.path);
                // Jamais d'accès à un partage réseau (voir `is_remote_path`).
                if !editor_media::is_local_file(path) {
                    return None;
                }
                let meta = path.metadata().ok()?;
                let date_ms = millis(meta.created()).or_else(|| millis(meta.modified()))?;
                Some(MediaFileDate {
                    media: m.id.clone(),
                    date_ms,
                })
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

fn millis(time: std::io::Result<std::time::SystemTime>) -> Option<i64> {
    let since = time.ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_millis() as i64)
}

/// Petite image RGBA, encodée en base64 pour passer par l'IPC JSON.
#[derive(Debug, Clone, Serialize, Type)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    /// Octets RGBA (largeur × hauteur × 4) en base64.
    pub rgba_base64: String,
}

/// Cache mémoire des vignettes : au plus `CAPACITY` images, les plus anciennes sortent
/// d'abord. À 54 px de haut, une vignette 16:9 pèse environ 12 Ko.
pub struct ThumbnailCache {
    state: Mutex<CacheState>,
    /// Une seule vignette décodée à la fois : la timeline en demande beaucoup d'un coup,
    /// et la lecture doit garder la priorité sur le CPU.
    pub(crate) decode: Mutex<()>,
}

#[derive(Default)]
struct CacheState {
    images: HashMap<String, Thumbnail>,
    order: VecDeque<String>,
}

const CAPACITY: usize = 600;

impl ThumbnailCache {
    pub fn new() -> ThumbnailCache {
        ThumbnailCache {
            state: Mutex::new(CacheState::default()),
            decode: Mutex::new(()),
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<Thumbnail> {
        lock(&self.state).images.get(key).cloned()
    }

    pub(crate) fn put(&self, key: String, thumb: Thumbnail) {
        let mut state = lock(&self.state);
        if state.images.insert(key.clone(), thumb).is_none() {
            state.order.push_back(key);
        }
        while state.order.len() > CAPACITY {
            if let Some(old) = state.order.pop_front() {
                state.images.remove(&old);
            }
        }
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// Vignette d'un média à l'instant `time` (temps du média), `height` pixels de haut.
/// Lue dans le proxy quand il existe (une frame MJPEG se décode seule, sans GOP).
#[tauri::command]
#[specta::specta]
pub async fn get_thumbnail(
    media: MediaId,
    time: Flicks,
    height: u32,
    app: AppHandle,
) -> Result<Option<Thumbnail>, MediaError> {
    decode_thumbnail(media, time, height, false, app).await
}

/// Plus grande image demandée par un plugin (`media.thumbnail`, 0.6.5) : un espace de suivi
/// plein écran. 1440 px de haut en RGBA pèsent ~11 Mo, ~15 Mo en base64 sur l'IPC.
pub const PLUGIN_FRAME_MAX_HEIGHT: u32 = 1440;

/// Image d'un média pour un plugin (0.6.5) : l'image EXACTE à `time` (pas arrondie au dixième
/// de seconde), jusqu'à `PLUGIN_FRAME_MAX_HEIGHT` px, lue dans le fichier d'origine (le proxy
/// est trop petit pour poser un point au pixel), jamais gardée dans le cache des vignettes.
#[tauri::command]
#[specta::specta]
pub async fn get_plugin_frame(
    media: MediaId,
    time: Flicks,
    height: u32,
    app: AppHandle,
) -> Result<Option<Thumbnail>, MediaError> {
    decode_thumbnail(media, time, height, true, app).await
}

/// `exact` : image d'un plugin (voir `get_plugin_frame`) ; sinon vignette de l'app (256 px au
/// plus, instant arrondi au dixième de seconde, proxy si présent, cache partagé).
async fn decode_thumbnail(
    media: MediaId,
    time: Flicks,
    height: u32,
    exact: bool,
    app: AppHandle,
) -> Result<Option<Thumbnail>, MediaError> {
    let height = if exact {
        height.clamp(16, PLUGIN_FRAME_MAX_HEIGHT)
    } else {
        height.clamp(16, 256)
    };
    let project = project::current_project(&app);
    let Some(asset) = project.asset(&media) else {
        return Ok(None);
    };
    let Some(info) = asset.info.clone() else {
        return Ok(None);
    };
    if info.kind == MediaKind::Audio {
        return Ok(None);
    }
    let is_still = info.kind == MediaKind::Image;
    // Une vignette par frame entière de 1/10 s : les demandes voisines partagent le cache.
    let time = if is_still {
        Flicks::ZERO
    } else if exact {
        time
    } else {
        Flicks((time.0 / (FLICKS_PER_SECOND / 10)) * (FLICKS_PER_SECOND / 10))
    };
    // Composition HyperFrames (0.9) : image de son rendu aux réglages par défaut. shortcut: pas
    // encore rendu = pas de vignette (rendu demandé), elle vient à la demande suivante.
    if asset.composition.is_some() {
        let page = PathBuf::from(&asset.path);
        let Some(file) = crate::compositions::cache_file(&page, None) else {
            return Ok(None);
        };
        if !file.is_file() {
            crate::compositions::request(&page, None, &file);
            return Ok(None);
        }
        let index = time.to_frame_floor(info.fps);
        let image = tauri::async_runtime::spawn_blocking(move || {
            editor_media::rgba_video_thumbnail(&file, index, height)
        })
        .await
        .map_err(|e| MediaError::Decode {
            message: e.to_string(),
        })??;
        return Ok(Some(Thumbnail {
            width: image.width,
            height: image.height,
            rgba_base64: base64(&image.data),
        }));
    }
    let key = format!("{}:{}:{height}", media.0, time.0);
    let cache = app.state::<ThumbnailCache>();
    if !exact && let Some(found) = cache.get(&key) {
        return Ok(Some(found));
    }

    let proxy = if exact {
        None
    } else {
        app.state::<MediaTasks>()
            .proxies()
            .get(&media)
            .map(|p| p.path.clone())
    };
    let path = proxy.unwrap_or_else(|| PathBuf::from(&asset.path));
    let app_for_thread = app.clone();
    let image = tauri::async_runtime::spawn_blocking(move || {
        let cache = app_for_thread.state::<ThumbnailCache>();
        let _turn = lock(&cache.decode);
        editor_media::thumbnail(&path, time, height, is_still)
    })
    .await
    .map_err(|e| MediaError::Decode {
        message: e.to_string(),
    })??;

    let thumb = Thumbnail {
        width: image.width,
        height: image.height,
        rgba_base64: base64(&image.data),
    };
    if !exact {
        cache.put(key, thumb.clone());
    }
    Ok(Some(thumb))
}

/// Encodage base64 standard (RFC 4648), avec `=` de remplissage.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        // Trois octets = 24 bits = quatre caractères de 6 bits.
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Médias dont le fichier local n'existe plus à son chemin (badge « Hors ligne » du panneau Médias).
#[tauri::command]
#[specta::specta]
pub fn get_offline_media(app: AppHandle) -> Vec<MediaId> {
    project::current_project(&app)
        .media
        .iter()
        // URL ou partage réseau : hors ligne, sans jamais y accéder (voir `is_remote_path`).
        .filter(|m| !editor_media::is_local_file(std::path::Path::new(&m.path)))
        .map(|m| m.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_matches_the_rfc_examples() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
