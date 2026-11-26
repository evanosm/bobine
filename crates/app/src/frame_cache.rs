//! Cache LRU de frames décodées (knowledge/03, « Cache de frames ») : budget mémoire réglable,
//! 512 Mo par défaut. Les frames sont rangées par fichier et par instant du média.
//!
//! Il sert au scrubbing : au seek, la frame en cache la plus proche s'affiche tout de suite,
//! puis la frame exacte quand le décodeur la livre. En 720p (proxy NV12, ~1,4 Mo par frame),
//! 512 Mo gardent ~370 frames, soit une douzaine de secondes autour de la tête de lecture.

use editor_core::Flicks;
use editor_media::VideoFrame;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const DEFAULT_BUDGET_BYTES: usize = 512 * 1024 * 1024;

/// Zéro-copie (0.3) : images restées sur le GPU gardées au plus. Chacune retient un tampon du
/// pool de VideoToolbox (≈ 12 Mo en 4K) : au-delà, la plus ancienne est simplement oubliée
/// (pas de copie CPU sur le chemin de lecture). Le cache sert surtout aux proxys, sur le CPU.
pub const MAX_GPU_FRAMES: usize = 8;

struct Entry {
    frame: Arc<VideoFrame>,
    /// Plus la valeur est grande, plus l'utilisation est récente.
    last_used: u64,
}

pub struct FrameCache {
    budget: usize,
    used: usize,
    clock: u64,
    // `BTreeMap` : clés triées, ce qui permet de trouver « la frame juste avant t ».
    files: HashMap<PathBuf, BTreeMap<i64, Entry>>,
    /// Entrées dont l'image est restée sur le GPU (bornées par `MAX_GPU_FRAMES`).
    gpu_entries: usize,
}

fn size_of(frame: &VideoFrame) -> usize {
    frame.byte_size()
}

impl FrameCache {
    pub fn new(budget: usize) -> FrameCache {
        FrameCache {
            budget,
            used: 0,
            clock: 0,
            files: HashMap::new(),
            gpu_entries: 0,
        }
    }

    pub fn used_bytes(&self) -> usize {
        self.used
    }

    pub fn insert(&mut self, path: &Path, frame: Arc<VideoFrame>) {
        self.clock += 1;
        let size = size_of(&frame);
        if size > self.budget {
            return;
        }
        let on_gpu = frame.surface.is_some();
        let entries = self.files.entry(path.to_owned()).or_default();
        let previous = entries.insert(
            frame.pts.0,
            Entry {
                frame,
                last_used: self.clock,
            },
        );
        self.used += size;
        self.gpu_entries += usize::from(on_gpu);
        if let Some(old) = previous {
            self.forget(&old);
        }
        while self.used > self.budget {
            self.evict_oldest(false);
        }
        while self.gpu_entries > MAX_GPU_FRAMES {
            self.evict_oldest(true);
        }
    }

    /// Retire une entrée des comptes (mémoire, images GPU).
    fn forget(&mut self, entry: &Entry) {
        self.used -= size_of(&entry.frame);
        self.gpu_entries -= usize::from(entry.frame.surface.is_some());
    }

    /// La frame affichée à `time` dans `path` si elle est en cache : celle qui commence au plus
    /// tard à `time`, à condition qu'elle ne date pas de plus de `max_gap`.
    pub fn nearest(
        &mut self,
        path: &Path,
        time: Flicks,
        max_gap: Flicks,
    ) -> Option<Arc<VideoFrame>> {
        self.clock += 1;
        let clock = self.clock;
        let entry = self
            .files
            .get_mut(path)?
            .range_mut(..=time.0)
            .next_back()
            .map(|(_, entry)| entry)?;
        if time - entry.frame.pts > max_gap {
            return None;
        }
        entry.last_used = clock;
        Some(Arc::clone(&entry.frame))
    }

