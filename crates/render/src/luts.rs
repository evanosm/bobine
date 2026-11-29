//! Tables des LUT `.cube` (FX-3) connues du rendu, par clé (`editor_core::lut::lut_key` du
//! chemin). L'app les lit et les inscrit ici (`register`) quand le projet change ; le lecteur,
//! l'export et les vignettes, qui tournent dans le même processus, les trouvent donc tous.
//! Une LUT pas (encore) inscrite ne dessine rien : l'image passe telle quelle.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// Une table 3D : `size`³ couleurs RGBA (alpha à 1), le rouge varie le plus vite.
#[derive(Debug, Clone, PartialEq)]
pub struct LutTable {
    pub size: u32,
    pub rgba: Vec<f32>,
}

impl LutTable {
    /// Table à partir des couleurs d'un `.cube` (r, g, b), `None` si le compte ne colle pas.
    pub fn from_rgb(size: u32, colors: &[[f32; 3]]) -> Option<LutTable> {
        if size < 2 || colors.len() as u64 != u64::from(size).pow(3) {
            return None;
        }
        let rgba = colors
            .iter()
            .flat_map(|[r, g, b]| [*r, *g, *b, 1.0])
            .collect();
        Some(LutTable { size, rgba })
    }
}

/// `LazyLock` : la table partagée est créée au premier usage.
static TABLES: LazyLock<Mutex<HashMap<u64, Arc<LutTable>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn tables() -> std::sync::MutexGuard<'static, HashMap<u64, Arc<LutTable>>> {
    // Un fil qui a paniqué ne rend pas la table inutilisable (elle ne contient que des données).
    TABLES.lock().unwrap_or_else(|p| p.into_inner())
}

/// Inscrit (ou remplace) la table d'une clé.
pub fn register(key: u64, table: LutTable) {
    tables().insert(key, Arc::new(table));
}

/// Retire les tables dont la clé n'est plus utilisée.
pub fn retain(keep: impl Fn(u64) -> bool) {
    tables().retain(|key, _| keep(*key));
}

/// La clé est inscrite.
pub fn contains(key: u64) -> bool {
    tables().contains_key(&key)
}

pub(crate) fn get(key: u64) -> Option<Arc<LutTable>> {
    tables().get(&key).cloned()
}
