//! Plugins maison installés par défaut (lot P5 de `docs/plugins/plan-v1.md`) : Trackine et Scaline,
//! téléchargés depuis la marketplace au lancement, UNE fois chacun, puis désactivables comme les autres.
//!
//! Marqueur `<config>/default-plugins.json` : les ids déjà traités (installés par ce chemin, ou déjà
//! présents). Un plugin traité n'est plus jamais réinstallé : celui que l'utilisateur a désinstallé ne
//! revient pas. Réseau absent, marketplace sans ce plugin (Scaline pas encore publié), version de
//! Bobine trop ancienne : rien n'est bloqué, et seul ce plugin est retenté au lancement suivant.

use crate::extensions::{Extensions, with_registry};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Les plugins maison de la v1.
pub const DEFAULTS: &[&str] = &["genez.trackine", "genez.scaline"];
/// Après le lancement, pour ne pas disputer le réseau et le disque à l'ouverture du projet.
const DELAY: Duration = Duration::from_secs(8);

#[derive(Debug, Default, Serialize, Deserialize)]
struct Marker {
    /// Ids traités : installés une fois par défaut, ou trouvés déjà installés.
    #[serde(default)]
    done: Vec<String>,
}

fn marker_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::paths::config_dir(app)?.join("default-plugins.json"))
}

fn load(app: &AppHandle) -> Marker {
    marker_path(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Écriture atomique (fichier `.part` renommé) : un marqueur à moitié écrit réinstallerait tout.
fn save(app: &AppHandle, marker: &Marker) -> Result<(), String> {
    let path = marker_path(app)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let partial = path.with_extension("json.part");
    let text = serde_json::to_string_pretty(marker).map_err(|e| e.to_string())?;
    std::fs::write(&partial, text).map_err(|e| e.to_string())?;
    std::fs::rename(&partial, &path).map_err(|e| e.to_string())
}

/// Ce qu'il reste à faire : `(à installer, déjà là à marquer)`. Un id déjà traité est ignoré.
fn plan(done: &[String], installed: &[String]) -> (Vec<String>, Vec<String>) {
    let mut install = Vec::new();
    let mut present = Vec::new();
    for id in DEFAULTS {
        let id = (*id).to_owned();
        if done.contains(&id) {
            continue;
        }
        if installed.contains(&id) {
            present.push(id);
        } else {
            install.push(id);
        }
    }
    (install, present)
}

fn run(app: &AppHandle) {
    let mut marker = load(app);
    let installed: Vec<String> = match with_registry(app, &app.state::<Extensions>(), |r| r.list())
    {
        Ok(list) => list.into_iter().map(|e| e.id).collect(),
        Err(e) => {
            tracing::warn!(error = %e, "plugins par défaut : registre illisible");
            return;
        }
    };
    let (install, present) = plan(&marker.done, &installed);
    if install.is_empty() && present.is_empty() {
        return;
    }
    marker.done.extend(present);
    for id in install {
        match crate::marketplace::install_latest(app, &id) {
            Ok(view) => {
                tracing::info!(%id, version = %view.extension.version, "plugin par défaut installé");
                marker.done.push(id);
            }
            // Retenté au prochain lancement.
            Err(e) => tracing::info!(%id, error = %e, "plugin par défaut non installé"),
        }
    }
    if let Err(e) = save(app, &marker) {
        tracing::warn!(error = %e, "plugins par défaut : marqueur non écrit");
    }
}

/// Lancé une fois au démarrage, en arrière-plan.
pub fn start_background(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("default-plugins".into())
        .spawn(move || {
            std::thread::sleep(DELAY);
            run(&app);
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "plugins par défaut : tâche non lancée");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_first_launch_installs_every_house_plugin() {
        let (install, present) = plan(&[], &[]);
        assert_eq!(install, ids(&["genez.trackine", "genez.scaline"]));
        assert!(present.is_empty());
    }

    #[test]
    fn a_plugin_that_failed_is_retried_alone_at_the_next_launch() {
        let (install, _) = plan(&ids(&["genez.trackine"]), &ids(&["genez.trackine"]));
        assert_eq!(install, ids(&["genez.scaline"]));
    }

    #[test]
    fn a_plugin_the_user_uninstalled_does_not_come_back() {
        let (install, present) = plan(&ids(&["genez.trackine", "genez.scaline"]), &[]);
        assert!(install.is_empty() && present.is_empty());
    }

    #[test]
    fn a_plugin_already_installed_is_only_marked() {
        let (install, present) = plan(&[], &ids(&["genez.scaline"]));
        assert_eq!(install, ids(&["genez.trackine"]));
        assert_eq!(present, ids(&["genez.scaline"]));
    }
}
