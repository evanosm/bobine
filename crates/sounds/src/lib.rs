//! Banque de bruitages embarquée : 20 sons CC0 (Opus mono, 156 Ko en tout), compilés dans le
//! binaire comme les polices (`include_bytes!`). Provenance et licence de chacun :
//! `SOURCES.md`. Aucun accès réseau, aucun chemin donné par l'appelant : Bob ne nomme qu'un `id`
//! de cette liste.

use std::path::{Path, PathBuf};

/// Un bruitage de la banque.
#[derive(Debug, Clone, Copy)]
pub struct Sound {
    /// Nom court, en anglais, sans espace : ce que Bob écrit, et le nom du fichier extrait.
    pub id: &'static str,
    /// Durée du fichier, en millisecondes.
    pub duration_ms: u32,
    /// Instant du coup (le plus fort du son), en ms depuis le début : c'est lui qu'on pose
    /// sur l'image voulue. Mesuré sur la fenêtre de 10 ms la plus forte.
    pub hit_ms: u32,
    /// Le fichier Opus.
    pub bytes: &'static [u8],
}

// `include_bytes!` lit le fichier à la compilation et le range dans le binaire.
macro_rules! sound {
    ($id:literal, $duration:literal, $hit:literal) => {
        Sound {
            id: $id,
            duration_ms: $duration,
            hit_ms: $hit,
            bytes: include_bytes!(concat!("../sounds/", $id, ".opus")),
        }
    };
}

/// La banque, dans l'ordre d'affichage.
pub const BANK: [Sound; 20] = [
    sound!("whoosh", 1200, 650),
    sound!("swish-1", 200, 70),
    sound!("swish-2", 190, 50),
    sound!("swish-3", 150, 60),
    sound!("pop-1", 400, 140),
    sound!("pop-2", 290, 110),
    sound!("pop-3", 320, 90),
    sound!("boom", 950, 30),
    sound!("impact", 580, 0),
    sound!("riser", 1600, 1560),
    sound!("click", 60, 0),
    sound!("ding", 1300, 40),
    sound!("ding-2", 1300, 70),
    sound!("bell", 1300, 80),
    sound!("check", 800, 60),
    sound!("error", 800, 270),
    sound!("shutter", 880, 130),
    sound!("cash", 1400, 660),
    sound!("coin", 700, 90),
    sound!("laugh", 1600, 510),
];

/// Le son d'un id, `None` s'il n'est pas dans la banque.
pub fn find(id: &str) -> Option<&'static Sound> {
    BANK.iter().find(|s| s.id == id)
}

/// Les ids, séparés par une virgule (description de l'outil de Bob).
pub fn ids() -> String {
    BANK.iter().map(|s| s.id).collect::<Vec<_>>().join(", ")
}

impl Sound {
    /// Nom du fichier extrait.
    pub fn file_name(&self) -> String {
        format!("{}.opus", self.id)
    }

    /// Écrit le son dans `dir` s'il n'y est pas déjà (même taille) et rend son chemin. Un
    /// fichier abîmé ou d'une autre version est réécrit.
    pub fn extract(&self, dir: &Path) -> std::io::Result<PathBuf> {
        let path = dir.join(self.file_name());
        let intact = std::fs::metadata(&path).is_ok_and(|m| m.len() == self.bytes.len() as u64);
        if !intact {
            std::fs::create_dir_all(dir)?;
            // Fichier temporaire puis renommage : une lecture en cours ne voit jamais la moitié.
            let part = path.with_extension("opus.part");
            std::fs::write(&part, self.bytes)?;
            std::fs::rename(&part, &path)?;
        }
        Ok(path)
    }
}

/// Extrait toute la banque dans `dir` (le dossier « Bruitages » du navigateur de fichiers).
pub fn extract_all(dir: &Path) -> std::io::Result<()> {
    for sound in &BANK {
        sound.extract(dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn every_sound_has_a_unique_id_and_a_hit_inside_its_duration() {
        for (i, s) in BANK.iter().enumerate() {
            assert!(s.hit_ms <= s.duration_ms, "{}", s.id);
            assert!(!s.bytes.is_empty(), "{}", s.id);
            assert!(BANK[i + 1..].iter().all(|o| o.id != s.id), "{}", s.id);
        }
    }

    #[test]
    fn the_whole_bank_stays_under_one_megabyte() {
        let total: usize = BANK.iter().map(|s| s.bytes.len()).sum();
        assert!(total < 1_000_000, "{total} octets");
    }

    #[test]
    fn every_file_of_the_folder_is_in_the_bank() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("sounds");
        for entry in std::fs::read_dir(folder).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            let id = name.strip_suffix(".opus").unwrap();
            assert!(find(id).is_some(), "{name} n'est pas dans BANK");
        }
    }

    #[test]
    fn extraction_writes_the_file_once_and_repairs_a_damaged_one() {
        let dir = std::env::temp_dir().join(format!("bobine-sounds-{}", std::process::id()));
        let sound = find("pop-1").unwrap();
        let path = sound.extract(&dir).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), sound.bytes);
        std::fs::write(&path, b"abime").unwrap();
        sound.extract(&dir).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), sound.bytes);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
