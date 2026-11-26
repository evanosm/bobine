//! Métadonnées et formes d'onde des fichiers du panneau Fichiers (0.3), sans import.
//!
//! - métadonnées : `probe` d'`editor-media` (fichiers hostiles : `open_input`), gardées en
//!   mémoire par chemin + taille + date de modification ;
//! - forme d'onde : `analyze_audio` (la même analyse que les médias importés) réduite à
//!   `WAVE_POINTS` pics, gardée sur disque dans `<cache>/browser/` sous la même clé.
//!
//! Une seule lecture de fichier à la fois (verrou `turn`) : la lecture du montage garde la
//! priorité, et un disque USB lent n'est pas assailli.

use editor_core::Flicks;
use editor_core::time::FLICKS_PER_SECOND;
use editor_media::{MediaError, analyze_audio, probe_with_audio};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use super::rules::{FileKind, kind_of};

/// Pics gardés par forme d'onde (assez pour une ligne de liste ou une vignette).
pub const WAVE_POINTS: usize = 240;
/// Au-delà, pas de forme d'onde (l'analyse décoderait tout le fichier).
const WAVE_MAX_MS: u64 = 30 * 60 * 1000;
const CACHE_MAX: usize = 20_000;

pub fn flicks_to_ms(t: Flicks) -> u64 {
    (t.0.max(0) as i128 * 1000 / i128::from(FLICKS_PER_SECOND)) as u64
}

pub fn ms_to_flicks(ms: u64) -> Flicks {
    Flicks((i128::from(ms) * i128::from(FLICKS_PER_SECOND) / 1000) as i64)
}

/// Ce que la colonne d'infos montre d'un fichier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct FileInfo {
    pub path: String,
    /// Genre lu dans le fichier (une vidéo sans image devient un son).
    pub kind: FileKind,
    /// Lisible par Bobine.
    pub readable: bool,
    pub duration_ms: u64,
    /// Codec vidéo (ou de l'image), vide sans image.
    pub video_codec: String,
    pub width: u32,
    pub height: u32,
    /// Images par seconde × 100 (0 sans vidéo).
    pub fps_centi: u32,
    pub audio_codec: String,
    pub sample_rate: u32,
    pub channels: u16,
}

type Key = (PathBuf, u64, i64);

#[derive(Default)]
pub struct MetaCache {
    infos: Mutex<HashMap<Key, FileInfo>>,
    /// Une lecture de fichier à la fois (probe ou analyse).
    turn: Mutex<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// Clé de cache : chemin, taille, date de modification. `None` si le fichier est illisible.
pub fn key_of(path: &Path) -> Option<Key> {
    let meta = path.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64);
    Some((path.to_path_buf(), meta.len(), modified))
}

impl MetaCache {
    /// Métadonnées de `path` (déjà vérifié sous une racine), du cache si le fichier n'a pas changé.
    pub fn info(&self, path: &Path) -> Option<FileInfo> {
        let key = key_of(path)?;
        if let Some(found) = lock(&self.infos).get(&key) {
            return Some(found.clone());
        }
        let info = {
            let _turn = lock(&self.turn);
            read_info(path)
        };
        let mut infos = lock(&self.infos);
        if infos.len() >= CACHE_MAX {
            infos.clear();
        }
        infos.insert(key, info.clone());
        Some(info)
    }

    /// Forme d'onde : `WAVE_POINTS` niveaux de 0 à 255 ; `None` sans son ou fichier trop long.
    pub fn waveform(&self, path: &Path, cache_dir: &Path) -> Option<Vec<u8>> {
        let key = key_of(path)?;
        let file = cache_dir.join(format!("{}.wave", cache_name(&key)));
        if let Ok(bytes) = std::fs::read(&file)
            && bytes.len() == WAVE_POINTS
        {
            return Some(bytes);
        }
        let info = self.info(path)?;
        if !info.readable || info.audio_codec.is_empty() || info.duration_ms > WAVE_MAX_MS {
            return None;
        }
        let analysis = {
            let _turn = lock(&self.turn);
            analyze_audio(path, 0, &mut |_| {}, &|| false).ok()?
        };
        let points = reduce_peaks(&analysis.waveform.peaks, WAVE_POINTS);
        if std::fs::create_dir_all(cache_dir).is_ok() {
            let temporary = file.with_extension("part");
            if std::fs::write(&temporary, &points).is_ok() {
                let _ = std::fs::rename(&temporary, &file);
            }
        }
        Some(points)
    }
}

