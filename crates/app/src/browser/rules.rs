//! Règles pures du panneau Fichiers (0.3, accès rapides) : réglages enregistrés, racines
//! autorisées, listage d'un dossier, pages, recherche, volumes. Sans Tauri : testé ici.
//!
//! Sécurité : on ne liste QUE sous une racine autorisée (accès rapide choisi par
//! l'utilisateur, volume détecté, dossier standard). Tout chemin demandé est canonisé (liens
//! symboliques résolus) puis comparé aux racines canonisées : un lien qui sort de la racine
//! est refusé, comme un `..`. Les chemins réseau (`\\serveur`, URL) sont refusés avant tout
//! accès au disque, comme pour FFmpeg (`is_remote_path`).

use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Version du fichier `browser.json`.
pub const CONFIG_VERSION: u32 = 1;

/// Couleurs proposées pour un accès rapide ou une étiquette (tokens de l'UI).
pub const COLORS: [&str; 8] = [
    "red", "orange", "yellow", "green", "teal", "blue", "purple", "gray",
];

/// Profondeur maximale de la recherche dans les sous-dossiers.
const SEARCH_DEPTH: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Video,
    Audio,
    Image,
    Other,
}

const VIDEO: [&str; 22] = [
    "mp4", "mov", "m4v", "mkv", "webm", "mts", "m2ts", "ts", "mpg", "mpeg", "m2v", "vob", "mxf",
    "dv", "avi", "wmv", "asf", "flv", "3gp", "3g2", "ogv", "mod",
];
const AUDIO: [&str; 16] = [
    "wav", "mp3", "m4a", "aac", "flac", "aif", "aiff", "caf", "ogg", "oga", "opus", "wma", "ac3",
    "eac3", "w64", "bwf",
];
// `svg`, `svgz` (0.6-D) : lus par resvg, pas par FFmpeg (`editor_media::vector`).
const IMAGE: [&str; 10] = [
    "png", "jpg", "jpeg", "bmp", "tif", "tiff", "webp", "heic", "svg", "svgz",
];

/// Genre d'un fichier d'après son extension (sans l'ouvrir).
pub fn kind_of(path: &Path) -> FileKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let ext = ext.as_str();
    if VIDEO.contains(&ext) {
        FileKind::Video
    } else if AUDIO.contains(&ext) {
        FileKind::Audio
    } else if IMAGE.contains(&ext) {
        FileKind::Image
    } else {
        FileKind::Other
    }
}

/// Erreurs renvoyées à l'UI (traduites par leur `code`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum BrowserError {
    /// Hors des racines autorisées (ou lien symbolique qui en sort).
    Outside,
    /// Chemin réseau ou URL : jamais ouvert.
    Remote,
    NotFound,
    PermissionDenied,
    /// Le disque de l'accès rapide n'est pas branché.
    Unplugged,
    Io {
        message: String,
    },
}

impl From<std::io::Error> for BrowserError {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound => BrowserError::NotFound,
            std::io::ErrorKind::PermissionDenied => BrowserError::PermissionDenied,
            _ => BrowserError::Io {
                message: e.to_string(),
            },
        }
    }
}

// --- Réglages enregistrés (`browser.json`) -----------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    Name,
    Kind,
    Duration,
    Size,
    Modified,
    Added,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ViewLayout {
    List,
    Grid,
}

/// Tri, filtres et vue d'un emplacement, mémorisés par emplacement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct BrowserView {
    pub sort: SortKey,
    pub descending: bool,
    pub layout: ViewLayout,
    /// Hauteur des vignettes de la grille, en pixels CSS.
    pub thumb_size: u32,
    /// Genres montrés ; vide = tous.
    pub kinds: Vec<FileKind>,
    /// Durée maximale en millisecondes (« moins de 2 s » pour les bruitages).
    pub max_duration_ms: Option<u32>,
    pub favorites_only: bool,
    /// Étiquette de couleur filtrée.
    pub label: Option<String>,
    /// La recherche inclut les sous-dossiers.
    pub recursive: bool,
}

