//! Fermeture sûre (US-1.2). Quitter (croix de la fenêtre, Cmd+Q, menu) vide d'abord la copie de
//! secours (`recovery::flush` attend l'écriture en cours), puis ne demande confirmation que si un
//! export ou une analyse tourne. Aucune boîte « Enregistrer ? » : le projet est déjà en copie de secours.

use crate::export_queue::ExportQueue;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// Travaux dont l'arrêt brutal fait perdre quelque chose. Les noms sont des codes traduits par l'UI
/// (`quit.jobs.<code>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Job {
    Export,
    Transcription,
    Silences,
    Agent,
}

/// Compteurs des analyses qui n'ont pas d'état à elles (Bob, silences) et accord de l'utilisateur.
#[derive(Default)]
pub struct Work {
    silences: Arc<AtomicU32>,
    agent: Arc<AtomicU32>,
    /// L'utilisateur a confirmé : la fermeture suivante n'est plus retenue.
    confirmed: AtomicBool,
}

/// Compte un travail tant qu'il vit (RAII : le compteur redescend même sur erreur ou `panic`).
pub struct WorkGuard(Arc<AtomicU32>);

impl Drop for WorkGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn begin(counter: &Arc<AtomicU32>) -> WorkGuard {
    counter.fetch_add(1, Ordering::SeqCst);
    WorkGuard(counter.clone())
}

impl Work {
    pub fn begin_silences(&self) -> WorkGuard {
        begin(&self.silences)
    }

    pub fn begin_agent(&self) -> WorkGuard {
        begin(&self.agent)
    }
}

/// Fermer tout de suite, ou retenir la fermeture et demander confirmation (la liste dit pourquoi).
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Close,
    Ask(Vec<Job>),
}

/// Décision pure (testée) : on ne retient la fermeture que pour un travail en cours non confirmé.
pub fn decide(running: Vec<Job>, confirmed: bool) -> Decision {
    if running.is_empty() || confirmed {
        Decision::Close
    } else {
        Decision::Ask(running)
    }
}

fn running_jobs(app: &AppHandle) -> Vec<Job> {
    let work = app.state::<Work>();
    let mut jobs = Vec::new();
    if app.state::<ExportQueue>().is_running() {
        jobs.push(Job::Export);
    }
    if app.state::<crate::ai_tasks::AiState>().is_transcribing() {
        jobs.push(Job::Transcription);
    }
    if work.silences.load(Ordering::SeqCst) > 0 {
        jobs.push(Job::Silences);
    }
    if work.agent.load(Ordering::SeqCst) > 0 {
        jobs.push(Job::Agent);
    }
    jobs
}

/// Demande de fermeture à la fenêtre : `true` = la laisser faire. Vide la copie de secours dans tous les cas.
pub fn allow_close(app: &AppHandle) -> bool {
    crate::recovery::flush(app);
    let confirmed = app.state::<Work>().confirmed.load(Ordering::SeqCst);
    match decide(running_jobs(app), confirmed) {
        Decision::Close => true,
        Decision::Ask(jobs) => {
            // Exports en cours ou en attente : la file n'est pas écrite sur disque, ils seraient perdus.
            let exports = app.state::<ExportQueue>().pending_count() as u32;
            if let Err(e) = (QuitBlocked { jobs, exports }).emit(app) {
                tracing::warn!(error = %e, "fermeture retenue sans que l'UI le sache");
                // Sans dialogue possible, mieux vaut fermer que d'enfermer l'utilisateur.
                return true;
            }
            false
        }
    }
}

/// Émis quand la fermeture est retenue : l'UI affiche la confirmation.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct QuitBlocked {
    pub jobs: Vec<Job>,
    /// Exports abandonnés (en cours + en attente) si l'utilisateur quitte quand même.
    pub exports: u32,
}

/// « Quitter quand même » : l'utilisateur a confirmé, le travail en cours est abandonné.
#[tauri::command]
#[specta::specta]
pub fn confirm_quit(app: AppHandle) {
    app.state::<Work>().confirmed.store(true, Ordering::SeqCst);
    crate::recovery::flush(&app);
    app.exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sans_travail_en_cours_on_ferme_sans_rien_demander() {
        assert_eq!(decide(vec![], false), Decision::Close);
    }

    #[test]
    fn un_export_en_cours_retient_la_fermeture_et_la_nomme() {
        assert_eq!(
            decide(vec![Job::Export, Job::Agent], false),
            Decision::Ask(vec![Job::Export, Job::Agent])
        );
    }

    #[test]
    fn apres_confirmation_on_ferme_malgre_le_travail_en_cours() {
        assert_eq!(decide(vec![Job::Transcription], true), Decision::Close);
    }

    #[test]
    fn le_compteur_redescend_quand_le_travail_finit_meme_par_un_panic() {
        let work = Work::default();
        {
            let _agent = work.begin_agent();
            assert_eq!(work.agent.load(Ordering::SeqCst), 1);
        }
        assert_eq!(work.agent.load(Ordering::SeqCst), 0);
        let counter = work.silences.clone();
        let _ = std::panic::catch_unwind(move || {
            let _guard = begin(&counter);
            panic!("analyse plantée");
        });
        assert_eq!(work.silences.load(Ordering::SeqCst), 0);
    }
}