/// Nom de fichier de cache (empreinte de la clé), jamais dérivé du nom du fichier lui-même.
fn cache_name(key: &Key) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn read_info(path: &Path) -> FileInfo {
    let guessed = kind_of(path);
    let mut info = FileInfo {
        path: path.to_string_lossy().into_owned(),
        kind: guessed,
        readable: false,
        duration_ms: 0,
        video_codec: String::new(),
        width: 0,
        height: 0,
        fps_centi: 0,
        audio_codec: String::new(),
        sample_rate: 0,
        channels: 0,
    };
    if guessed == FileKind::Other {
        return info;
    }
    let probed: Result<_, MediaError> = probe_with_audio(path);
    let Ok((probe, audio)) = probed else {
        return info;
    };
    let media = probe.to_media_info();
    info.readable = true;
    info.kind = match media.kind {
        editor_core::model::MediaKind::Video => FileKind::Video,
        editor_core::model::MediaKind::Audio => FileKind::Audio,
        editor_core::model::MediaKind::Image => FileKind::Image,
    };
    info.duration_ms = flicks_to_ms(probe.duration);
    if let Some(video) = &probe.video {
        info.video_codec = video.codec.clone();
        info.width = media.width;
        info.height = media.height;
        if info.kind == FileKind::Video && video.fps.den > 0 {
            info.fps_centi = (i64::from(video.fps.num) * 100 / i64::from(video.fps.den)) as u32;
        }
    }
    if let Some(audio) = audio {
        info.audio_codec = audio.codec;
        info.sample_rate = audio.sample_rate;
        info.channels = audio.channels;
    }
    info
}

/// Réduit des pics min/max alternés (−127..127) à `points` niveaux 0..255 (le plus fort de
/// chaque tranche).
pub fn reduce_peaks(peaks: &[i8], points: usize) -> Vec<u8> {
    let pairs = peaks.len() / 2;
    let mut out = vec![0u8; points];
    if pairs == 0 || points == 0 {
        return out;
    }
    for (i, level) in out.iter_mut().enumerate() {
        let start = i * pairs / points;
        let end = ((i + 1) * pairs / points).max(start + 1).min(pairs);
        let loudest = peaks[start * 2..end * 2]
            .iter()
            .map(|p| i32::from(*p).unsigned_abs())
            .max()
            .unwrap_or(0);
        *level = (loudest.min(127) * 255 / 127) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn milliseconds_and_flicks_convert_both_ways() {
        assert_eq!(flicks_to_ms(Flicks::from_seconds(2)), 2000);
        assert_eq!(ms_to_flicks(1500).0, FLICKS_PER_SECOND * 3 / 2);
        assert_eq!(flicks_to_ms(Flicks(-5)), 0);
    }

    #[test]
    fn peaks_are_reduced_to_the_loudest_of_each_slice() {
        // Quatre tranches min/max : silence, fort, moyen, plein.
        let peaks = [0, 0, -100, 50, -20, 30, -127, 127];
        assert_eq!(reduce_peaks(&peaks, 4), vec![0, 200, 60, 255]);
        assert_eq!(reduce_peaks(&peaks, 2), vec![200, 255]);
        // Plus de points que de tranches : chaque point reprend une tranche, sans panique.
        assert_eq!(reduce_peaks(&peaks, 8).len(), 8);
        assert_eq!(reduce_peaks(&[], 3), vec![0, 0, 0]);
    }
}
