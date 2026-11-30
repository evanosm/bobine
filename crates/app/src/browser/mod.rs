//! Panneau Fichiers (0.3, accès rapides : `docs/0.3/suivi-et-motion.md` §8) : parcourir des
//! dossiers, des clés USB et des disques externes sans importer, préécouter, puis importer
//! seulement à l'utilisation (glisser vers la timeline, « Importer dans le projet »).
//!
//! - `rules` : règles pures (racines autorisées, listage, pages, recherche, réglages) ;
//! - `volumes` : disques montés par plateforme, identifiant stable ;
//! - `meta` : métadonnées et formes d'onde en cache ;
//! - `preview` : préécoute sur une sortie audio à part.
//!
//! Réglages (accès rapides, vues, favoris, étiquettes) dans `<config>/browser.json`
//! (`paths.rs`, `EDITOR_CONFIG_DIR` respecté), jamais dans le projet.

pub mod meta;
pub mod preview;
pub mod rules;
mod volumes;

use crate::library::{Thumbnail, ThumbnailCache, base64};
use rules::{
    BrowserConfig, BrowserError, BrowserView, Crumb, DirEntry, DirPage, PlaceState, QuickAccess,
    Volume,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager};

const CONFIG_FILE: &str = "browser.json";
/// Intervalle de surveillance des disques (apparition, retrait).
const VOLUME_POLL: Duration = Duration::from_secs(2);
/// Listages gardés pour servir leurs pages suivantes.
const LISTINGS_KEPT: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PlaceKind {
    QuickAccess,
    Volume,
    Standard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StandardFolder {
    Desktop,
    Downloads,
    Music,
    Videos,
    /// Les bruitages embarqués, extraits dans le dossier des données.
    Sounds,
}

/// Un emplacement de la colonne de gauche.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct Place {
    /// Id d'accès rapide, `vol:…` ou `std:…`.
    pub id: String,
    pub kind: PlaceKind,
    /// Nom donné (accès rapide) ou nom du volume ; vide pour un dossier standard (traduit).
    pub name: String,
    pub color: Option<String>,
    pub path: String,
    pub state: PlaceState,
    pub standard: Option<StandardFolder>,
    pub removable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct BrowserSnapshot {
    pub places: Vec<Place>,
    pub config: BrowserConfig,
}

/// Événement : les emplacements ont changé (disque branché ou retiré).
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct BrowserPlacesChanged {
    pub places: Vec<Place>,
}

#[derive(Default)]
pub struct BrowserState {
    config: Mutex<BrowserConfig>,
    volumes: Mutex<Vec<Volume>>,
    listings: Mutex<HashMap<PathBuf, Arc<Vec<DirEntry>>>>,
    /// Numéro de la recherche en cours : une nouvelle recherche arrête la précédente.
    search_turn: AtomicU64,
    meta: meta::MetaCache,
    preview: preview::Preview,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::paths::config_dir(app)?.join(CONFIG_FILE))
}

/// Charge les réglages et lance la surveillance des disques (au démarrage).
pub fn init(app: &AppHandle) {
    let state = app.state::<BrowserState>();
    if let Ok(path) = config_path(app)
        && let Ok(text) = std::fs::read_to_string(path)
    {
        *lock(&state.config) = rules::parse_config(&text);
    }
    // Les bruitages embarqués apparaissent dans le dossier « Bruitages » (copie réparée si abîmée).
    if let Ok(dir) = crate::paths::sounds_dir(app)
        && let Err(e) = editor_sounds::extract_all(&dir)
    {
        tracing::warn!(error = %e, "bruitages non extraits");
    }
    let volume = lock(&state.config).preview_volume;
    state.preview.set_volume(volume);

    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("browser-volumes".into())
        .spawn(move || {
            let mut scanner = volumes::VolumeScanner::default();
            loop {
                let found = scanner.scan();
                let state = app.state::<BrowserState>();
                let changed = {
                    let mut current = lock(&state.volumes);
                    let changed = *current != found;
                    *current = found;
                    changed
                };
                if changed {
                    let event = BrowserPlacesChanged {
                        places: places(&app),
                    };
                    if let Err(e) = tauri_specta::Event::emit(&event, &app) {
                        tracing::warn!(error = %e, "événement BrowserPlacesChanged non émis");
                    }
                }
                std::thread::sleep(VOLUME_POLL);
            }
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "surveillance des disques indisponible");
    }
}

