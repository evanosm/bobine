//! Tâches de fond par média (knowledge/03, « Import ») : après l'import, chaque média est
//! analysé (probe complet), reçoit un proxy si nécessaire, et son son est analysé
//! (waveform + loudness). L'import ne bloque jamais : le média est utilisable dès le probe,
//! la lecture passe sur le proxy dès qu'il est prêt.
//!
//! Résultats en cache sur disque, indexés par l'empreinte du fichier (`fingerprint`) :
//! un média déplacé ou réimporté retrouve son proxy et ses analyses.
//!
//! ```text
//!  <cache>/media/<empreinte>.proxy.mov          (proxy MJPEG, Windows et Linux)
//!  <cache>/media/<empreinte>.proxy-prores.mov   (proxy ProRes 422 Proxy, macOS, 0.3)
//!  <cache>/media/<empreinte>.audio<n>.json   (waveform + loudness du flux audio n)
//! ```
//!
//! Un seul thread de travail : les tâches passent les unes après les autres, pour ne pas
//! disputer le CPU et le décodeur matériel à la lecture.

use editor_core::ids::MediaId;
use editor_core::model::{MediaKind, Project};
use editor_media::{
    AudioAnalysis, ColorInfo, DEFAULT_PROXY_HEIGHT, ProbeInfo, ProxyCodec, ProxyPolicy,
    analyze_audio, generate_proxy, probe, proxy_wanted,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// État d'une tâche, affiché par le panneau Médias (M3) sous forme de badge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TaskState {
    /// Rien à faire (pas de proxy pour une source 1080p en mode Auto, pas de son…).
    NotNeeded,
    Pending,
    Running {
        progress: f32,
    },
    Ready,
    Failed {
        message: String,
    },
}

/// Ce que l'UI doit savoir d'un média, en plus du projet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MediaStatus {
    pub media: MediaId,
    /// Badges : cadence variable, HDR converti, rotation, décodage logiciel…
    pub variable_frame_rate: bool,
    pub hdr: bool,
    pub rotation_degrees: i32,
    pub proxy: TaskState,
    pub audio_analysis: TaskState,
}

/// Événement vers l'UI : l'état des tâches de fond a changé.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct MediaStatusChanged {
    pub statuses: Vec<MediaStatus>,
}

/// Un proxy prêt à être lu à la place de l'original.
#[derive(Debug, Clone, PartialEq)]
pub struct ProxySource {
    pub path: PathBuf,
    /// Métadonnées de l'original : le proxy ne les porte pas (sa plage, complète en MJPEG,
    /// limitée en ProRes, est lue dans le fichier ; la matrice, la courbe HDR et la rotation
    /// sont celles-ci).
    pub color: ColorInfo,
    pub rotation_degrees: i32,
    /// MJPEG (décodé en logiciel) ou ProRes (décodé par VideoToolbox sous macOS).
    pub codec: ProxyCodec,
}

/// Modifie le statut d'un média (fonction passée aux étapes de travail).
type Update<'a> = &'a dyn Fn(&MediaId, &dyn Fn(&mut MediaStatus));

struct Job {
    media: MediaId,
    path: PathBuf,
    fingerprint: String,
    audio_streams: u32,
}

#[derive(Default)]
struct State {
    statuses: HashMap<MediaId, MediaStatus>,
    proxies: HashMap<MediaId, ProxySource>,
    /// Média → empreinte, pour retrouver les analyses en cache.
    fingerprints: HashMap<MediaId, String>,
    scheduled: HashSet<MediaId>,
    policy: ProxyPolicy,
}

/// Appelé quand quelque chose change : statuts (pour l'UI), proxy prêt (pour le lecteur).
pub type Notify = Arc<dyn Fn(Vec<MediaStatus>, bool) + Send + Sync>;

pub struct MediaTasks {
    state: Arc<Mutex<State>>,
    jobs: Sender<Job>,
    cache_dir: PathBuf,
}

fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl MediaTasks {
    pub fn new(cache_dir: PathBuf, notify: Notify) -> MediaTasks {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = mpsc::channel();
        let (worker_state, worker_dir) = (Arc::clone(&state), cache_dir.clone());
        let spawned = std::thread::Builder::new()
            .name("media-tasks".into())
            .spawn(move || run(rx, worker_state, worker_dir, notify));
        if let Err(e) = spawned {
            tracing::error!(error = %e, "impossible de lancer les tâches de fond");
        }
        MediaTasks {
            state,
            jobs: tx,
            cache_dir,
        }
    }

    /// Programme les tâches des médias analysés et pas encore traités.
    pub fn ensure(&self, project: &Project) {
        let mut state = lock(&self.state);
        for asset in project.media.iter() {
            let Some(info) = &asset.info else {
                continue; // probe pas encore terminé
            };
            if state.scheduled.contains(&asset.id) {
                continue;
            }
            state.scheduled.insert(asset.id.clone());
            state
                .fingerprints
                .insert(asset.id.clone(), asset.fingerprint.clone());
            let audio_streams = match info.kind {
                MediaKind::Image => 0,
                _ => info.audio_streams,
            };
            state.statuses.insert(
                asset.id.clone(),
                MediaStatus {
                    media: asset.id.clone(),
                    variable_frame_rate: false,
                    hdr: false,
                    rotation_degrees: 0,
                    proxy: TaskState::Pending,
                    audio_analysis: if audio_streams > 0 {
                        TaskState::Pending
                    } else {
                        TaskState::NotNeeded
                    },
                },
            );
            let _ = self.jobs.send(Job {
                media: asset.id.clone(),
                path: PathBuf::from(&asset.path),
                fingerprint: asset.fingerprint.clone(),
                audio_streams,
            });
        }
    }

    /// Change la règle de génération des proxys. Les médias déjà traités sont réexaminés
    /// (un média sans proxy en Auto peut en recevoir un en Toujours).
    pub fn set_policy(&self, policy: ProxyPolicy, project: &Project) {
        {
            let mut state = lock(&self.state);
            state.policy = policy;
            state.scheduled.clear();
        }
        self.ensure(project);
    }

    pub fn proxies(&self) -> HashMap<MediaId, ProxySource> {
        lock(&self.state).proxies.clone()
    }

    pub fn statuses(&self) -> Vec<MediaStatus> {
        let mut statuses: Vec<MediaStatus> = lock(&self.state).statuses.values().cloned().collect();
        statuses.sort_by(|a, b| a.media.0.cmp(&b.media.0));
        statuses
    }

    /// Waveform et loudness du flux audio `stream` d'un média, s'ils sont prêts.
    pub fn audio_analysis(&self, media: &MediaId, stream: u32) -> Option<AudioAnalysis> {
        let fingerprint = lock(&self.state).fingerprints.get(media)?.clone();
        read_analysis(&analysis_path(&self.cache_dir, &fingerprint, stream))
    }
}

fn proxy_path(dir: &Path, fingerprint: &str, codec: ProxyCodec) -> PathBuf {
    dir.join(format!("{}.{}", file_key(fingerprint), codec.file_suffix()))
}

/// Proxy à lire : celui du codec de la plateforme, sinon un proxy MJPEG déjà en cache (jamais
/// régénéré de force), sinon `None` (à générer dans le codec de la plateforme).
fn existing_proxy(dir: &Path, fingerprint: &str) -> Option<(PathBuf, ProxyCodec)> {
    [ProxyCodec::for_this_platform(), ProxyCodec::Mjpeg]
        .into_iter()
        .map(|codec| (proxy_path(dir, fingerprint, codec), codec))
        .find(|(path, _)| path.exists())
}

fn analysis_path(dir: &Path, fingerprint: &str, stream: u32) -> PathBuf {
    dir.join(format!("{}.audio{stream}.json", file_key(fingerprint)))
}