    /// Oublie l'entrée la moins récemment utilisée (parmi les images GPU si `gpu_only`).
    fn evict_oldest(&mut self, gpu_only: bool) {
        // Parcours complet : quelques centaines d'entrées au plus, c'est négligeable.
        let oldest = self
            .files
            .iter()
            .flat_map(|(path, entries)| {
                entries
                    .iter()
                    .filter(|(_, e)| !gpu_only || e.frame.surface.is_some())
                    .map(move |(pts, e)| (e.last_used, path, *pts))
            })
            .min_by_key(|(last_used, _, _)| *last_used)
            .map(|(_, path, pts)| (path.clone(), pts));
        let Some((path, pts)) = oldest else {
            // Plus rien à oublier : les comptes repartent de zéro (garde-fou, ne boucle pas).
            if !gpu_only {
                self.used = 0;
            }
            self.gpu_entries = 0;
            return;
        };
        let removed = self.files.get_mut(&path).and_then(|e| e.remove(&pts));
        if let Some(entry) = removed {
            self.forget(&entry);
        }
        if self.files.get(&path).is_some_and(BTreeMap::is_empty) {
            self.files.remove(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_media::{ColorInfo, PixelLayout};

    fn frame(seconds: i64, bytes: usize) -> Arc<VideoFrame> {
        Arc::new(VideoFrame {
            pts: Flicks::from_seconds(seconds),
            width: 1,
            height: 1,
            layout: PixelLayout::Nv12,
            y: vec![0; bytes],
            uv: Vec::new(),
            color: ColorInfo::default(),
            rotation_degrees: 0,
            surface: None,
        })
    }

    const GAP: Flicks = Flicks::from_seconds(10);

    #[test]
    fn the_frame_displayed_at_a_time_is_the_last_one_started() {
        let mut cache = FrameCache::new(1000);
        let path = Path::new("a.mov");
        cache.insert(path, frame(1, 10));
        cache.insert(path, frame(2, 10));
        let found = cache.nearest(path, Flicks::from_seconds(2) + Flicks(1), GAP);
        assert_eq!(found.map(|f| f.pts), Some(Flicks::from_seconds(2)));
    }

    #[test]
    fn nothing_is_found_before_the_first_cached_frame_or_too_far_after() {
        let mut cache = FrameCache::new(1000);
        let path = Path::new("a.mov");
        cache.insert(path, frame(5, 10));
        assert!(cache.nearest(path, Flicks::from_seconds(4), GAP).is_none());
        assert!(cache.nearest(path, Flicks::from_seconds(30), GAP).is_none());
    }

    #[test]
    fn files_do_not_share_frames() {
        let mut cache = FrameCache::new(1000);
        cache.insert(Path::new("a.mov"), frame(1, 10));
        assert!(
            cache
                .nearest(Path::new("b.mov"), Flicks::from_seconds(1), GAP)
                .is_none()
        );
    }

    #[test]
    fn the_least_recently_used_frame_is_evicted_beyond_the_budget() {
        let mut cache = FrameCache::new(25);
        let path = Path::new("a.mov");
        cache.insert(path, frame(1, 10));
        cache.insert(path, frame(2, 10));
        // La frame 1 est relue : c'est la 2 la plus ancienne.
        let _ = cache.nearest(path, Flicks::from_seconds(1), GAP);
        cache.insert(path, frame(3, 10));
        assert_eq!(cache.used_bytes(), 20);
        let at_two = cache.nearest(path, Flicks::from_seconds(2), GAP);
        assert_eq!(at_two.map(|f| f.pts), Some(Flicks::from_seconds(1)));
    }

    #[test]
    fn reinserting_a_frame_does_not_count_it_twice() {
        let mut cache = FrameCache::new(1000);
        let path = Path::new("a.mov");
        cache.insert(path, frame(1, 10));
        cache.insert(path, frame(1, 10));
        assert_eq!(cache.used_bytes(), 10);
    }
}