/// Écrit `browser.json` d'un coup (fichier temporaire puis renommage).
fn save(app: &AppHandle, config: &BrowserConfig) {
    let write = || -> Result<(), String> {
        let path = config_path(app)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
        let temporary = path.with_extension("json.part");
        std::fs::write(&temporary, text).map_err(|e| e.to_string())?;
        std::fs::rename(&temporary, &path).map_err(|e| e.to_string())
    };
    if let Err(e) = write() {
        tracing::warn!(error = %e, "réglages du panneau Fichiers non enregistrés");
    }
}

fn standard_folders(app: &AppHandle) -> Vec<(StandardFolder, PathBuf)> {
    let paths = app.path();
    [
        (StandardFolder::Desktop, paths.desktop_dir()),
        (StandardFolder::Downloads, paths.download_dir()),
        (StandardFolder::Music, paths.audio_dir()),
        (StandardFolder::Videos, paths.video_dir()),
    ]
    .into_iter()
    .filter_map(|(kind, path)| Some((kind, path.ok()?)))
    .chain(
        crate::paths::sounds_dir(app)
            .ok()
            .map(|path| (StandardFolder::Sounds, path)),
    )
    .filter(|(_, path)| path.is_dir())
    .collect()
}

fn standard_id(kind: StandardFolder) -> &'static str {
    match kind {
        StandardFolder::Desktop => "std:desktop",
        StandardFolder::Downloads => "std:downloads",
        StandardFolder::Music => "std:music",
        StandardFolder::Videos => "std:videos",
        StandardFolder::Sounds => "std:sounds",
    }
}

/// Emplacements : accès rapides, puis disques, puis dossiers standards.
fn places(app: &AppHandle) -> Vec<Place> {
    let state = app.state::<BrowserState>();
    let config = lock(&state.config).clone();
    let volumes = lock(&state.volumes).clone();
    let mut out = Vec::new();
    for access in &config.accesses {
        let (path, place_state) = rules::resolve_access(access, &volumes);
        out.push(Place {
            id: access.id.clone(),
            kind: PlaceKind::QuickAccess,
            name: access.name.clone(),
            color: Some(access.color.clone()),
            path: path.to_string_lossy().into_owned(),
            state: place_state,
            standard: None,
            removable: access.volume.is_some(),
        });
    }
    for volume in &volumes {
        out.push(Place {
            id: volume.id.clone(),
            kind: PlaceKind::Volume,
            name: volume.name.clone(),
            color: None,
            path: volume.mount.clone(),
            state: PlaceState::Available,
            standard: None,
            removable: true,
        });
    }
    for (kind, path) in standard_folders(app) {
        out.push(Place {
            id: standard_id(kind).to_owned(),
            kind: PlaceKind::Standard,
            name: String::new(),
            color: None,
            path: path.to_string_lossy().into_owned(),
            state: PlaceState::Available,
            standard: Some(kind),
            removable: false,
        });
    }
    out
}

/// Racines autorisées, canonisées : accès rapides disponibles, disques, dossiers standards.
fn roots(app: &AppHandle) -> Vec<PathBuf> {
    let list: Vec<PathBuf> = places(app)
        .into_iter()
        .filter(|p| p.state == PlaceState::Available)
        .map(|p| PathBuf::from(p.path))
        .collect();
    rules::canonical_roots(&list)
}

/// Chemin demandé par l'UI, vérifié sous une racine : (racine, chemin canonique).
fn allowed(app: &AppHandle, path: &str) -> Result<(PathBuf, PathBuf), BrowserError> {
    rules::check_inside(&roots(app), Path::new(path)).map_err(|error| {
        // Introuvable sous un accès rapide dont le disque est débranché : dit tel quel.
        let unplugged = places(app)
            .iter()
            .any(|p| p.state == PlaceState::Unplugged && Path::new(path).starts_with(&p.path));
        if error == BrowserError::NotFound && unplugged {
            BrowserError::Unplugged
        } else {
            error
        }
    })
}

