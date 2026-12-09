//! File d'attente des exports (0.3.3). Chaque tâche est FIGÉE à l'ajout : copie de la séquence
//! (`Timeline`), réglages résolus, plage et chemin de sortie. Modifier le projet ensuite ne change
//! ni la tâche en attente ni celle qui encode. Les tâches passent une par une, dans l'ordre,
//! chacune dans un thread à elle : ni le verrou du projet ni celui du lecteur ne sont tenus.
//!
//! La file vit ici (état géré par Tauri) pour survivre à un changement d'écran de l'UI ; elle
//! n'est pas écrite sur disque : quitter l'app l'abandonne (`quit.rs` le dit à l'utilisateur).

use crate::export::{self, ExportRange, FrozenExport};
use crate::export_settings::{ExportSettings, unique_path};
use crate::project;
use editor_media::available_video_encoders;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// État d'une tâche, envoyé à l'UI (au plus quelques fois par seconde pour la progression).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ExportStatus {
    Waiting,
    /// Rendu des compositions HyperFrames qui manquent au cache, avant la première image.
    Preparing {
        progress: f32,
    },
    /// Première passe audio (mesure de loudness).
    Measuring {
        progress: f32,
    },
    Encoding {
        progress: f32,
        /// Temps restant estimé, en secondes.
        eta_seconds: Option<f64>,
        /// Images encodées par seconde.
        fps: f64,
    },
    Done {
        path: String,
        seconds: f64,
    },
    Failed {
        message: String,
    },
    Cancelled,
}

impl ExportStatus {
    fn is_running(&self) -> bool {
        matches!(
            self,
            Self::Preparing { .. } | Self::Measuring { .. } | Self::Encoding { .. }
        )
    }

    fn is_finished(&self) -> bool {
        matches!(
            self,
            Self::Done { .. } | Self::Failed { .. } | Self::Cancelled
        )
    }
}

/// Une tâche telle que l'UI la voit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ExportTask {
    pub id: String,
    /// Nom du préréglage (affiché).
    pub label: String,
    pub path: String,
    /// Plage rendue, en temps de séquence : l'UI assombrit sur la timeline ce qui reste à rendre.
    pub range: ExportRange,
    pub status: ExportStatus,
}

/// Émis à chaque changement de la file : toute la liste (quelques lignes), l'UI la remplace.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ExportQueueChanged {
    pub tasks: Vec<ExportTask>,
}

struct Entry {
    task: ExportTask,
    /// Pris au démarrage de la tâche (la copie du projet est libérée à la fin).
    job: Option<FrozenExport>,
    cancel: Arc<AtomicBool>,
}

/// Ce que le thread d'export reçoit pour la tâche qui démarre.
pub struct Started {
    pub id: String,
    pub job: FrozenExport,
    pub cancel: Arc<AtomicBool>,
}

/// La file. Les méthodes ne touchent pas à Tauri (testées directement) ; `notify` et `pump`
/// font le lien avec l'UI et les threads.
#[derive(Default)]
pub struct ExportQueue {
    entries: Mutex<Vec<Entry>>,
    next_id: AtomicU64,
}

