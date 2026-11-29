//! LUT `.cube` du projet (FX-3) : chaque fichier choisi par un effet `lut` est lu UNE fois
//! (`editor_core::lut::load_cube`, donc `persist::read_limited`) et inscrit pour le rendu
//! (`editor_render::luts`), que le lecteur, l'export et les vignettes partagent. Appelé à chaque
//! publication du projet ; une table qui n'est plus utilisée est oubliée.
//!
//! Limite : un fichier modifié sur le disque garde l'ancienne table tant que l'effet le désigne
//! (rechoisir le fichier ou rouvrir le projet la relit).

use editor_core::clip_effects::EffectKind;
use editor_core::lut::{load_cube, lut_key};
use editor_core::model::Project;
use editor_render::luts::{self, LutTable};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

/// Clés dont la lecture a échoué : pas de nouvel essai à chaque publication.
static FAILED: LazyLock<Mutex<HashSet<u64>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Chemins des LUT de toutes les séquences (clips et pistes), par clé.
fn lut_paths(project: &Project) -> BTreeMap<u64, String> {
    let mut paths = BTreeMap::new();
    for sequence in &project.sequences {
        for track in &sequence.tracks {
            let clip_effects = track.clips.iter().flat_map(|c| c.props.effects.iter());
            for effect in track.effects.iter().chain(clip_effects) {
                if effect.kind != EffectKind::Lut {
                    continue;
                }
                if let Some(path) = effect.options.get("file").filter(|p| !p.is_empty()) {
                    paths.insert(lut_key(path), path.clone());
                }
            }
        }
    }
    paths
}

/// Lit et inscrit les LUT nouvelles du projet, oublie celles qui ne servent plus.
pub fn sync(project: &Project) {
    let paths = lut_paths(project);
    let mut failed = FAILED.lock().unwrap_or_else(|p| p.into_inner());
    failed.retain(|key| paths.contains_key(key));
    for (key, path) in &paths {
        if luts::contains(*key) || failed.contains(key) {
            continue;
        }
        let table = load_cube(Path::new(path)).and_then(|cube| {
            LutTable::from_rgb(cube.size, &cube.values).ok_or_else(|| "bad table".to_owned())
        });
        match table {
            Ok(table) => luts::register(*key, table),
            Err(error) => {
                tracing::warn!(%error, "LUT illisible, l'effet ne dessine rien");
                failed.insert(*key);
            }
        }
    }
    luts::retain(|key| paths.contains_key(&key));
}