fn snapshot(app: &AppHandle) -> BrowserSnapshot {
    BrowserSnapshot {
        places: places(app),
        config: lock(&app.state::<BrowserState>().config).clone(),
    }
}

/// Change les réglages, les enregistre, renvoie le nouvel état.
fn update(app: &AppHandle, change: impl FnOnce(&mut BrowserConfig)) -> BrowserSnapshot {
    let state = app.state::<BrowserState>();
    let config = {
        let mut config = lock(&state.config);
        change(&mut config);
        config.clone()
    };
    save(app, &config);
    snapshot(app)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

// --- Commandes : emplacements et réglages --------------------------------------------------

#[tauri::command]
#[specta::specta]
pub fn browser_state(app: AppHandle) -> BrowserSnapshot {
    snapshot(&app)
}

/// Ajoute un accès rapide (dossier choisi dans le dialog natif ou glissé depuis l'OS). Un
/// dossier déjà présent n'est pas ajouté deux fois.
#[tauri::command]
#[specta::specta]
pub fn browser_add_access(
    path: String,
    name: String,
    color: String,
    app: AppHandle,
) -> Result<BrowserSnapshot, BrowserError> {
    let resolved = rules::canonical(Path::new(&path))?;
    if !resolved.is_dir() {
        return Err(BrowserError::NotFound);
    }
    let volumes = lock(&app.state::<BrowserState>().volumes).clone();
    let volume = rules::volume_ref_for(&resolved, &volumes);
    let shown = resolved.to_string_lossy().into_owned();
    let name = match name.trim() {
        "" => resolved
            .file_name()
            .map_or_else(|| shown.clone(), |n| n.to_string_lossy().into_owned()),
        trimmed => trimmed.chars().take(80).collect(),
    };
    Ok(update(&app, |config| {
        if config.accesses.iter().any(|a| a.path == shown) {
            return;
        }
        config.accesses.push(QuickAccess {
            id: format!("qa{}", editor_core::ids::new_id().replace('-', "")),
            name,
            color: rules::valid_color(&color),
            path: shown,
            volume,
            added_ms: now_ms(),
        });
    }))
}

#[tauri::command]
#[specta::specta]
pub fn browser_update_access(
    id: String,
    name: String,
    color: String,
    app: AppHandle,
) -> BrowserSnapshot {
    update(&app, |config| {
        if let Some(access) = config.accesses.iter_mut().find(|a| a.id == id) {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                access.name = trimmed.chars().take(80).collect();
            }
            access.color = rules::valid_color(&color);
        }
    })
}

#[tauri::command]
#[specta::specta]
pub fn browser_remove_access(id: String, app: AppHandle) -> BrowserSnapshot {
    update(&app, |config| {
        config.accesses.retain(|a| a.id != id);
        config.views.remove(&id);
    })
}

/// Déplace un accès rapide dans la liste (ordre de la colonne de gauche).
#[tauri::command]
#[specta::specta]
pub fn browser_move_access(id: String, to: u32, app: AppHandle) -> BrowserSnapshot {
    update(&app, |config| {
        if let Some(from) = config.accesses.iter().position(|a| a.id == id) {
            let access = config.accesses.remove(from);
            let to = (to as usize).min(config.accesses.len());
            config.accesses.insert(to, access);
        }
    })
}

#[tauri::command]
#[specta::specta]
pub fn browser_set_view(place: String, view: BrowserView, app: AppHandle) {
    update(&app, |config| {
        let mut view = view;
        view.thumb_size = view.thumb_size.clamp(48, 320);
        view.label = view.label.filter(|l| rules::COLORS.contains(&l.as_str()));
        config.views.insert(place, view);
    });
}

#[tauri::command]
#[specta::specta]
pub fn browser_set_favorite(paths: Vec<String>, favorite: bool, app: AppHandle) -> BrowserSnapshot {
    update(&app, |config| {
        config.favorites.retain(|p| !paths.contains(p));
        if favorite {
            config.favorites.extend(paths);
        }
    })
}