impl ExportQueue {
    // Un verrou empoisonné (un thread a paniqué) ne doit pas bloquer la file.
    fn lock(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn tasks(&self) -> Vec<ExportTask> {
        self.lock().iter().map(|e| e.task.clone()).collect()
    }

    /// Tâches en cours ou en attente : ce que perdrait un arrêt de l'app.
    pub fn pending_count(&self) -> usize {
        self.lock()
            .iter()
            .filter(|e| !e.task.status.is_finished())
            .count()
    }

    /// Un export tourne ou attend : une mise à jour ne doit pas redémarrer l'app (knowledge/07).
    pub fn is_running(&self) -> bool {
        self.pending_count() > 0
    }

    /// Ajoute une tâche en fin de file. Un chemin déjà pris par une tâche en cours ou en attente
    /// reçoit « (2) » : deux tâches n'écrivent jamais le même fichier.
    pub fn add(&self, label: String, path: String, job: FrozenExport) -> ExportTask {
        let mut entries = self.lock();
        let taken: Vec<PathBuf> = entries
            .iter()
            .filter(|e| !e.task.status.is_finished())
            .map(|e| PathBuf::from(&e.task.path))
            .collect();
        // Le chemin choisi dans « Enregistrer sous » vaut accord d'écraser ; seule la file compte.
        let path = if taken.iter().any(|t| t == Path::new(&path)) {
            unique_path(Path::new(&path), &taken)
        } else {
            PathBuf::from(&path)
        };
        let id = format!("export-{}", self.next_id.fetch_add(1, Ordering::SeqCst) + 1);
        let task = ExportTask {
            id,
            label,
            path: path.to_string_lossy().into_owned(),
            range: ExportRange {
                start: job.range.0,
                end: job.range.1,
            },
            status: ExportStatus::Waiting,
        };
        entries.push(Entry {
            task: task.clone(),
            job: Some(job),
            cancel: Arc::new(AtomicBool::new(false)),
        });
        task
    }

    /// Retire une tâche qui ne tourne pas (en attente, ou terminée à effacer de la liste).
    pub fn remove(&self, id: &str) -> bool {
        let mut entries = self.lock();
        let before = entries.len();
        entries.retain(|e| e.task.id != id || e.task.status.is_running());
        entries.len() != before
    }

    /// Annule : une tâche en attente est marquée annulée (jamais lancée), celle qui encode
    /// reçoit le signal d'arrêt et se termine toute seule (`finish`).
    pub fn cancel(&self, id: &str) {
        let mut entries = self.lock();
        if let Some(entry) = entries.iter_mut().find(|e| e.task.id == id) {
            if entry.task.status == ExportStatus::Waiting {
                entry.task.status = ExportStatus::Cancelled;
                entry.job = None;
            } else if entry.task.status.is_running() {
                entry.cancel.store(true, Ordering::SeqCst);
            }
        }
    }

    /// Efface de la liste les tâches terminées (réussies, échouées, annulées).
    pub fn clear_finished(&self) {
        self.lock().retain(|e| !e.task.status.is_finished());
    }

    /// Démarre la prochaine tâche en attente, sauf si une autre tourne déjà.
    pub fn start_next(&self) -> Option<Started> {
        let mut entries = self.lock();
        if entries.iter().any(|e| e.task.status.is_running()) {
            return None;
        }
        let entry = entries
            .iter_mut()
            .find(|e| e.task.status == ExportStatus::Waiting)?;
        entry.task.status = ExportStatus::Encoding {
            progress: 0.0,
            eta_seconds: None,
            fps: 0.0,
        };
        Some(Started {
            id: entry.task.id.clone(),
            job: entry.job.take()?,
            cancel: Arc::clone(&entry.cancel),
        })
    }

    /// Avancement ou fin d'une tâche. Une tâche terminée ne change plus.
    pub fn set_status(&self, id: &str, status: ExportStatus) {
        let mut entries = self.lock();
        if let Some(entry) = entries.iter_mut().find(|e| e.task.id == id)
            && !entry.task.status.is_finished()
        {
            entry.task.status = status;
        }
    }
}

// --- Lien avec l'UI et les threads ---------------------------------------------------------

fn notify(app: &AppHandle) {
    let tasks = app.state::<ExportQueue>().tasks();
    if let Err(e) = (ExportQueueChanged { tasks }).emit(app) {
        tracing::warn!(error = %e, "événement ExportQueueChanged non émis");
    }
}

/// Lance la prochaine tâche si rien ne tourne. Chaque tâche a son thread, qui rappelle `pump`
/// en finissant : la file avance sans aucun appel de l'UI.
fn pump(app: &AppHandle) {
    let queue = app.state::<ExportQueue>();
    while let Some(started) = queue.start_next() {
        notify(app);
        let id = started.id.clone();
        let thread_app = app.clone();
        let spawned = std::thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                run_task(&thread_app, started);
                pump(&thread_app);
            });
        match spawned {
            Ok(_) => return,
            Err(e) => {
                queue.set_status(
                    &id,
                    ExportStatus::Failed {
                        message: e.to_string(),
                    },
                );
                notify(app);
            }
        }
    }
}

