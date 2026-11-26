//! Import d'un dossier (0.3) : les médias d'un dossier et de ses sous-dossiers, trouvés d'après
//! leur extension (`browser::rules::kind_of`, la même détection que le panneau Fichiers).
//! Sans Tauri : testé ici.
//!
//! Le dossier vient de l'utilisateur (dialogue, dépôt du Finder ou du panneau Fichiers), mais
//! son contenu est traité comme hostile : fichiers cachés et paquets (`.app`, bibliothèques
//! Photos ou Final Cut…) ignorés, aucun lien symbolique vers un dossier suivi (pas de boucle),
//! un lien vers un fichier gardé seulement s'il pointe DANS le dossier choisi. Profondeur et
//! nombre de fichiers bornés : au-delà, les médias sont comptés comme ignorés.

use crate::browser::rules::{FileKind, canonical, kind_of};
use serde::Serialize;
use specta::Type;
use std::path::{Path, PathBuf};

/// Sous-dossiers parcourus au plus sous le dossier choisi.
pub const MAX_DEPTH: usize = 8;
/// Médias gardés au plus pour un import.
pub const MAX_FILES: usize = 500;
/// Entrées lues au plus (un disque entier déposé par erreur ne bloque pas l'app).
const MAX_VISITED: usize = 50_000;

/// Dossiers qui sont des « paquets » sous macOS (ouverts comme un fichier par le Finder) ou des
/// bibliothèques d'autres logiciels : leur contenu n'est pas à importer média par média.
const PACKAGES: [&str; 22] = [
    "app",
    "bundle",
    "framework",
    "plugin",
    "kext",
    "pkg",
    "photoslibrary",
    "photolibrary",
    "aplibrary",
    "migratedphotolibrary",
    "fcpbundle",
    "fcpproject",
    "imovielibrary",
    "theater",
    "tvlibrary",
    "musiclibrary",
    "logicx",
    "band",
    "rtfd",
    "lrdata",
    "xcodeproj",
    "motn",
];

/// Résultat d'un parcours : fichiers médias (dossier par dossier, noms triés) et médias
/// laissés de côté par les limites.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Type)]
pub struct MediaScan {
    pub files: Vec<String>,
    /// Médias trouvés au-delà de `MAX_FILES` (non importés).
    pub ignored: u32,
    /// Des sous-dossiers plus profonds que `MAX_DEPTH`, ou trop d'entrées, n'ont pas été lus.
    pub incomplete: bool,
    /// Dossiers reçus (les fichiers passés tels quels n'en sont pas).
    pub folders: u32,
}

fn is_package(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| PACKAGES.contains(&ext.to_ascii_lowercase().as_str()))
}

fn is_media(path: &Path) -> bool {
    kind_of(path) != FileKind::Other
}

/// Développe une liste de chemins déposés ou choisis : un fichier reste tel quel (l'import dira
/// s'il est illisible, une police garde son chemin), un dossier est remplacé par ses médias.
pub fn expand(paths: &[String]) -> MediaScan {
    let mut scan = MediaScan::default();
    let mut visited = 0usize;
    for path in paths {
        let as_path = Path::new(path);
        // `metadata` suit un lien choisi par l'utilisateur lui-même (alias déposé).
        if !as_path.metadata().is_ok_and(|m| m.is_dir()) {
            if scan.files.len() < MAX_FILES {
                scan.files.push(path.clone());
            } else {
                scan.ignored += 1;
            }
            continue;
        }
        scan.folders += 1;
        // Dossier réseau (`\\serveur`) ou illisible : rien.
        let Ok(root) = canonical(as_path) else {
            continue;
        };
        walk(&root, &root, 0, &mut scan, &mut visited);
    }
    scan
}