impl Default for BrowserView {
    fn default() -> Self {
        BrowserView {
            sort: SortKey::Name,
            descending: false,
            layout: ViewLayout::List,
            thumb_size: 96,
            kinds: Vec::new(),
            max_duration_ms: None,
            favorites_only: false,
            label: None,
            recursive: false,
        }
    }
}

/// Un accès rapide sur un disque amovible : retrouvé par l'identifiant du volume, même si la
/// lettre de lecteur ou le point de montage a changé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct VolumeRef {
    pub id: String,
    /// Chemin dans le volume, segments séparés par `/`.
    pub relative: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct QuickAccess {
    pub id: String,
    pub name: String,
    pub color: String,
    /// Dernier chemin connu.
    pub path: String,
    #[serde(default)]
    pub volume: Option<VolumeRef>,
    /// Date d'ajout (ms depuis 1970).
    #[serde(default)]
    pub added_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct BrowserConfig {
    pub version: u32,
    pub accesses: Vec<QuickAccess>,
    /// Vue par emplacement (id d'accès rapide, de volume ou de dossier standard).
    pub views: BTreeMap<String, BrowserView>,
    /// Fichiers favoris (chemins).
    pub favorites: Vec<String>,
    /// Étiquette de couleur par fichier (chemin → couleur).
    pub labels: BTreeMap<String, String>,
    /// Volume de la préécoute, en pourcentage (séparé de celui de la lecture).
    pub preview_volume: u32,
}

impl Default for BrowserConfig {
    fn default() -> Self {
        BrowserConfig {
            version: CONFIG_VERSION,
            accesses: Vec::new(),
            views: BTreeMap::new(),
            favorites: Vec::new(),
            labels: BTreeMap::new(),
            preview_volume: 80,
        }
    }
}

/// Lit `browser.json`. Un fichier illisible ou abîmé redonne des réglages vides, sans erreur :
/// l'utilisateur perd ses accès rapides mais l'app démarre.
pub fn parse_config(text: &str) -> BrowserConfig {
    let mut config: BrowserConfig = serde_json::from_str(text).unwrap_or_default();
    config.version = CONFIG_VERSION;
    config.preview_volume = config.preview_volume.min(100);
    config
        .accesses
        .retain(|a| !a.id.is_empty() && !a.path.is_empty());
    for access in &mut config.accesses {
        access.color = valid_color(&access.color);
    }
    config
        .labels
        .retain(|_, color| COLORS.contains(&color.as_str()));
    config
}

pub fn valid_color(color: &str) -> String {
    if COLORS.contains(&color) {
        color.to_owned()
    } else {
        "gray".to_owned()
    }
}

// --- Volumes -------------------------------------------------------------------------------

/// Un disque externe ou une clé USB monté.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Volume {
    /// Identifiant stable (UUID du volume, numéro de série…), indépendant du point de montage.
    pub id: String,
    pub name: String,
    pub mount: String,
    pub removable: bool,
}

/// Identifiant stable d'un volume : l'UUID ou le numéro de série quand le système le donne,
/// sinon nom + système de fichiers + taille (stables d'un branchement à l'autre). Jamais le
/// point de montage, qui change (« SANS TITRE 1 », lettre E: puis F:).
pub fn volume_id(serial: Option<&str>, name: &str, file_system: &str, total_bytes: u64) -> String {
    match serial.map(str::trim).filter(|s| !s.is_empty()) {
        Some(serial) => format!("vol:{}", serial.to_ascii_lowercase()),
        None => format!("vol:{name}:{file_system}:{total_bytes}"),
    }
}