/// Encode une tâche (dans son thread) : écrit dans « .part » puis renomme à la réussite.
fn run_task(app: &AppHandle, started: Started) {
    let Started { id, job, cancel } = started;
    let queue = app.state::<ExportQueue>();
    let path = queue
        .tasks()
        .into_iter()
        .find(|t| t.id == id)
        .map(|t| t.path)
        .unwrap_or_default();
    let began = Instant::now();
    let target = PathBuf::from(&path);
    let partial = target.with_extension(format!(
        "{}.part",
        target.extension().and_then(|e| e.to_str()).unwrap_or("out")
    ));
    let mut report = |status: ExportStatus| {
        queue.set_status(&id, status);
        notify(app);
    };
    let result = export::run(
        &job.timeline,
        &job.settings,
        &job.resolved,
        job.range,
        &partial,
        &cancel,
        &mut report,
    );
    let status = match result {
        Ok(()) => match std::fs::rename(&partial, &target) {
            Ok(()) => match write_subtitles(&target, job.subtitles.as_ref()) {
                Ok(()) => ExportStatus::Done {
                    path,
                    seconds: began.elapsed().as_secs_f64(),
                },
                Err(message) => ExportStatus::Failed { message },
            },
            Err(e) => ExportStatus::Failed {
                message: e.to_string(),
            },
        },
        Err(_) if cancel.load(Ordering::SeqCst) => {
            let _ = std::fs::remove_file(&partial);
            ExportStatus::Cancelled
        }
        Err(message) => {
            let _ = std::fs::remove_file(&partial);
            ExportStatus::Failed { message }
        }
    };
    tracing::info!(?status, "export terminé");
    queue.set_status(&id, status);
    notify(app);
}

/// Écrit le fichier de sous-titres à côté de la vidéo (même nom, extension `.srt` ou `.vtt`).
fn write_subtitles(video: &Path, file: Option<&export::SubtitleFile>) -> Result<(), String> {
    let Some(file) = file else {
        return Ok(());
    };
    std::fs::write(video.with_extension(file.format.extension()), &file.text)
        .map_err(|e| e.to_string())
}

// --- Commandes IPC ------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub fn get_export_queue(queue: tauri::State<'_, ExportQueue>) -> Vec<ExportTask> {
    queue.tasks()
}

/// Fige l'export (séquence active, réglages, plage) et l'ajoute à la file ; il démarre aussitôt
/// si rien ne tourne. Refusé si un réglage est impossible (jamais ignoré en silence).
#[tauri::command]
#[specta::specta]
pub async fn enqueue_export(
    label: String,
    settings: ExportSettings,
    path: String,
    range: Option<ExportRange>,
    app: AppHandle,
) -> Result<ExportTask, String> {
    // Test des encodeurs : une seconde, hors du fil de l'IPC.
    let encoders = tauri::async_runtime::spawn_blocking(available_video_encoders)
        .await
        .unwrap_or_default();
    let project = project::current_project(&app);
    let job = export::freeze(&project, &settings, range, &encoders)?;
    let task = app.state::<ExportQueue>().add(label, path, job);
    notify(&app);
    pump(&app);
    Ok(task)
}

/// Annule une tâche : en cours (la suivante démarre) ou en attente.
#[tauri::command]
#[specta::specta]
pub fn cancel_export(id: String, app: AppHandle) {
    app.state::<ExportQueue>().cancel(&id);
    notify(&app);
    pump(&app);
}

/// Retire une tâche en attente, ou terminée, de la liste.
#[tauri::command]
#[specta::specta]
pub fn remove_export(id: String, app: AppHandle) {
    app.state::<ExportQueue>().remove(&id);
    notify(&app);
}