fn walk(dir: &Path, root: &Path, depth: usize, scan: &mut MediaScan, visited: &mut usize) {
    let Ok(items) = std::fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<(String, PathBuf)> = items
        .flatten()
        .map(|item| (item.file_name().to_string_lossy().into_owned(), item.path()))
        .filter(|(name, _)| !name.starts_with('.'))
        .collect();
    // Ordre stable et lisible : les médias se posent dans cet ordre sur la timeline.
    names.sort_by_key(|(name, _)| name.to_lowercase());
    let mut subfolders = Vec::new();
    for (name, path) in names {
        *visited += 1;
        if *visited > MAX_VISITED {
            scan.incomplete = true;
            return;
        }
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        if meta.is_dir() {
            if is_package(&name) {
                continue;
            }
            if depth < MAX_DEPTH {
                subfolders.push(path);
            } else {
                scan.incomplete = true;
            }
            continue;
        }
        if meta.file_type().is_symlink() {
            // Lien vers un fichier du même dossier : gardé ; vers un dossier ou l'extérieur : non.
            let inside =
                canonical(&path).is_ok_and(|target| target.starts_with(root) && target.is_file());
            if !inside {
                continue;
            }
        }
        if !is_media(&path) {
            continue;
        }
        if scan.files.len() < MAX_FILES {
            scan.files.push(path.to_string_lossy().into_owned());
        } else {
            scan.ignored += 1;
        }
    }
    // Les fichiers d'un dossier d'abord, puis ses sous-dossiers.
    for sub in subfolders {
        walk(&sub, root, depth + 1, scan, visited);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::fs;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bobine-folder-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        canonical(&dir).unwrap()
    }

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    fn names(scan: &MediaScan, root: &Path) -> Vec<String> {
        scan.files
            .iter()
            .map(|f| {
                Path::new(f)
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    }

    #[test]
    fn a_folder_gives_its_media_then_those_of_its_subfolders_in_name_order() {
        let root = temp("order");
        touch(&root.join("b.mp4"));
        touch(&root.join("A.wav"));
        touch(&root.join("notes.txt"));
        touch(&root.join("Jour 1/plan.mov"));
        touch(&root.join("Jour 1/Sons/ambiance.mp3"));
        let scan = expand(&[root.to_string_lossy().into_owned()]);
        assert_eq!(
            names(&scan, &root),
            [
                "A.wav",
                "b.mp4",
                "Jour 1/plan.mov",
                "Jour 1/Sons/ambiance.mp3"
            ]
        );
        assert_eq!(scan.folders, 1);
        assert_eq!(scan.ignored, 0);
        assert!(!scan.incomplete);
    }

    #[test]
    fn hidden_files_and_packages_are_skipped() {
        let root = temp("hidden");
        touch(&root.join(".cache/a.mp4"));
        touch(&root.join("._b.mp4"));
        touch(&root.join("Photos.photoslibrary/originals/c.jpg"));
        touch(&root.join("Vacances 2024.06/d.jpg"));
        let scan = expand(&[root.to_string_lossy().into_owned()]);
        assert_eq!(names(&scan, &root), ["Vacances 2024.06/d.jpg"]);
    }

    #[cfg(unix)]
    #[test]
    fn links_out_of_the_folder_or_to_folders_are_not_followed() {
        let root = temp("links");
        let outside = temp("links-outside");
        touch(&outside.join("secret.mp4"));
        touch(&root.join("vrai.mp4"));
        std::os::unix::fs::symlink(outside.join("secret.mp4"), root.join("lien.mp4")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("ailleurs")).unwrap();
        std::os::unix::fs::symlink(root.join("vrai.mp4"), root.join("copie.mp4")).unwrap();
        // Boucle : un lien vers le dossier lui-même.
        std::os::unix::fs::symlink(&root, root.join("boucle")).unwrap();
        let scan = expand(&[root.to_string_lossy().into_owned()]);
        assert_eq!(names(&scan, &root), ["copie.mp4", "vrai.mp4"]);
    }

    #[test]
    fn files_beyond_the_limit_are_counted_as_ignored() {
        let root = temp("limit");
        for i in 0..MAX_FILES + 7 {
            touch(&root.join(format!("p{i:04}.jpg")));
        }
        let scan = expand(&[root.to_string_lossy().into_owned()]);
        assert_eq!(scan.files.len(), MAX_FILES);
        assert_eq!(scan.ignored, 7);
    }

    #[test]
    fn folders_deeper_than_the_limit_are_reported() {
        let root = temp("depth");
        let mut deep = root.clone();
        for i in 0..=MAX_DEPTH {
            deep = deep.join(format!("n{i}"));
        }
        touch(&deep.join("loin.mp4"));
        let scan = expand(&[root.to_string_lossy().into_owned()]);
        assert!(scan.files.is_empty());
        assert!(scan.incomplete);
    }

    #[test]
    fn a_plain_file_is_kept_as_is_even_when_it_is_not_a_media() {
        let root = temp("plain");
        touch(&root.join("police.ttf"));
        let file = root.join("police.ttf").to_string_lossy().into_owned();
        let scan = expand(std::slice::from_ref(&file));
        assert_eq!(scan.files, [file]);
        assert_eq!(scan.folders, 0);
    }
}
