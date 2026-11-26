//! Modèles locaux : téléchargés au premier usage, après confirmation avec la taille affichée
//! (knowledge/06), stockés dans le dossier de données de l'app et partagés entre projets.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelId {
    WhisperTiny,
    WhisperBase,
    /// Défaut du brief : multilingue `small`.
    WhisperSmall,
    WhisperMedium,
    /// large-v3-turbo quantifié (q5_0) : presque la précision de large-v3, plus rapide que medium.
    WhisperLargeTurbo,
    /// VAD Silero v5 au format ggml (whisper.cpp).
    SileroVad,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct ModelInfo {
    pub id: ModelId,
    pub file_name: String,
    /// Taille du téléchargement, en octets (affichée avant confirmation).
    pub size_bytes: u64,
    pub installed: bool,
}

impl ModelId {
    pub const ALL: [ModelId; 6] = [
        ModelId::WhisperTiny,
        ModelId::WhisperBase,
        ModelId::WhisperSmall,
        ModelId::WhisperMedium,
        ModelId::WhisperLargeTurbo,
        ModelId::SileroVad,
    ];

    pub fn file_name(self) -> &'static str {
        match self {
            ModelId::WhisperTiny => "ggml-tiny.bin",
            ModelId::WhisperBase => "ggml-base.bin",
            ModelId::WhisperSmall => "ggml-small.bin",
            ModelId::WhisperMedium => "ggml-medium.bin",
            ModelId::WhisperLargeTurbo => "ggml-large-v3-turbo-q5_0.bin",
            ModelId::SileroVad => "ggml-silero-v5.1.2.bin",
        }
    }

    /// Source officielle (dépôts Hugging Face de whisper.cpp), figée sur un commit : `main` change,
    /// le commit non (relevé le 2026-11-23). Changer de commit = relever aussi les SHA-256.
    pub fn url(self) -> String {
        match self {
            ModelId::SileroVad => format!(
                "https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/{}",
                self.file_name()
            ),
            _ => format!(
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/{}",
                self.file_name()
            ),
        }
    }

    /// SHA-256 attendu du fichier (en hexadécimal), vérifié à la fin du téléchargement.
    pub fn sha256(self) -> &'static str {
        match self {
            ModelId::WhisperTiny => {
                "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21"
            }
            ModelId::WhisperBase => {
                "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe"
            }
            ModelId::WhisperSmall => {
                "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b"
            }
            ModelId::WhisperMedium => {
                "6c14d5adee5f86394037b4e4e8b59f1673b6cee10e3cf0b11bbdbee79c156208"
            }
            ModelId::WhisperLargeTurbo => {
                "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2"
            }
            ModelId::SileroVad => {
                "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf"
            }
        }
    }

    /// Taille annoncée (le serveur donne la taille exacte au téléchargement).
    pub fn size_bytes(self) -> u64 {
        match self {
            ModelId::WhisperTiny => 77_691_713,
            ModelId::WhisperBase => 147_951_465,
            ModelId::WhisperSmall => 487_601_967,
            ModelId::WhisperMedium => 1_533_763_059,
            ModelId::WhisperLargeTurbo => 574_041_195,
            ModelId::SileroVad => 885_098,
        }
    }

    pub fn path(self, dir: &Path) -> PathBuf {
        dir.join(self.file_name())
    }

    pub fn info(self, dir: &Path) -> ModelInfo {
        ModelInfo {
            id: self,
            file_name: self.file_name().to_owned(),
            size_bytes: self.size_bytes(),
            installed: self.path(dir).exists(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("network: {0}")]
    Network(String),
    #[error("disk: {0}")]
    Disk(#[from] std::io::Error),
    #[error("download cancelled")]
    Cancelled,
    /// Taille ou SHA-256 différents de ceux attendus : le fichier est supprimé.
    #[error("integrity check failed: {0}")]
    Integrity(String),
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Télécharge le modèle dans `dir` (fichier `.part` puis renommage : un téléchargement
/// interrompu n'est jamais pris pour un modèle). `progress` reçoit [0, 1].
pub fn download(
    model: ModelId,
    dir: &Path,
    progress: &mut dyn FnMut(f32),
    cancelled: &dyn Fn() -> bool,
) -> Result<PathBuf, DownloadError> {
    std::fs::create_dir_all(dir)?;
    let target = model.path(dir);
    let partial = target.with_extension("part");
    let response = ureq::get(&model.url())
        .call()
        .map_err(|e| DownloadError::Network(e.to_string()))?;
    let announced = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let total = announced.unwrap_or(model.size_bytes());
    let mut reader = response.into_body().into_reader();
    let mut file = std::fs::File::create(&partial)?;
    let mut buffer = vec![0u8; 1 << 16];
    let mut done = 0u64;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    loop {
        if cancelled() {
            drop(file);
            let _ = std::fs::remove_file(&partial);
            return Err(DownloadError::Cancelled);
        }
        let n = reader
            .read(&mut buffer)
            .map_err(|e| DownloadError::Network(e.to_string()))?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n])?;
        done += n as u64;
        progress((done as f64 / total.max(1) as f64).min(1.0) as f32);
    }
    file.sync_all()?;
    drop(file);
    let actual = to_hex(hash.finish().as_ref());
    if let Err(reason) = check_integrity(done, announced, &actual, model.sha256()) {
        let _ = std::fs::remove_file(&partial);
        return Err(DownloadError::Integrity(reason));
    }
    std::fs::rename(&partial, &target)?;
    Ok(target)
}

/// Le fichier reçu a la taille annoncée par le serveur et l'empreinte attendue.
fn check_integrity(
    received: u64,
    announced: Option<u64>,
    actual_sha256: &str,
    expected_sha256: &str,
) -> Result<(), String> {
    if let Some(announced) = announced.filter(|a| *a != received) {
        return Err(format!("{received} bytes received, {announced} announced"));
    }
    if actual_sha256 != expected_sha256 {
        return Err(format!(
            "sha256 {actual_sha256}, expected {expected_sha256}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_with_the_wrong_hash_is_refused() {
        assert!(check_integrity(10, Some(10), "aa", "bb").is_err());
        assert!(check_integrity(10, Some(10), "aa", "aa").is_ok());
    }

    #[test]
    fn a_truncated_download_is_refused_even_with_a_matching_hash() {
        assert!(check_integrity(5, Some(10), "aa", "aa").is_err());
    }

    #[test]
    fn every_model_has_a_pinned_commit_and_a_sha256() {
        for model in ModelId::ALL {
            assert!(!model.url().contains("/resolve/main/"));
            assert_eq!(model.sha256().len(), 64);
        }
    }

    #[test]
    fn the_hash_is_written_in_lowercase_hex() {
        let digest = ring::digest::digest(&ring::digest::SHA256, b"abc");
        assert_eq!(
            to_hex(digest.as_ref()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
