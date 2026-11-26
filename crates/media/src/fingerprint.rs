//! Empreinte rapide d'un fichier : taille + hash du premier et du dernier mégaoctet
//! (knowledge/03, « Import »). Elle sert à retrouver le cache (proxy, waveform) d'un média
//! même s'il a été déplacé, sans lire tout le fichier.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const EDGE_BYTES: u64 = 1024 * 1024;

/// Empreinte au format `"<taille>-<hash hexadécimal>"`. Stable d'une version à l'autre de
/// l'app (hash FNV-1a écrit ici, pas le hash par défaut de Rust qui peut changer).
pub fn fingerprint(path: &Path) -> io::Result<String> {
    // Même règle que pour FFmpeg : fichier local ordinaire seulement (ni partage réseau, ni
    // tube nommé, qui bloquerait l'ouverture).
    crate::check_local_file(path)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut hash = Fnv1a::new();
    hash.write(&size.to_le_bytes());

    let mut buffer = vec![0u8; EDGE_BYTES.min(size) as usize];
    file.read_exact(&mut buffer)?;
    hash.write(&buffer);
    if size > EDGE_BYTES {
        let tail = EDGE_BYTES.min(size - EDGE_BYTES);
        file.seek(SeekFrom::End(-(tail as i64)))?;
        buffer.resize(tail as usize, 0);
        file.read_exact(&mut buffer)?;
        hash.write(&buffer);
    }
    Ok(format!("{size}-{:016x}", hash.0))
}

/// FNV-1a 64 bits : simple, rapide, suffisant pour distinguer des fichiers (pas de sécurité).
struct Fnv1a(u64);

impl Fnv1a {
    fn new() -> Fnv1a {
        Fnv1a(0xcbf2_9ce4_8422_2325)
    }
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn temp_file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("editor-media-fp-{name}"));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn the_same_content_gives_the_same_fingerprint_wherever_the_file_is() {
        let a = temp_file("a", b"hello");
        let b = temp_file("b", b"hello");
        assert_eq!(fingerprint(&a).unwrap(), fingerprint(&b).unwrap());
    }

    #[test]
    fn a_change_at_the_end_of_a_large_file_is_detected() {
        let mut bytes = vec![7u8; 3 * 1024 * 1024];
        let a = temp_file("big-a", &bytes);
        if let Some(last) = bytes.last_mut() {
            *last = 8;
        }
        let b = temp_file("big-b", &bytes);
        assert_ne!(fingerprint(&a).unwrap(), fingerprint(&b).unwrap());
    }

    #[test]
    fn the_fingerprint_starts_with_the_file_size() {
        let path = temp_file("size", b"12345");
        assert!(fingerprint(&path).unwrap().starts_with("5-"));
    }
}
