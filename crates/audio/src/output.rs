//! Sortie audio (cpal) et horloge maître de la lecture.
//!
//! Principe : un thread de décodage pousse des échantillons dans une file ; le callback de la
//! carte son (appelé par le système, toutes les ~10 ms) les retire. L'horloge de lecture est le
//! nombre d'échantillons réellement envoyés à la carte : c'est la référence sur laquelle la
//! vidéo se cale (knowledge/03, « L'horloge maître est l'audio »).
//!
//! Le callback ne doit JAMAIS attendre : il utilise `try_lock`. Si la file est occupée à cet
//! instant précis, il joue du silence pour ce bloc (et le compte comme « underrun »).

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("no audio output device")]
    NoDevice,
    #[error("audio output error: {0}")]
    Backend(String),
}

/// État partagé entre le thread de l'app et le callback audio.
struct Shared {
    /// Échantillons entrelacés en attente, au format de la carte (fréquence, canaux).
    queue: Mutex<VecDeque<f32>>,
    /// Frames (1 frame = 1 échantillon par canal) réellement jouées depuis le dernier `reset`.
    played_frames: AtomicU64,
    underruns: AtomicU64,
    /// Latence de sortie mesurée par le callback, en microsecondes.
    latency_us: AtomicU64,
    /// Le flux a signalé une erreur (casque débranché, périphérique disparu) : il ne joue plus.
    lost: AtomicBool,
    paused: AtomicBool,
    stop: AtomicBool,
}

/// Sortie audio ouverte sur la carte par défaut. La fermer = la « drop ».
pub struct AudioOutput {
    shared: Arc<Shared>,
    sample_rate: u32,
    channels: u16,
    thread: Option<thread::JoinHandle<()>>,
}

