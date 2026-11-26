//! Sauvegarde automatique : une copie de secours du projet ouvert, dans `<données>/recovery/autosave/`.
//!
//! Une copie par projet (nommée par l'id du projet) : `<id>.bobine` (le projet) et `<id>.json`
//! (nom, fichier d'origine, date). Le fichier de l'utilisateur et l'état « modifié » ne sont
//! JAMAIS touchés. La copie disparaît quand le projet est enregistré ou remplacé ; celles qui
//! restent après un arrêt brutal sont proposées à l'accueil. Les fonctions de fichiers sont
//! pures (un dossier en paramètre) pour être testées sans fenêtre.

use crate::project::{self, ProjectFile};
use editor_core::model::Project;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// Ce que l'accueil montre d'une copie restante.
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
pub struct RecoveryEntry {
    /// Id du projet : nom des deux fichiers et clé des commandes.
    pub key: String,
    /// Nom du fichier d'origine sans extension, `None` pour un projet jamais enregistré.
    pub name: Option<String>,
    /// Chemin du fichier d'origine, `None` pour un projet jamais enregistré.
    pub origin: Option<String>,
    /// Date de la copie, en secondes depuis 1970.
    pub saved_at: u32,
}

fn dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::paths::data_dir(app)?
        .join("recovery")
        .join("autosave"))
}

/// Une clé vient de l'UI : seulement des caractères d'id, jamais un chemin.
fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn now() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0)
}

/// Écrit (ou remplace) la copie d'un projet. Atomique : fichier temporaire puis renommage
/// (`save_project` du core pour le projet, ici pour l'index), donc jamais de copie à moitié écrite.
fn write_copy(
    dir: &Path,
    project: &Project,
    origin: Option<&Path>,
    saved_at: u32,
) -> Result<RecoveryEntry, String> {
    let key = project.id.0.clone();
    if !valid_key(&key) {
        return Err("invalid_key".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    editor_core::persist::save_project(&dir.join(format!("{key}.bobine")), project)
        .map_err(|e| e.to_string())?;
    let entry = RecoveryEntry {
        key: key.clone(),
        name: origin
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned()),
        origin: origin.map(|p| p.to_string_lossy().into_owned()),
        saved_at,
    };
    let text = serde_json::to_string(&entry).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{key}.json.tmp"));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(format!("{key}.json"))).map_err(|e| e.to_string())?;
    Ok(entry)
}

/// Efface la copie d'un projet (sans erreur s'il n'y en a pas).
fn remove_copy(dir: &Path, key: &str) {
    if !valid_key(key) {
        return;
    }
    let _ = std::fs::remove_file(dir.join(format!("{key}.bobine")));
    let _ = std::fs::remove_file(dir.join(format!("{key}.json")));
}

/// Les copies restantes, la plus récente d'abord. Une copie plus vieille que `keep_days`
/// (0 = jamais effacer) ou sans projet à côté de son index est effacée au passage.
fn list_copies(dir: &Path, keep_days: u32, now: u32) -> Vec<RecoveryEntry> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for item in read.flatten() {
        let path = item.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(entry) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<RecoveryEntry>(&text).ok())
        else {
            continue;
        };
        let too_old = keep_days > 0 && now.saturating_sub(entry.saved_at) > keep_days * 86_400;
        if too_old || !dir.join(format!("{}.bobine", entry.key)).is_file() {
            remove_copy(dir, &entry.key);
        } else {
            entries.push(entry);
        }
    }
    entries.sort_by_key(|e| std::cmp::Reverse(e.saved_at));
    entries
}

/// Efface la copie du projet ouvert (il vient d'être enregistré ou va être remplacé).
pub fn discard_for(app: &AppHandle, project: &Project) {
    if let Ok(dir) = dir(app) {
        app.state::<Autosave>().discard(&dir, &project.id.0);
    }
}

/// Ce que l'écrivain lit du projet ouvert pour décider et écrire.
pub struct Snapshot {
    pub project: Project,
    pub origin: Option<PathBuf>,
    /// Modifications non enregistrées : sinon rien à copier.
    pub dirty: bool,
}

/// Écrivain de la copie de secours. Une écriture à la fois : l'effacement après un enregistrement
/// et le vidage à la fermeture attendent celle qui est en cours, et une copie ne ressuscite jamais
/// après un enregistrement (l'état « modifié » est relu sous le verrou).
#[derive(Default)]
pub struct Autosave {
    writing: Mutex<()>,
    /// Réveille le fil d'écriture (`init`). `None` avant `init`.
    wake: Mutex<Option<Sender<()>>>,
}

