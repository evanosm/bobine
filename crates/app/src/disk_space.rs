//! Place libre sur le disque pour les rendus des plugins : un disque plein donne le code
//! `disk_full` (message clair côté plugin) au lieu d'un `write_failed` muet.

use editor_extensions::native::{NativeError, codes};
use std::path::{Path, PathBuf};

const GB: f64 = 1_000_000_000.0;

/// Vrai si l'écriture a échoué faute de place (disque ou quota plein).
pub fn is_full(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded
    )
}

/// Erreur `disk_full` pour le plugin ; le détail (chemin, octets) reste au journal.
pub fn full_error(needed: u64, free: u64) -> NativeError {
    NativeError::new(
        codes::DISK_FULL,
        format!(
            "not enough disk space: about {:.1} GB needed, {:.1} GB free",
            needed as f64 / GB,
            free as f64 / GB
        ),
    )
}

/// Octets libres sur le disque qui porte `path` (dossier existant ou non). `None` si inconnu.
pub fn free_bytes(path: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    let path = existing_ancestor(path);
    // Le disque dont le point de montage est le plus long préfixe du chemin (`/` contient tout).
    disks
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

/// Vérifie que chaque disque a la place demandée : `needs` = (dossier, octets), additionnés
/// quand deux dossiers sont sur le même disque. Place inconnue : pas de refus.
pub fn check(needs: &[(PathBuf, u64)]) -> Result<(), NativeError> {
    // Liste des disques illisible : pas de refus (l'écriture dira `disk_full` si besoin).
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
        return Ok(());
    };
    // (point de montage, place libre, octets demandés)
    let mut per_disk: Vec<(PathBuf, u64, u64)> = Vec::new();
    for (dir, bytes) in needs {
        let dir = existing_ancestor(dir);
        let Some(disk) = disks
            .iter()
            .filter(|d| dir.starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len())
        else {
            continue;
        };
        let mount = disk.mount_point().to_path_buf();
        match per_disk.iter_mut().find(|(m, _, _)| *m == mount) {
            Some(entry) => entry.2 += bytes,
            None => per_disk.push((mount, disk.available_space(), *bytes)),
        }
    }
    for (mount, free, needed) in per_disk {
        if needed > free {
            tracing::warn!(mount = %mount.display(), needed, free, "rendu d'un plugin : disque plein");
            return Err(full_error(needed, free));
        }
    }
    Ok(())
}

/// Le chemin, ou son premier parent qui existe, rendu absolu (liens résolus) pour le comparer
/// aux points de montage.
fn existing_ancestor(path: &Path) -> PathBuf {
    let mut current = Some(path);
    while let Some(p) = current {
        if let Ok(real) = p.canonicalize() {
            return real;
        }
        current = p.parent();
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_disk_error_is_recognised_and_other_errors_are_not() {
        assert!(is_full(&std::io::Error::from(
            std::io::ErrorKind::StorageFull
        )));
        assert!(is_full(&std::io::Error::from(
            std::io::ErrorKind::QuotaExceeded
        )));
        assert!(!is_full(&std::io::Error::from(
            std::io::ErrorKind::PermissionDenied
        )));
    }

    #[test]
    fn the_free_space_of_a_missing_folder_is_that_of_its_disk() {
        let missing = std::env::temp_dir().join("bobine-absent").join("rendus");
        assert!(free_bytes(&missing).is_some_and(|free| free > 0));
    }

    #[test]
    fn a_need_larger_than_the_disk_is_refused_with_disk_full() {
        let dir = std::env::temp_dir();
        let error = check(&[(dir.clone(), u64::MAX / 2)]).expect_err("refusé");
        assert_eq!(error.code, codes::DISK_FULL);
        assert!(check(&[(dir, 1)]).is_ok());
    }

    #[test]
    fn two_folders_on_the_same_disk_add_up() {
        let dir = std::env::temp_dir();
        // 60 % chacun : de la marge, la place libre bouge pendant le test (autres écritures).
        let part = free_bytes(&dir).expect("place connue") / 10 * 6;
        assert!(check(&[(dir.clone(), part)]).is_ok());
        assert!(check(&[(dir.clone(), part), (dir, part)]).is_err());
    }
}