impl AudioOutput {
    /// Ouvre la carte son par défaut, en pause.
    pub fn open() -> Result<AudioOutput, AudioError> {
        let shared = Arc::new(Shared {
            queue: Mutex::new(VecDeque::new()),
            played_frames: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            latency_us: AtomicU64::new(0),
            lost: AtomicBool::new(false),
            paused: AtomicBool::new(true),
            stop: AtomicBool::new(false),
        });
        // Un `cpal::Stream` ne peut pas changer de thread sur certains OS : on le crée et on
        // le garde dans un thread dédié, qui nous renvoie seulement le format obtenu.
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread_shared = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("audio-out".into())
            .spawn(move || run_stream(thread_shared, ready_tx))
            .map_err(|e| AudioError::Backend(e.to_string()))?;
        let (sample_rate, channels) = ready_rx
            .recv()
            .map_err(|_| AudioError::Backend("audio thread stopped".into()))??;
        tracing::info!(sample_rate, channels, "sortie audio ouverte");
        Ok(AudioOutput {
            shared,
            sample_rate,
            channels,
            thread: Some(thread),
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Ajoute des échantillons entrelacés (au format de la carte) à la file.
    pub fn push(&self, samples: &[f32]) {
        lock(&self.shared.queue).extend(samples.iter().copied());
    }

    /// Frames en attente (pas encore jouées). Sert à ne pas trop remplir la file.
    pub fn queued_frames(&self) -> usize {
        lock(&self.shared.queue).len() / usize::from(self.channels.max(1))
    }

    /// Frames jouées depuis le dernier `reset` : l'horloge de lecture.
    pub fn played_frames(&self) -> u64 {
        self.shared.played_frames.load(Ordering::Acquire)
    }

    /// Délai entre l'envoi d'un échantillon à la carte et le moment où on l'entend.
    pub fn output_latency(&self) -> std::time::Duration {
        std::time::Duration::from_micros(self.shared.latency_us.load(Ordering::Relaxed))
    }

    /// Le périphérique a disparu ou le flux est tombé en erreur : à rouvrir (`AudioOutput::open`).
    pub fn is_lost(&self) -> bool {
        self.shared.lost.load(Ordering::Acquire)
    }

    pub fn underruns(&self) -> u64 {
        self.shared.underruns.load(Ordering::Relaxed)
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Release);
    }

    /// Garde les `keep` premières frames de la file (le son sur le point d'être joué) et retire le
    /// reste, renvoyé entrelacé. L'horloge ne bouge pas : sert à remixer après une modification
    /// du projet sans attendre que l'ancien son en attente soit joué.
    pub fn truncate_queue(&self, keep: usize) -> Vec<f32> {
        let mut queue = lock(&self.shared.queue);
        let keep = (keep * usize::from(self.channels.max(1))).min(queue.len());
        queue.split_off(keep).into()
    }

    /// Vide la file et remet l'horloge à zéro (ouverture d'un média, seek).
    pub fn reset(&self) {
        lock(&self.shared.queue).clear();
        self.shared.played_frames.store(0, Ordering::Release);
    }
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

type Ready = mpsc::Sender<Result<(u32, u16), AudioError>>;

fn run_stream(shared: Arc<Shared>, ready: Ready) {
    let stream = match build_stream(&shared) {
        Ok((stream, rate, channels)) => {
            let _ = ready.send(Ok((rate, channels)));
            stream
        }
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    // Le thread dort jusqu'à la fermeture ; le système appelle le callback de son côté.
    while !shared.stop.load(Ordering::Acquire) {
        thread::park_timeout(std::time::Duration::from_millis(200));
    }
    drop(stream);
}

fn build_stream(shared: &Arc<Shared>) -> Result<(cpal::Stream, u32, u16), AudioError> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or(AudioError::NoDevice)?;
    let supported = device
        .default_output_config()
        .map_err(|e| AudioError::Backend(e.to_string()))?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let (rate, channels) = (config.sample_rate, config.channels);

    let flagged = Arc::clone(shared);
    let on_error = move |e: cpal::Error| {
        tracing::warn!(error = %e, "flux audio");
        flagged.lost.store(true, Ordering::Release);
    };
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, config, shared, on_error),
        cpal::SampleFormat::I16 => build::<i16>(&device, config, shared, on_error),
        cpal::SampleFormat::I32 => build::<i32>(&device, config, shared, on_error),
        cpal::SampleFormat::U16 => build::<u16>(&device, config, shared, on_error),
        other => {
            return Err(AudioError::Backend(format!(
                "unsupported sample format {other}"
            )));
        }
    }?;
    stream
        .play()
        .map_err(|e| AudioError::Backend(e.to_string()))?;
    Ok((stream, rate, channels))
}

/// Construit le flux pour le type d'échantillon de la carte. Nos échantillons sont en f32 ;
/// `FromSample` les convertit (en i16 par exemple) au dernier moment.
fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    shared: &Arc<Shared>,
    on_error: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, AudioError>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let channels = u64::from(config.channels.max(1));
    let shared = Arc::clone(shared);
    let rate = u64::from(config.sample_rate.max(1));
    let callback = move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
        // Latence = attente avant que ce bloc soit joué + durée du bloc lui-même.
        let ts = info.timestamp();
        let wait = ts.playback.duration_since(ts.callback).as_micros() as u64;
        let block = out.len() as u64 / channels * 1_000_000 / rate;
        shared.latency_us.store(wait + block, Ordering::Relaxed);
        let silence = T::from_sample(0.0f32);
        if shared.paused.load(Ordering::Acquire) {
            out.fill(silence);
            return;
        }
        let Ok(mut queue) = shared.queue.try_lock() else {
            out.fill(silence);
            shared.underruns.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let mut written = 0u64;
        for sample in out.iter_mut() {
            match queue.pop_front() {
                Some(v) => {
                    *sample = T::from_sample(v);
                    written += 1;
                }
                None => *sample = silence,
            }
        }
        drop(queue);
        if written < out.len() as u64 {
            shared.underruns.fetch_add(1, Ordering::Relaxed);
        }
        shared
            .played_frames
            .fetch_add(written / channels, Ordering::AcqRel);
    };
    device
        .build_output_stream(config, callback, on_error, None)
        .map_err(|e| AudioError::Backend(e.to_string()))
}