impl Autosave {
    /// Écrit la copie si le projet est modifié. `Ok(None)` : rien à écrire.
    fn write_if_dirty(
        &self,
        dir: &Path,
        read: impl FnOnce() -> Snapshot,
        saved_at: u32,
    ) -> Result<Option<RecoveryEntry>, String> {
        let _guard = self.writing.lock().unwrap_or_else(|p| p.into_inner());
        let snapshot = read();
        if !snapshot.dirty {
            return Ok(None);
        }
        write_copy(dir, &snapshot.project, snapshot.origin.as_deref(), saved_at).map(Some)
    }

    fn discard(&self, dir: &Path, key: &str) {
        let _guard = self.writing.lock().unwrap_or_else(|p| p.into_inner());
        remove_copy(dir, key);
    }
}

/// Délai de regroupement : une rafale de modifications (un geste, une proposition de Bob) donne une
/// seule écriture, au plus ce délai après la dernière publication. Bien sous les 5 s de US-1.1.
const DEBOUNCE: Duration = Duration::from_millis(1500);

/// Émis après chaque copie écrite : la barre du haut affiche l'heure.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct BackupWritten {
    pub saved_at: u32,
}

fn snapshot(app: &AppHandle) -> Snapshot {
    let origin = {
        let files = app.state::<ProjectFile>();
        let file = files.0.lock().unwrap_or_else(|p| p.into_inner());
        file.path.clone()
    };
    Snapshot {
        project: project::current_project(app),
        origin,
        dirty: project::status(app).dirty,
    }
}

/// Écrit la copie maintenant (fil d'écriture, fermeture de l'app).
pub fn flush(app: &AppHandle) {
    let Ok(folder) = dir(app) else { return };
    let at = now();
    match app
        .state::<Autosave>()
        .write_if_dirty(&folder, || snapshot(app), at)
    {
        Ok(Some(_)) => {
            if let Err(e) = (BackupWritten { saved_at: at }).emit(app) {
                tracing::warn!(error = %e, "événement BackupWritten non émis");
            }
        }
        Ok(None) => {}
        Err(e) => tracing::warn!(error = %e, "copie de secours non écrite"),
    }
}

/// Lance le fil qui écrit la copie après chaque publication du projet (hors fil principal : l'UI ne gèle pas).
pub fn init(app: &AppHandle) {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    *app.state::<Autosave>()
        .wake
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(tx);
    let app = app.clone();
    std::thread::spawn(move || {
        // `recv` bloque jusqu'à une demande ; Err = l'app s'arrête.
        while rx.recv().is_ok() {
            std::thread::sleep(DEBOUNCE);
            // Les demandes arrivées pendant l'attente comptent pour une seule écriture.
            while rx.try_recv().is_ok() {}
            flush(&app);
        }
    });
}

/// Le projet a changé : une copie sera écrite dans le délai de regroupement.
pub fn request(app: &AppHandle) {
    let wake = app.state::<Autosave>();
    let wake = wake.wake.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(tx) = wake.as_ref() {
        let _ = tx.send(());
    }
}

/// Copies laissées par un arrêt brutal (accueil).
#[tauri::command]
#[specta::specta]
pub fn list_recoveries(keep_days: u32, app: AppHandle) -> Vec<RecoveryEntry> {
    dir(&app)
        .map(|d| list_copies(&d, keep_days, now()))
        .unwrap_or_default()
}

/// Rouvre une copie : le projet reprend son fichier d'origine s'il en avait un, et reste
/// « modifié » (rien n'est enregistré tant que l'utilisateur ne le demande pas).
#[tauri::command]
#[specta::specta]
pub fn restore_recovery(key: String, app: AppHandle) -> Result<Project, String> {
    if !valid_key(&key) {
        return Err("invalid_key".into());
    }
    let folder = dir(&app)?;
    let text = std::fs::read_to_string(folder.join(format!("{key}.json")))
        .map_err(|_| "not_found".to_string())?;
    let entry: RecoveryEntry = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let (project, removed) =
        editor_core::persist::load_project_reporting(&folder.join(format!("{key}.bobine")))
            .map_err(|e| e.to_string())?;
    // Le fichier d'origine n'est repris que s'il existe encore : sinon « sans titre ».
    let origin = entry.origin.map(PathBuf::from).filter(|p| p.is_file());
    project::replace_unsaved(&app, project.clone(), origin);
    project::report_removed(&app, removed);
    Ok(project)
}

