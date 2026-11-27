//! Journal de plantage (US-1.3) : un crochet de `panic` écrit un rapport lisible dans
//! `<données>/crash/`. Au relancement, l'accueil le signale ; il n'est envoyé à l'équipe que si
//! l'utilisateur le demande ET a accepté la mesure (`telemetry::track`), sans message ni chemin.
//!
//! Le crochet s'exécute à chaque `panic`, avant le déroulement de la pile : le rapport est écrit dans
//! les deux profils (la release est en `panic = "unwind"` depuis le 2026-11-27, voir `Cargo.toml`).
//! Un plantage natif (FFmpeg, GPU) ne passe pas par un `panic` : il n'y a pas de rapport, seulement
//! la copie de secours du projet.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Ce qui est écrit sur disque, en JSON indenté (lisible à la main).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct CrashReport {
    /// Secondes depuis 1970.
    saved_at: u32,
    app_version: String,
    os: String,
    thread: String,
    /// Message complet du `panic` : GARDÉ EN LOCAL, jamais envoyé (il peut citer un chemin).
    message: String,
    /// Source Rust (`crates/app/src/project.rs`) et ligne.
    source: String,
    line: u32,
    backtrace: String,
}

/// Ce que l'accueil montre d'un rapport en attente.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct CrashNotice {
    pub saved_at: u32,
    /// Module et ligne du plantage, par exemple `project:431`.
    pub place: String,
}

fn crash_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::paths::data_dir(app)?.join("crash"))
}

fn module_of(source: &str) -> String {
    Path::new(source)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Écrit le rapport (fichier temporaire puis renommage : un second plantage ne le corrompt pas).
/// Un seul rapport en attente : le plus récent remplace l'autre.
fn write_report(dir: &Path, report: &CrashReport) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(report).map_err(|e| e.to_string())?;
    let tmp = dir.join("last-crash.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join("last-crash.json")).map_err(|e| e.to_string())
}

fn read_report(dir: &Path) -> Option<CrashReport> {
    let text = std::fs::read_to_string(dir.join("last-crash.json")).ok()?;
    serde_json::from_str(&text).ok()
}

/// Propriétés envoyées à la mesure : version, système, module et ligne. Ni message, ni chemin.
fn event_properties(report: &CrashReport) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("crash_version".into(), json!(report.app_version));
    map.insert("crash_os".into(), json!(report.os));
    map.insert("module".into(), json!(module_of(&report.source)));
    map.insert("line".into(), json!(report.line));
    map
}

fn build_report(info: &std::panic::PanicHookInfo<'_>) -> CrashReport {
    let message = match info.payload().downcast_ref::<&str>() {
        Some(s) => (*s).to_string(),
        None => info
            .payload()
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_else(|| "panic sans message".into()),
    };
    let (source, line) = info
        .location()
        .map(|l| (l.file().to_string(), l.line()))
        .unwrap_or_default();
    CrashReport {
        saved_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as u32)
            .unwrap_or(0),
        app_version: env!("CARGO_PKG_VERSION").into(),
        os: std::env::consts::OS.into(),
        thread: std::thread::current().name().unwrap_or("?").to_string(),
        message,
        source,
        line,
        backtrace: std::backtrace::Backtrace::force_capture().to_string(),
    }
}

/// Installe le crochet. À appeler une fois, au démarrage (`setup`).
pub fn install(app: &AppHandle) {
    let Ok(dir) = crash_dir(app) else { return };
    // On garde l'ancien crochet (message sur stderr) et on écrit le rapport en plus.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Pas de `tracing` ni de verrou ici : le crochet peut tourner alors que le thread en tient un.
        let _ = write_report(&dir, &build_report(info));
        previous(info);
    }));
}

/// Un rapport laissé par le dernier plantage, s'il y en a un (accueil).
#[tauri::command]
#[specta::specta]
pub fn get_crash_notice(app: AppHandle) -> Option<CrashNotice> {
    let report = read_report(&crash_dir(&app).ok()?)?;
    Some(CrashNotice {
        saved_at: report.saved_at,
        place: format!("{}:{}", module_of(&report.source), report.line),
    })
}

/// Ferme le rapport. `send` : l'utilisateur l'a demandé ; rien ne part sans le consentement à la mesure.
#[tauri::command]
#[specta::specta]
pub fn resolve_crash(send: bool, app: AppHandle) {
    let Ok(dir) = crash_dir(&app) else { return };
    if send && let Some(report) = read_report(&dir) {
        crate::telemetry::track(
            &app,
            editor_telemetry::EventName::AppCrashed,
            event_properties(&report),
        );
    }
    let _ = std::fs::remove_file(dir.join("last-crash.json"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> CrashReport {
        CrashReport {
            saved_at: 1_700_000_000,
            app_version: "0.3.0".into(),
            os: "macos".into(),
            thread: "main".into(),
            message: "introuvable : /Users/camille/Rushes/mariage.mov".into(),
            source: "crates/app/src/project.rs".into(),
            line: 431,
            backtrace: "0: trace".into(),
        }
    }

    #[test]
    fn le_rapport_ecrit_se_relit_a_l_identique() {
        let dir = std::env::temp_dir().join(format!("bobine-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write_report(&dir, &report()).unwrap();
        assert_eq!(read_report(&dir), Some(report()));
        assert!(!dir.join("last-crash.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn le_rapport_envoye_ne_contient_ni_message_ni_chemin() {
        let sent = editor_telemetry::sanitize(event_properties(&report()));
        let text = serde_json::to_string(&sent).unwrap();
        assert!(!text.contains("camille") && !text.contains("mariage") && !text.contains('/'));
        // Rien n'a été retiré par le nettoyage : version, système, module et ligne partent.
        assert_eq!(sent.len(), 4);
        assert_eq!(sent["module"], "project");
    }

    /// Le crochet réel (`build_report` + `write_report`) sur un vrai `panic`, rattrapé pour que le test continue.
    #[test]
    fn un_panic_laisse_un_rapport_lisible_avec_son_message_et_sa_ligne() {
        let dir = std::env::temp_dir().join(format!("bobine-crash-hook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let target = dir.clone();
        let original = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = write_report(&target, &build_report(info));
        }));
        let thrown = std::panic::catch_unwind(|| panic!("boum"));
        std::panic::set_hook(original);

        assert!(thrown.is_err());
        let report = read_report(&dir).unwrap();
        assert_eq!(report.message, "boum");
        assert!(report.source.ends_with("crash.rs"));
        assert!(report.line > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
