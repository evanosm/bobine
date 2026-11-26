//! Mesure de la RAM de l'app (budget de knowledge/01 : < 300 Mo au repos).

use sysinfo::{Pid, ProcessesToUpdate, System};

/// Mémoire résidente (RSS) totale en Mo : ce processus + tous ses descendants.
/// Sous Windows et Linux, la webview tourne dans des processus enfants : ils sont comptés.
/// Sous macOS, WKWebView utilise des services XPC qui ne sont pas des enfants :
/// limite connue, à compléter au besoin avec Moniteur d'activité.
pub fn total_rss_mb() -> f64 {
    let Ok(mut system) = System::new() else {
        return 0.0;
    };
    system.refresh_processes(ProcessesToUpdate::All, true);
    let root = Pid::from_u32(std::process::id());

    let processes = system.processes();
    let is_descendant = |mut pid: Pid| {
        // On remonte la chaîne des parents jusqu'à trouver la racine (ou pas).
        for _ in 0..16 {
            if pid == root {
                return true;
            }
            match processes.get(&pid).and_then(|p| p.parent()) {
                Some(parent) => pid = parent,
                None => return false,
            }
        }
        false
    };
    let bytes: u64 = processes
        .iter()
        .filter(|(pid, _)| is_descendant(**pid))
        .map(|(_, p)| p.memory())
        .sum();
    bytes as f64 / (1024.0 * 1024.0)
}