/// « Ignorer » : jette la copie.
#[tauri::command]
#[specta::specta]
pub fn discard_recovery(key: String, app: AppHandle) -> Result<(), String> {
    remove_copy(&dir(&app)?, &key);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::ids::{ProjectId, SequenceId};

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("bobine-recovery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn project(id: &str) -> Project {
        Project::new(ProjectId::new(id), SequenceId::new("seq"))
    }

    fn keys(list: &[RecoveryEntry]) -> Vec<&str> {
        list.iter().map(|e| e.key.as_str()).collect()
    }

    #[test]
    fn la_copie_est_ecrite_sans_fichier_temporaire_restant() {
        let dir = temp("atomic");
        write_copy(&dir, &project("P1"), None, 100).unwrap();
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["P1.bobine", "P1.json"]);
        assert!(editor_core::persist::load_project(&dir.join("P1.bobine")).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn une_seule_copie_par_projet_la_derniere_gagne() {
        let dir = temp("single");
        write_copy(&dir, &project("P1"), None, 100).unwrap();
        write_copy(
            &dir,
            &project("P1"),
            Some(Path::new("/x/Voyage.bobine")),
            200,
        )
        .unwrap();
        let list = list_copies(&dir, 0, 300);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].saved_at, 200);
        assert_eq!(list[0].name.as_deref(), Some("Voyage"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn effacer_la_copie_la_retire_de_la_liste() {
        let dir = temp("remove");
        write_copy(&dir, &project("P1"), None, 100).unwrap();
        write_copy(&dir, &project("P2"), None, 200).unwrap();
        remove_copy(&dir, "P1");
        assert_eq!(keys(&list_copies(&dir, 0, 300)), ["P2"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_liste_va_du_plus_recent_au_plus_ancien_et_purge_les_vieilles_copies() {
        let dir = temp("retention");
        write_copy(&dir, &project("OLD"), None, 1_000).unwrap();
        write_copy(&dir, &project("A"), None, 900_000).unwrap();
        write_copy(&dir, &project("B"), None, 950_000).unwrap();
        assert_eq!(keys(&list_copies(&dir, 2, 1_000_000)), ["B", "A"]);
        assert!(!dir.join("OLD.bobine").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn une_cle_qui_ressemble_a_un_chemin_est_refusee() {
        assert!(!valid_key("../secret"));
        assert!(!valid_key(""));
        assert!(valid_key("01J8ZABC-def_9"));
    }

    fn snapshot_of(project: &Project, dirty: bool) -> Snapshot {
        Snapshot {
            project: project.clone(),
            origin: None,
            dirty,
        }
    }

    #[test]
    fn un_projet_enregistre_n_ecrit_aucune_copie() {
        let dir = temp("clean");
        let autosave = Autosave::default();
        let written = autosave
            .write_if_dirty(&dir, || snapshot_of(&project("P1"), false), 100)
            .unwrap();
        assert!(written.is_none());
        assert!(list_copies(&dir, 0, 200).is_empty());
    }

    #[test]
    fn effacer_apres_un_enregistrement_ne_laisse_pas_ressusciter_la_copie() {
        let dir = temp("discard");
        let autosave = Autosave::default();
        let p = project("P1");
        autosave
            .write_if_dirty(&dir, || snapshot_of(&p, true), 100)
            .unwrap();
        autosave.discard(&dir, "P1");
        // Le projet est enregistré : l'écrivain relit « non modifié » et n'écrit plus rien.
        autosave
            .write_if_dirty(&dir, || snapshot_of(&p, false), 101)
            .unwrap();
        assert!(list_copies(&dir, 0, 200).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Fermer l'app pendant qu'un thread modifie : toute copie lue en route est un projet valide, et le
    /// dernier vidage, une fois les modifications finies, se rouvre identique au projet en mémoire.
    #[test]
    fn fermer_pendant_des_modifications_rouvre_un_projet_identique() {
        use editor_core::Editor;
        use editor_core::command::{AddMarker, Command, Origin, Transaction};
        use editor_core::model::{Marker, MarkerColor};
        use std::sync::Arc;

        let dir = temp("close");
        let editor = Arc::new(Mutex::new(Editor::new(project("P1"))));
        let autosave = Autosave::default();
        let read = {
            let editor = editor.clone();
            move || snapshot_of(editor.lock().unwrap().project(), true)
        };

        let worker = {
            let editor = editor.clone();
            std::thread::spawn(move || {
                for i in 0..80 {
                    let tx = Transaction {
                        label: "marqueur".into(),
                        origin: Origin::User,
                        commands: vec![Command::AddMarker(AddMarker {
                            marker: Marker {
                                id: editor_core::ids::MarkerId::new(format!("m{i}")),
                                time: editor_core::Flicks::ZERO,
                                duration: editor_core::Flicks::ZERO,
                                label: String::new(),
                                color: MarkerColor::Blue,
                                author: None,
                                resolved: false,
                                anchor: Default::default(),
                            },
                        })],
                    };
                    editor.lock().unwrap().dispatch(&tx).unwrap();
                }
            })
        };
        while !worker.is_finished() {
            autosave.write_if_dirty(&dir, read.clone(), 100).unwrap();
            assert!(editor_core::persist::load_project(&dir.join("P1.bobine")).is_ok());
        }
        worker.join().unwrap();
        // Le vidage de la fermeture.
        autosave.write_if_dirty(&dir, read, 101).unwrap();

        let reopened = editor_core::persist::load_project(&dir.join("P1.bobine")).unwrap();
        assert_eq!(&reopened, editor.lock().unwrap().project());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