/// Le volume qui contient `path` (le plus long point de montage), avec le chemin relatif.
pub fn volume_ref_for(path: &Path, volumes: &[Volume]) -> Option<VolumeRef> {
    volumes
        .iter()
        .filter_map(|v| {
            let rest = path.strip_prefix(&v.mount).ok()?;
            Some((v, rest))
        })
        .max_by_key(|(v, _)| v.mount.len())
        .map(|(v, rest)| VolumeRef {
            id: v.id.clone(),
            relative: rest
                .components()
                .filter_map(|c| match c {
                    Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("/"),
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PlaceState {
    Available,
    /// Le disque de l'accès rapide n'est pas branché (grisé « Débranché »).
    Unplugged,
    /// Le dossier n'existe plus.
    Missing,
}

/// Chemin actuel d'un accès rapide, et son état. Un accès sur un disque amovible suit son
/// volume (reconnu par son identifiant) ; volume absent = débranché.
pub fn resolve_access(access: &QuickAccess, volumes: &[Volume]) -> (PathBuf, PlaceState) {
    if let Some(volume_ref) = &access.volume {
        let Some(volume) = volumes.iter().find(|v| v.id == volume_ref.id) else {
            return (PathBuf::from(&access.path), PlaceState::Unplugged);
        };
        let mut path = PathBuf::from(&volume.mount);
        for segment in volume_ref.relative.split('/').filter(|s| !s.is_empty()) {
            path.push(segment);
        }
        let state = if path.is_dir() {
            PlaceState::Available
        } else {
            PlaceState::Missing
        };
        return (path, state);
    }
    let path = PathBuf::from(&access.path);
    let state = if path.is_dir() {
        PlaceState::Available
    } else {
        PlaceState::Missing
    };
    (path, state)
}

// --- Racines et chemins --------------------------------------------------------------------

/// Canonise un chemin et retire le préfixe `\\?\` d'un disque local Windows, pour comparer
/// des chemins de même forme. Refuse un chemin réseau avant tout accès au disque.
pub fn canonical(path: &Path) -> Result<PathBuf, BrowserError> {
    if editor_media::is_remote_path(path) {
        return Err(BrowserError::Remote);
    }
    let resolved = std::fs::canonicalize(path)?;
    // Un lecteur réseau monté (Z:) se résout en `\\?\UNC\serveur\…` : refusé ici.
    if editor_media::is_remote_path(&resolved) {
        return Err(BrowserError::Remote);
    }
    Ok(strip_verbatim(resolved))
}

fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

/// Vérifie que `requested` est sous une des racines (déjà canonisées) et renvoie la racine
/// qui le contient et son chemin canonique.
pub fn check_inside(
    roots: &[PathBuf],
    requested: &Path,
) -> Result<(PathBuf, PathBuf), BrowserError> {
    let resolved = canonical(requested)?;
    roots
        .iter()
        .filter(|root| resolved.starts_with(root))
        .max_by_key(|root| root.as_os_str().len())
        .map(|root| (root.clone(), resolved.clone()))
        .ok_or(BrowserError::Outside)
}

/// Racines canonisées ; celles qui n'existent pas (disque retiré) sont ignorées.
pub fn canonical_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    roots.iter().filter_map(|r| canonical(r).ok()).collect()
}

// --- Listage -------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub kind: FileKind,
    pub size: u64,
    /// Date de modification, ms depuis 1970 (0 si inconnue).
    pub modified_ms: i64,
    /// Date d'arrivée dans le dossier : date de création du fichier (sa copie, son
    /// téléchargement), sinon sa date de modification.
    pub added_ms: i64,
}

fn millis(time: std::io::Result<std::time::SystemTime>) -> Option<i64> {
    let since = time.ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(since.as_millis() as i64)
}

fn entry_from(name: String, path: &Path, metadata: &std::fs::Metadata) -> DirEntry {
    let is_dir = metadata.is_dir();
    let modified_ms = millis(metadata.modified()).unwrap_or(0);
    DirEntry {
        kind: if is_dir {
            FileKind::Other
        } else {
            kind_of(path)
        },
        name,
        path: path.to_string_lossy().into_owned(),
        is_dir,
        size: if is_dir { 0 } else { metadata.len() },
        modified_ms,
        added_ms: millis(metadata.created()).unwrap_or(modified_ms),
    }
}

/// Contenu d'un dossier sous `root` (canonique). Les fichiers cachés (`.`) sont omis ; un lien
/// symbolique n'est gardé que s'il pointe DANS la racine (on n'en suit aucun vers l'extérieur).
pub fn list_dir(dir: &Path, root: &Path) -> Result<Vec<DirEntry>, BrowserError> {
    let mut entries = Vec::new();
    for item in std::fs::read_dir(dir)? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(link_meta) = item.path().symlink_metadata() else {
            continue;
        };
        let metadata = if link_meta.file_type().is_symlink() {
            match canonical(&item.path()) {
                Ok(target) if target.starts_with(root) => match target.metadata() {
                    Ok(m) => m,
                    Err(_) => continue,
                },
                // Lien cassé ou qui sort de la racine : invisible.
                _ => continue,
            }
        } else {
            link_meta
        };
        entries.push(entry_from(name, &dir.join(item.file_name()), &metadata));
    }
    Ok(entries)
}

/// Une page d'un listage.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct DirPage {
    pub entries: Vec<DirEntry>,
    pub total: u32,
    /// Dernière page.
    pub done: bool,
}

pub fn page(entries: &[DirEntry], offset: usize, limit: usize) -> DirPage {
    let start = offset.min(entries.len());
    let end = start.saturating_add(limit.max(1)).min(entries.len());
    DirPage {
        entries: entries[start..end].to_vec(),
        total: entries.len() as u32,
        done: end >= entries.len(),
    }
}

/// Recherche par nom (sans casse) sous `dir`, sous-dossiers compris, sans suivre aucun lien
/// symbolique. Au plus `limit` résultats ; `true` si la liste est tronquée.
pub fn search(
    dir: &Path,
    query: &str,
    limit: usize,
    cancelled: &dyn Fn() -> bool,
) -> (Vec<DirEntry>, bool) {
    let needle = query.trim().to_lowercase();
    let mut found = Vec::new();
    if needle.is_empty() {
        return (found, false);
    }
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((current, depth)) = stack.pop() {
        if cancelled() {
            break;
        }
        let Ok(items) = std::fs::read_dir(&current) else {
            continue;
        };
        for item in items.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(meta) = item.path().symlink_metadata() else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() && depth < SEARCH_DEPTH {
                stack.push((item.path(), depth + 1));
            }
            if name.to_lowercase().contains(&needle) {
                if found.len() >= limit {
                    return (found, true);
                }
                found.push(entry_from(name, &item.path(), &meta));
            }
        }
    }
    (found, false)
}