/// Pose (ou retire, `None`) une étiquette de couleur sur des fichiers.
#[tauri::command]
#[specta::specta]
pub fn browser_set_label(
    paths: Vec<String>,
    label: Option<String>,
    app: AppHandle,
) -> BrowserSnapshot {
    update(&app, |config| {
        for path in paths {
            match &label {
                Some(color) if rules::COLORS.contains(&color.as_str()) => {
                    config.labels.insert(path, color.clone());
                }
                _ => {
                    config.labels.remove(&path);
                }
            }
        }
    })
}

#[tauri::command]
#[specta::specta]
pub fn browser_set_preview_volume(percent: u32, app: AppHandle) {
    let percent = percent.min(100);
    app.state::<BrowserState>().preview.set_volume(percent);
    update(&app, |config| config.preview_volume = percent);
}

// --- Commandes : parcourir -----------------------------------------------------------------

/// Une page du contenu d'un dossier, avec son fil d'Ariane.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct DirListing {
    /// Chemin canonique du dossier (celui des entrées).
    pub dir: String,
    pub crumbs: Vec<Crumb>,
    pub page: DirPage,
}

/// Contenu d'un dossier, par pages : `offset = 0` relit le dossier, les pages suivantes
/// servent le même listage. Lu hors du thread principal.
#[tauri::command]
#[specta::specta]
pub async fn browser_list(
    path: String,
    offset: u32,
    limit: u32,
    app: AppHandle,
) -> Result<DirListing, BrowserError> {
    let (root, dir) = allowed(&app, &path)?;
    if !dir.is_dir() {
        return Err(BrowserError::NotFound);
    }
    let state = app.state::<BrowserState>();
    let cached = if offset == 0 {
        None
    } else {
        lock(&state.listings).get(&dir).cloned()
    };
    let entries = match cached {
        Some(entries) => entries,
        None => {
            let (read_dir, read_root) = (dir.clone(), root.clone());
            let entries = tauri::async_runtime::spawn_blocking(move || {
                rules::list_dir(&read_dir, &read_root)
            })
            .await
            .map_err(|e| BrowserError::Io {
                message: e.to_string(),
            })??;
            let entries = Arc::new(entries);
            let mut listings = lock(&state.listings);
            if listings.len() >= LISTINGS_KEPT {
                listings.clear();
            }
            listings.insert(dir.clone(), Arc::clone(&entries));
            entries
        }
    };
    Ok(DirListing {
        dir: dir.to_string_lossy().into_owned(),
        crumbs: rules::crumbs(&root, &dir),
        page: rules::page(&entries, offset as usize, limit.clamp(1, 2000) as usize),
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct SearchResult {
    pub entries: Vec<DirEntry>,
    /// Plus de résultats que la limite : la liste est coupée.
    pub truncated: bool,
}

/// Recherche par nom dans un dossier ET ses sous-dossiers. Une nouvelle recherche arrête la
/// précédente.
#[tauri::command]
#[specta::specta]
pub async fn browser_search(
    path: String,
    query: String,
    limit: u32,
    app: AppHandle,
) -> Result<SearchResult, BrowserError> {
    let (_, dir) = allowed(&app, &path)?;
    let turn = app
        .state::<BrowserState>()
        .search_turn
        .fetch_add(1, Ordering::AcqRel)
        + 1;
    let app_for_thread = app.clone();
    let (entries, truncated) = tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_thread.state::<BrowserState>();
        let cancelled = || state.search_turn.load(Ordering::Acquire) != turn;
        rules::search(&dir, &query, limit.clamp(1, 5000) as usize, &cancelled)
    })
    .await
    .map_err(|e| BrowserError::Io {
        message: e.to_string(),
    })?;
    Ok(SearchResult { entries, truncated })
}

/// Métadonnées de fichiers (durée, format, fréquence, canaux, résolution), en tâche de fond.
/// Les chemins hors des racines sont ignorés.
#[tauri::command]
#[specta::specta]
pub async fn browser_info(paths: Vec<String>, app: AppHandle) -> Vec<meta::FileInfo> {
    let checked: Vec<(String, PathBuf)> = {
        let roots = roots(&app);
        paths
            .into_iter()
            .filter_map(|p| {
                let (_, resolved) = rules::check_inside(&roots, Path::new(&p)).ok()?;
                Some((p, resolved))
            })
            .collect()
    };
    let app_for_thread = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_thread.state::<BrowserState>();
        checked
            .into_iter()
            .filter_map(|(asked, resolved)| {
                let mut info = state.meta.info(&resolved)?;
                // L'UI retrouve le fichier sous le chemin qu'elle a demandé.
                info.path = asked;
                Some(info)
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// Forme d'onde réduite (niveaux 0 à 255), `None` sans son.
#[tauri::command]
#[specta::specta]
pub async fn browser_waveform(
    path: String,
    app: AppHandle,
) -> Result<Option<Vec<u8>>, BrowserError> {
    let (_, resolved) = allowed(&app, &path)?;
    let cache_dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| BrowserError::Io {
            message: e.to_string(),
        })?
        .join("browser");
    let app_for_thread = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        app_for_thread
            .state::<BrowserState>()
            .meta
            .waveform(&resolved, &cache_dir)
    })
    .await
    .map_err(|e| BrowserError::Io {
        message: e.to_string(),
    })
}

/// Vignette d'une image ou d'une vidéo à `time_ms` (scrub au survol), sans import. Partage le
/// cache et le tour de décodage des vignettes du panneau Médias.
#[tauri::command]
#[specta::specta]
pub async fn browser_thumbnail(
    path: String,
    time_ms: u32,
    height: u32,
    app: AppHandle,
) -> Result<Option<Thumbnail>, BrowserError> {
    let (_, resolved) = allowed(&app, &path)?;
    let height = height.clamp(16, 256);
    // Une vignette par dixième de seconde : les survols voisins partagent le cache.
    let time_ms = time_ms / 100 * 100;
    let Some(key) = meta::key_of(&resolved) else {
        return Ok(None);
    };
    let cache_key = format!(
        "file:{}:{}:{}:{time_ms}:{height}",
        key.0.display(),
        key.1,
        key.2
    );
    if let Some(found) = app.state::<ThumbnailCache>().get(&cache_key) {
        return Ok(Some(found));
    }
    let app_for_thread = app.clone();
    let image = tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_thread.state::<BrowserState>();
        let info = state.meta.info(&resolved)?;
        let is_still = match info.kind {
            rules::FileKind::Image => true,
            rules::FileKind::Video => false,
            _ => return None,
        };
        if !info.readable {
            return None;
        }
        let cache = app_for_thread.state::<ThumbnailCache>();
        let _turn = crate::library::lock(&cache.decode);
        editor_media::thumbnail(
            &resolved,
            meta::ms_to_flicks(u64::from(time_ms)),
            height,
            is_still,
        )
        .ok()
    })
    .await
    .map_err(|e| BrowserError::Io {
        message: e.to_string(),
    })?;
    let Some(image) = image else {
        return Ok(None);
    };
    let thumb = Thumbnail {
        width: image.width,
        height: image.height,
        rgba_base64: base64(&image.data),
    };
    app.state::<ThumbnailCache>().put(cache_key, thumb.clone());
    Ok(Some(thumb))
}