/// L'empreinte sert de nom de fichier : on n'y garde que des caractères sûrs.
pub(crate) fn file_key(fingerprint: &str) -> String {
    fingerprint
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn read_analysis(path: &Path) -> Option<AudioAnalysis> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Boucle du thread de travail.
fn run(jobs: Receiver<Job>, state: Arc<Mutex<State>>, dir: PathBuf, notify: Notify) {
    if let Err(e) = std::fs::create_dir_all(&dir) {
        tracing::error!(error = %e, dir = %dir.display(), "cache média inaccessible");
    }
    let publish = |proxy_ready: bool| {
        let mut statuses: Vec<MediaStatus> = lock(&state).statuses.values().cloned().collect();
        statuses.sort_by(|a, b| a.media.0.cmp(&b.media.0));
        notify(statuses, proxy_ready);
    };
    let update = |media: &MediaId, change: &dyn Fn(&mut MediaStatus)| {
        if let Some(status) = lock(&state).statuses.get_mut(media) {
            change(status);
        }
    };

    while let Ok(job) = jobs.recv() {
        let info = match probe(&job.path) {
            Ok(info) => info,
            Err(e) => {
                let message = e.to_string();
                update(&job.media, &|s| {
                    s.proxy = TaskState::Failed {
                        message: message.clone(),
                    };
                    s.audio_analysis = TaskState::NotNeeded;
                });
                publish(false);
                continue;
            }
        };
        if let Some(video) = &info.video {
            update(&job.media, &|s| {
                s.variable_frame_rate = video.variable_frame_rate;
                s.hdr = video.hdr;
                s.rotation_degrees = video.rotation_degrees;
            });
        }
        let policy = lock(&state).policy;
        let proxy_ready = make_proxy(&job, &info, policy, &dir, &state, &update, &publish);
        publish(proxy_ready);
        analyze(&job, &dir, &update, &publish);
        publish(false);
    }
}

/// Génère (ou retrouve en cache) le proxy du média. Renvoie `true` s'il vient d'être prêt.
fn make_proxy(
    job: &Job,
    info: &ProbeInfo,
    policy: ProxyPolicy,
    dir: &Path,
    state: &Mutex<State>,
    update: Update<'_>,
    publish: &dyn Fn(bool),
) -> bool {
    let Some(video) = info.video.as_ref().filter(|_| proxy_wanted(info, policy)) else {
        update(&job.media, &|s| s.proxy = TaskState::NotNeeded);
        lock(state).proxies.remove(&job.media);
        return false;
    };
    let existing = existing_proxy(dir, &job.fingerprint);
    let (path, codec) = existing.clone().unwrap_or_else(|| {
        let codec = ProxyCodec::for_this_platform();
        (proxy_path(dir, &job.fingerprint, codec), codec)
    });
    if existing.is_none() {
        update(&job.media, &|s| {
            s.proxy = TaskState::Running { progress: 0.0 }
        });
        publish(false);
        let started = Instant::now();
        let mut last_publish = Instant::now();
        let mut on_progress = |progress: f32| {
            update(&job.media, &|s| s.proxy = TaskState::Running { progress });
            // L'UI n'a pas besoin de plus de 4 mises à jour par seconde.
            if last_publish.elapsed() > Duration::from_millis(250) {
                last_publish = Instant::now();
                publish(false);
            }
        };
        let result = generate_proxy(
            &job.path,
            &path,
            DEFAULT_PROXY_HEIGHT,
            codec,
            &mut on_progress,
            &|| false,
        );
        if let Err(e) = result {
            tracing::warn!(error = %e, path = %job.path.display(), "proxy impossible");
            let message = e.to_string();
            update(&job.media, &|s| {
                s.proxy = TaskState::Failed {
                    message: message.clone(),
                };
            });
            return false;
        }
        tracing::info!(
            path = %job.path.display(),
            seconds = started.elapsed().as_secs_f64(),
            codec = ?codec,
            "proxy généré"
        );
    }
    lock(state).proxies.insert(
        job.media.clone(),
        ProxySource {
            path,
            color: video.color,
            rotation_degrees: video.rotation_degrees,
            codec,
        },
    );
    update(&job.media, &|s| s.proxy = TaskState::Ready);
    true
}

/// Waveform et loudness de chaque flux audio (ou retrouvés en cache).
fn analyze(job: &Job, dir: &Path, update: Update<'_>, publish: &dyn Fn(bool)) {
    if job.audio_streams == 0 {
        return;
    }
    for stream in 0..job.audio_streams {
        let path = analysis_path(dir, &job.fingerprint, stream);
        if read_analysis(&path).is_some() {
            continue;
        }
        let base = stream as f32 / job.audio_streams as f32;
        let share = 1.0 / job.audio_streams as f32;
        let mut last_publish = Instant::now();
        let mut on_progress = |p: f32| {
            let progress = base + p * share;
            update(&job.media, &|s| {
                s.audio_analysis = TaskState::Running { progress };
            });
            if last_publish.elapsed() > Duration::from_millis(250) {
                last_publish = Instant::now();
                publish(false);
            }
        };
        let saved = analyze_audio(&job.path, stream as usize, &mut on_progress, &|| false)
            .map_err(|e| e.to_string())
            .and_then(|analysis| {
                let json = serde_json::to_string(&analysis).map_err(|e| e.to_string())?;
                // Écriture atomique : fichier temporaire puis renommage.
                let partial = path.with_extension("json.part");
                std::fs::write(&partial, json).map_err(|e| e.to_string())?;
                std::fs::rename(&partial, &path).map_err(|e| e.to_string())
            });
        if let Err(message) = saved {
            tracing::warn!(error = %message, "analyse audio impossible");
            update(&job.media, &|s| {
                s.audio_analysis = TaskState::Failed {
                    message: message.clone(),
                };
            });
            return;
        }
    }
    update(&job.media, &|s| s.audio_analysis = TaskState::Ready);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fingerprint_becomes_a_safe_file_name() {
        assert_eq!(file_key("123-abc/../x"), "123-abc____x");
    }

    #[test]
    fn each_audio_stream_has_its_own_analysis_file() {
        let dir = Path::new("cache");
        assert_ne!(analysis_path(dir, "fp", 0), analysis_path(dir, "fp", 1));
    }
}
