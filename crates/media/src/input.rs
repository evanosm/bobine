//! Ouverture des fichiers par FFmpeg, limitée aux fichiers LOCAUX.
//!
//! Un projet partagé peut contenir n'importe quel chemin. FFmpeg, lui, sait ouvrir des URL
//! (`http://`, `tcp://`, `concat:`…) et, sous Windows, un chemin réseau `\\serveur\partage`
//! envoie l'empreinte du mot de passe de l'utilisateur au serveur (NTLM). On refuse donc tout
//! ce qui n'est pas un fichier ordinaire du disque, AVANT de toucher au chemin.

use crate::MediaError;
use ffmpeg_next as ff;
use std::path::Path;

pub use editor_core::persist::is_remote_path;

/// Vrai si le chemin désigne un fichier ordinaire du disque local (pas une URL, pas un
/// partage réseau, pas un dossier ni un périphérique comme `/dev/zero`).
pub fn is_local_file(path: &Path) -> bool {
    !is_remote_path(path) && path.metadata().is_ok_and(|m| m.is_file())
}

/// Vérifie que `path` est un fichier local lisible, sinon une erreur `Open` normale.
pub fn check_local_file(path: &Path) -> Result<(), MediaError> {
    let refuse = |message: &str| MediaError::Open {
        path: path.to_owned(),
        message: message.to_owned(),
    };
    if is_remote_path(path) {
        return Err(refuse("only local files can be opened"));
    }
    // ffmpeg-next convertit le chemin en texte C avec `unwrap` : un chemin non UTF-8 ou avec
    // un octet nul le ferait paniquer.
    if path.to_str().is_none_or(|text| text.contains('\0')) {
        return Err(refuse("unsupported characters in the file path"));
    }
    match path.metadata() {
        Ok(metadata) if metadata.is_file() => Ok(()),
        Ok(_) => Err(refuse("not a regular file")),
        Err(e) => Err(refuse(&e.to_string())),
    }
}

/// Ouvre un fichier média local avec FFmpeg. Seul le protocole `file` est permis, y compris
/// pour les fichiers que le conteneur référence lui-même (playlist, `concat`).
pub(crate) fn open_input(path: &Path) -> Result<ff::format::context::Input, MediaError> {
    check_local_file(path)?;
    let mut options = ff::Dictionary::new();
    options.set("protocol_whitelist", "file");
    ff::format::input_with_dictionary(path, options).map_err(|e| MediaError::Open {
        path: path.to_owned(),
        message: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn urls_and_ffmpeg_protocols_are_refused() {
        for path in [
            "http://example.com/a.mp4",
            "tcp://127.0.0.1:9000",
            "concat:/a.mp4|/b.mp4",
            "subfile:,start,0,end,10,:/a.mp4",
            "file:/etc/hosts",
        ] {
            assert!(is_remote_path(Path::new(path)), "{path}");
            assert!(check_local_file(Path::new(path)).is_err(), "{path}");
        }
    }

    #[test]
    fn network_shares_are_refused_without_touching_them() {
        for path in [
            r"\\server\share\a.mp4",
            "//server/share/a.mp4",
            r"\\?\UNC\server\share\a.mp4",
            r"\\.\pipe\x",
        ] {
            assert!(is_remote_path(Path::new(path)), "{path}");
            assert!(open_input(Path::new(path)).is_err(), "{path}");
        }
    }

    #[test]
    fn local_drive_paths_are_not_mistaken_for_urls() {
        for path in [r"C:\Videos\a.mp4", r"\\?\C:\Videos\a.mp4", "/Users/a/b.mp4"] {
            assert!(!is_remote_path(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn missing_files_folders_and_devices_are_refused() {
        let missing = std::env::temp_dir().join("bobine-input-missing.mp4");
        assert!(check_local_file(&missing).is_err());
        assert!(check_local_file(&std::env::temp_dir()).is_err());
        #[cfg(unix)]
        assert!(check_local_file(Path::new("/dev/zero")).is_err());
        assert!(!is_local_file(&std::env::temp_dir()));
    }

    #[test]
    fn an_existing_local_file_is_accepted() {
        let path = std::env::temp_dir().join(format!("bobine-input-{}.bin", std::process::id()));
        std::fs::write(&path, b"x").unwrap();
        assert!(check_local_file(&path).is_ok());
        assert!(is_local_file(&path));
        std::fs::remove_file(path).ok();
    }
}