#[tauri::command]
#[specta::specta]
pub fn clear_finished_exports(app: AppHandle) {
    app.state::<ExportQueue>().clear_finished();
    notify(&app);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use crate::export_settings::{builtin_presets, resolve};
    use crate::timeline::Timeline;
    use editor_core::Flicks;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::model::Project;
    use std::collections::HashMap;

    /// Une tâche figée sans média (le pipeline n'est pas lancé dans ces tests).
    fn job() -> FrozenExport {
        let project = Project::new(ProjectId::new("p"), SequenceId::new("s"));
        let timeline = Timeline::from_project(&project, &HashMap::new()).unwrap();
        let settings = builtin_presets()
            .into_iter()
            .find(|p| p.id == "builtin:audio")
            .unwrap()
            .settings;
        let resolved = resolve(&settings, &timeline.sequence, 1.0, &[]);
        FrozenExport {
            timeline,
            settings,
            resolved,
            range: (Flicks::ZERO, Flicks::from_seconds(1)),
            subtitles: None,
        }
    }

    fn add(queue: &ExportQueue, name: &str) -> String {
        queue
            .add(
                name.into(),
                format!("/bobine-test-absent/{name}.wav"),
                job(),
            )
            .id
    }

    fn done() -> ExportStatus {
        ExportStatus::Done {
            path: String::new(),
            seconds: 1.0,
        }
    }

    fn status_of(queue: &ExportQueue, id: &str) -> ExportStatus {
        queue
            .tasks()
            .into_iter()
            .find(|t| t.id == id)
            .unwrap()
            .status
    }

    #[test]
    fn les_taches_passent_une_par_une_dans_l_ordre_d_ajout() {
        let queue = ExportQueue::default();
        let (a, b, c) = (add(&queue, "a"), add(&queue, "b"), add(&queue, "c"));
        assert_eq!(queue.start_next().unwrap().id, a);
        assert!(queue.start_next().is_none(), "une seule tâche à la fois");
        queue.set_status(&a, done());
        assert_eq!(queue.start_next().unwrap().id, b);
        queue.set_status(&b, done());
        assert_eq!(queue.start_next().unwrap().id, c);
        queue.set_status(&c, done());
        assert!(queue.start_next().is_none());
        assert_eq!(queue.pending_count(), 0);
    }

    #[test]
    fn une_tache_dit_a_l_ui_la_plage_figee_qu_elle_rend() {
        let queue = ExportQueue::default();
        let id = add(&queue, "a");
        let task = queue.tasks().into_iter().find(|t| t.id == id).unwrap();
        assert_eq!(task.range.start, Flicks::ZERO);
        assert_eq!(task.range.end, Flicks::from_seconds(1));
    }

    #[test]
    fn une_tache_en_attente_se_retire_mais_pas_celle_qui_encode() {
        let queue = ExportQueue::default();
        let (a, b, c) = (add(&queue, "a"), add(&queue, "b"), add(&queue, "c"));
        queue.start_next().unwrap();
        assert!(!queue.remove(&a), "la tâche en cours reste");
        assert!(queue.remove(&b));
        let ids: Vec<String> = queue.tasks().into_iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![a, c]);
    }

    #[test]
    fn annuler_la_tache_en_cours_laisse_demarrer_la_suivante() {
        let queue = ExportQueue::default();
        let (a, b) = (add(&queue, "a"), add(&queue, "b"));
        let started = queue.start_next().unwrap();
        queue.cancel(&a);
        assert!(started.cancel.load(Ordering::SeqCst), "signal d'arrêt");
        // Le thread d'export constate l'arrêt, marque la tâche annulée, puis la file avance.
        queue.set_status(&a, ExportStatus::Cancelled);
        assert_eq!(queue.start_next().unwrap().id, b);
    }

    #[test]
    fn annuler_une_tache_en_attente_la_saute_sans_toucher_aux_autres() {
        let queue = ExportQueue::default();
        let (a, b, c) = (add(&queue, "a"), add(&queue, "b"), add(&queue, "c"));
        queue.cancel(&b);
        assert_eq!(status_of(&queue, &b), ExportStatus::Cancelled);
        assert_eq!(queue.start_next().unwrap().id, a);
        queue.set_status(&a, done());
        assert_eq!(queue.start_next().unwrap().id, c);
    }

    #[test]
    fn une_tache_echouee_ne_bloque_pas_la_file_et_garde_sa_raison() {
        let queue = ExportQueue::default();
        let (a, b) = (add(&queue, "a"), add(&queue, "b"));
        queue.start_next().unwrap();
        queue.set_status(
            &a,
            ExportStatus::Failed {
                message: "disque plein".into(),
            },
        );
        assert_eq!(queue.start_next().unwrap().id, b);
        assert_eq!(
            status_of(&queue, &a),
            ExportStatus::Failed {
                message: "disque plein".into()
            }
        );
    }

    #[test]
    fn une_tache_terminee_ne_change_plus_de_statut() {
        let queue = ExportQueue::default();
        let a = add(&queue, "a");
        queue.start_next().unwrap();
        queue.set_status(&a, ExportStatus::Cancelled);
        queue.set_status(&a, done());
        assert_eq!(status_of(&queue, &a), ExportStatus::Cancelled);
    }

    #[test]
    fn deux_taches_ne_visent_jamais_le_meme_fichier() {
        let queue = ExportQueue::default();
        let first = queue.add("a".into(), "/bobine-test-absent/film.wav".into(), job());
        let second = queue.add("b".into(), "/bobine-test-absent/film.wav".into(), job());
        assert_eq!(first.path, "/bobine-test-absent/film.wav");
        assert_eq!(second.path, "/bobine-test-absent/film (2).wav");
    }

    #[test]
    fn le_nombre_d_exports_perdus_compte_les_taches_en_cours_et_en_attente() {
        let queue = ExportQueue::default();
        let a = add(&queue, "a");
        add(&queue, "b");
        add(&queue, "c");
        queue.start_next().unwrap();
        assert_eq!(queue.pending_count(), 3);
        queue.set_status(&a, done());
        assert_eq!(queue.pending_count(), 2);
        queue.clear_finished();
        assert_eq!(queue.tasks().len(), 2);
    }
}