// --- Commandes : préécoute et Finder -------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub fn browser_preview_play(
    path: String,
    from_ms: u32,
    app: AppHandle,
) -> Result<(), BrowserError> {
    let (_, resolved) = allowed(&app, &path)?;
    app.state::<BrowserState>()
        .preview
        .play(resolved, u64::from(from_ms));
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn browser_preview_stop(app: AppHandle) {
    app.state::<BrowserState>().preview.stop();
}

#[tauri::command]
#[specta::specta]
pub fn browser_preview_status(app: AppHandle) -> preview::PreviewStatus {
    app.state::<BrowserState>().preview.status()
}

/// « Afficher dans le Finder / l'Explorateur » : le fichier sélectionné dans son dossier.
#[tauri::command]
#[specta::specta]
pub fn browser_reveal(path: String, app: AppHandle) -> Result<(), BrowserError> {
    let (_, file) = allowed(&app, &path)?;
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", file.display()))
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
            .arg("-R")
            .arg(&file)
            .spawn()
    } else {
        let dir = if file.is_dir() {
            file.clone()
        } else {
            file.parent().map(PathBuf::from).unwrap_or_default()
        };
        std::process::Command::new("xdg-open").arg(dir).spawn()
    };
    result.map(|_| ()).map_err(BrowserError::from)
}