/// Un segment du fil d'Ariane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Crumb {
    pub name: String,
    pub path: String,
}

/// Fil d'Ariane de `dir` depuis la racine `root` (même forme de chemin que `dir`). Le premier
/// segment est la racine elle-même, nommée par l'UI.
pub fn crumbs(root: &Path, dir: &Path) -> Vec<Crumb> {
    let mut out = vec![Crumb {
        name: String::new(),
        path: root.to_string_lossy().into_owned(),
    }];
    let Ok(rest) = dir.strip_prefix(root) else {
        return out;
    };
    let mut current = root.to_path_buf();
    for component in rest.components() {
        if let Component::Normal(segment) = component {
            current.push(segment);
            out.push(Crumb {
                name: segment.to_string_lossy().into_owned(),
                path: current.to_string_lossy().into_owned(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::fs;

    /// Dossier de test neuf, canonisé (`/tmp` est un lien vers `/private/tmp` sous macOS).
    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("bobine-browser-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        canonical(&dir).unwrap()
    }

    fn entry(name: &str) -> DirEntry {
        DirEntry {
            name: name.into(),
            path: name.into(),
            is_dir: false,
            kind: FileKind::Audio,
            size: 1,
            modified_ms: 0,
            added_ms: 0,
        }
    }

    #[test]
    fn file_kinds_come_from_the_extension_whatever_its_case() {
        assert_eq!(kind_of(Path::new("a/Boom.WAV")), FileKind::Audio);
        assert_eq!(kind_of(Path::new("clip.MTS")), FileKind::Video);
        assert_eq!(kind_of(Path::new("photo.JPG")), FileKind::Image);
        assert_eq!(kind_of(Path::new("notes.txt")), FileKind::Other);
        assert_eq!(kind_of(Path::new("sans-extension")), FileKind::Other);
    }

    #[test]
    fn a_big_folder_is_listed_page_by_page_until_the_last_one() {
        let all: Vec<DirEntry> = (0..250).map(|i| entry(&format!("f{i}"))).collect();
        let first = page(&all, 0, 100);
        assert_eq!(first.entries.len(), 100);
        assert_eq!(first.total, 250);
        assert!(!first.done);
        let last = page(&all, 200, 100);
        assert_eq!(last.entries.len(), 50);
        assert_eq!(last.entries[0].name, "f200");
        assert!(last.done);
        // Au-delà de la fin : page vide, terminée, sans panique.
        let beyond = page(&all, 999, 100);
        assert!(beyond.entries.is_empty() && beyond.done);
    }

    #[test]
    fn a_path_outside_the_allowed_roots_is_refused() {
        let root = temp("root");
        let other = temp("other");
        fs::create_dir_all(root.join("sfx")).unwrap();
        let roots = vec![root.clone()];
        let (found_root, resolved) = check_inside(&roots, &root.join("sfx")).unwrap();
        assert_eq!(found_root, root);
        assert_eq!(resolved, root.join("sfx"));
        assert_eq!(check_inside(&roots, &other), Err(BrowserError::Outside));
        // `..` ne fait pas sortir de la racine.
        assert_eq!(
            check_inside(&roots, &root.join("sfx/../../")),
            Err(BrowserError::Outside)
        );
    }

    #[test]
    fn network_paths_are_refused_before_touching_the_disk() {
        let roots = vec![PathBuf::from("/")];
        for path in [
            r"\\serveur\partage\son.wav",
            "//serveur/partage",
            "smb://nas/sfx",
        ] {
            assert_eq!(
                check_inside(&roots, Path::new(path)),
                Err(BrowserError::Remote)
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_leaving_the_root_is_neither_listed_nor_openable() {
        let root = temp("links");
        let outside = temp("links-outside");
        fs::write(outside.join("secret.wav"), b"x").unwrap();
        fs::write(root.join("boom.wav"), b"x").unwrap();
        fs::create_dir_all(root.join("inner")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("escape")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.wav"), root.join("secret.wav")).unwrap();
        std::os::unix::fs::symlink(root.join("inner"), root.join("inside-link")).unwrap();

        let names: Vec<String> = list_dir(&root, &root)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert!(names.contains(&"boom.wav".to_owned()));
        assert!(
            names.contains(&"inside-link".to_owned()),
            "un lien vers l'intérieur reste"
        );
        assert!(!names.contains(&"escape".to_owned()));
        assert!(!names.contains(&"secret.wav".to_owned()));

        let roots = vec![root.clone()];
        assert_eq!(
            check_inside(&roots, &root.join("escape")),
            Err(BrowserError::Outside)
        );
        assert_eq!(
            check_inside(&roots, &root.join("secret.wav")),
            Err(BrowserError::Outside)
        );
        // La recherche ne suit aucun lien.
        let (found, _) = search(&root, "secret", 10, &|| false);
        assert!(found.is_empty());
    }

    #[test]
    fn listing_hides_dot_files_and_tells_folders_from_files() {
        let root = temp("list");
        fs::write(root.join(".DS_Store"), b"x").unwrap();
        fs::write(root.join("boom.wav"), b"12345").unwrap();
        fs::create_dir_all(root.join("Pas")).unwrap();
        let mut entries = list_dir(&root, &root).unwrap();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir && entries[0].name == "Pas");
        assert_eq!(entries[1].size, 5);
        assert_eq!(entries[1].kind, FileKind::Audio);
        assert!(entries[1].modified_ms > 0);
    }

    #[test]
    fn search_looks_into_subfolders_and_stops_at_the_limit() {
        let root = temp("search");
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/b/Whoosh 1.wav"), b"x").unwrap();
        fs::write(root.join("a/whoosh 2.wav"), b"x").unwrap();
        fs::write(root.join("boom.wav"), b"x").unwrap();
        let (found, truncated) = search(&root, "WHOOSH", 10, &|| false);
        assert_eq!(found.len(), 2);
        assert!(!truncated);
        let (found, truncated) = search(&root, "whoosh", 1, &|| false);
        assert_eq!(found.len(), 1);
        assert!(truncated);
    }

    #[test]
    fn settings_survive_a_round_trip_through_the_file() {
        let mut config = BrowserConfig::default();
        config.accesses.push(QuickAccess {
            id: "qa1".into(),
            name: "Bruitages".into(),
            color: "teal".into(),
            path: "/Volumes/SFX/Bruitages".into(),
            volume: Some(VolumeRef {
                id: "vol:abc".into(),
                relative: "Bruitages".into(),
            }),
            added_ms: 42,
        });
        config.views.insert(
            "qa1".into(),
            BrowserView {
                sort: SortKey::Duration,
                descending: true,
                layout: ViewLayout::Grid,
                thumb_size: 140,
                kinds: vec![FileKind::Audio],
                max_duration_ms: Some(2000),
                favorites_only: true,
                label: Some("red".into()),
                recursive: true,
            },
        );
        config
            .favorites
            .push("/Volumes/SFX/Bruitages/boom.wav".into());
        config
            .labels
            .insert("/Volumes/SFX/Bruitages/boom.wav".into(), "red".into());
        config.preview_volume = 55;
        let text = serde_json::to_string(&config).unwrap();
        assert_eq!(parse_config(&text), config);
    }

    #[test]
    fn a_damaged_settings_file_gives_empty_settings_without_failing() {
        assert_eq!(parse_config("{ pas du json"), BrowserConfig::default());
        let partial =
            parse_config(r#"{"accesses":[{"id":"a","name":"X","color":"fuchsia","path":"/x"}]}"#);
        assert_eq!(partial.accesses.len(), 1);
        assert_eq!(partial.accesses[0].color, "gray");
        assert_eq!(partial.views.len(), 0);
        assert_eq!(partial.preview_volume, 80);
    }

    #[test]
    fn a_volume_id_does_not_depend_on_where_it_is_mounted() {
        let a = volume_id(Some("ABCD-1234"), "SFX", "exfat", 64);
        assert_eq!(a, "vol:abcd-1234");
        let b = volume_id(None, "SFX", "exfat", 64_000);
        assert_eq!(b, volume_id(None, "SFX", "exfat", 64_000));
        assert!(!b.contains("/Volumes") && !b.contains("E:"));
    }

    #[test]
    fn a_quick_access_on_a_drive_follows_it_to_a_new_mount_point() {
        let mount_a = temp("mount-a");
        let mount_b = temp("mount-b");
        fs::create_dir_all(mount_a.join("Sons/SFX")).unwrap();
        fs::create_dir_all(mount_b.join("Sons/SFX")).unwrap();
        let volume = |mount: &Path| Volume {
            id: "vol:abcd-1234".into(),
            name: "SFX".into(),
            mount: mount.to_string_lossy().into_owned(),
            removable: true,
        };
        let volume_ref = volume_ref_for(&mount_a.join("Sons/SFX"), &[volume(&mount_a)]).unwrap();
        assert_eq!(volume_ref.relative, "Sons/SFX");
        let access = QuickAccess {
            id: "qa".into(),
            name: "SFX".into(),
            color: "red".into(),
            path: mount_a.join("Sons/SFX").to_string_lossy().into_owned(),
            volume: Some(volume_ref),
            added_ms: 0,
        };
        // Rebranché ailleurs (autre lettre, autre point de montage) : retrouvé.
        let (path, state) = resolve_access(&access, &[volume(&mount_b)]);
        assert_eq!(path, mount_b.join("Sons/SFX"));
        assert_eq!(state, PlaceState::Available);
        // Débranché : grisé, chemin connu gardé.
        let (path, state) = resolve_access(&access, &[]);
        assert_eq!(state, PlaceState::Unplugged);
        assert_eq!(path, mount_a.join("Sons/SFX"));
    }

    #[test]
    fn a_deleted_folder_is_reported_missing() {
        let root = temp("missing");
        let access = QuickAccess {
            id: "qa".into(),
            name: "X".into(),
            color: "red".into(),
            path: root.join("parti").to_string_lossy().into_owned(),
            volume: None,
            added_ms: 0,
        };
        assert_eq!(resolve_access(&access, &[]).1, PlaceState::Missing);
    }

    #[test]
    fn crumbs_start_at_the_root_and_follow_each_folder() {
        let root = Path::new("/Volumes/SFX");
        let list = crumbs(root, Path::new("/Volumes/SFX/Sons/Portes"));
        let names: Vec<&str> = list.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["", "Sons", "Portes"]);
        assert_eq!(list[2].path, "/Volumes/SFX/Sons/Portes");
    }
}
