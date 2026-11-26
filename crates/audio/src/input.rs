//! Entrée micro (V2, dictée à l'agent) : ouverte SEULEMENT pendant l'écoute, fermée dès
//! qu'on la lâche (`drop`). Les échantillons restent en mémoire : rien n'est écrit sur le
//! disque ni envoyé sur le réseau.
//!
//! Même principe que la sortie : le flux cpal vit dans un thread dédié (il ne peut pas
//! changer de thread sur certains OS) ; le callback du système ajoute les échantillons à un
//! tampon partagé, avec `try_lock` pour ne jamais attendre.

use crate::output::AudioError;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

/// Au plus 2 minutes d'écoute gardées (au-delà, les plus anciennes sont ignorées) : une
/// commande vocale est courte, et le mode mains libres ne doit pas remplir la mémoire.
const MAX_SECONDS: usize = 120;

struct Shared {
    /// Échantillons entrelacés reçus depuis l'ouverture.
    samples: Mutex<Vec<f32>>,
    /// Échantillons du dernier bloc, pour le vumètre (partagé avec `level_source`).
    last_block: Arc<Mutex<Vec<f32>>>,
    stop: AtomicBool,
}

/// Le micro par défaut, ouvert. Le fermer = le « drop ».
pub struct AudioInput {
    shared: Arc<Shared>,
    sample_rate: u32,
    channels: u16,
    thread: Option<thread::JoinHandle<()>>,
}

impl AudioInput {
    /// Ouvre le micro par défaut et commence à enregistrer.
    pub fn open() -> Result<AudioInput, AudioError> {
        let shared = Arc::new(Shared {
            samples: Mutex::new(Vec::new()),
            last_block: Arc::new(Mutex::new(Vec::new())),
            stop: AtomicBool::new(false),
        });
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread_shared = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("audio-in".into())
            .spawn(move || run_stream(thread_shared, ready_tx))
            .map_err(|e| AudioError::Backend(e.to_string()))?;
        let (sample_rate, channels) = ready_rx
            .recv()
            .map_err(|_| AudioError::Backend("microphone thread stopped".into()))??;
        tracing::info!(sample_rate, channels, "micro ouvert");
        Ok(AudioInput {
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

    /// Le dernier bloc reçu, lisible depuis un autre thread (vumètre) : `Arc` = pointeur
    /// partagé, le tampon vit tant qu'un des deux le garde.
    pub fn level_source(&self) -> Arc<Mutex<Vec<f32>>> {
        Arc::clone(&self.shared.last_block)
    }

    /// Ferme le micro et rend tout ce qui a été enregistré (entrelacé).
    pub fn finish(mut self) -> Vec<f32> {
        self.close();
        std::mem::take(&mut *lock(&self.shared.samples))
    }

    fn close(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
            tracing::info!("micro fermé");
        }
    }
}

impl Drop for AudioInput {
    fn drop(&mut self) {
        self.close();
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
    while !shared.stop.load(Ordering::Acquire) {
        thread::park_timeout(std::time::Duration::from_millis(200));
    }
    // Fermer le flux libère le micro (l'indicateur du système s'éteint).
    drop(stream);
}

fn build_stream(shared: &Arc<Shared>) -> Result<(cpal::Stream, u32, u16), AudioError> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or(AudioError::NoDevice)?;
    let supported = device
        .default_input_config()
        .map_err(|e| AudioError::Backend(e.to_string()))?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let (rate, channels) = (config.sample_rate, config.channels);
    let on_error = |e: cpal::Error| tracing::warn!(error = %e, "flux micro");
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

/// Construit le flux pour le type d'échantillon du micro ; tout est converti en f32.
fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    shared: &Arc<Shared>,
    on_error: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, AudioError>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let shared = Arc::clone(shared);
    let max = MAX_SECONDS * config.sample_rate as usize * usize::from(config.channels.max(1));
    let callback = move |input: &[T], _: &cpal::InputCallbackInfo| {
        // `FromSample` : conversion vers f32 dans [-1, 1], quel que soit le format du micro.
        let block: Vec<f32> = input
            .iter()
            .map(|s| <f32 as cpal::FromSample<T>>::from_sample_(*s))
            .collect();
        if let Ok(mut samples) = shared.samples.try_lock()
            && samples.len() + block.len() <= max
        {
            samples.extend_from_slice(&block);
        }
        if let Ok(mut last) = shared.last_block.try_lock() {
            *last = block;
        }
    };
    device
        .build_input_stream(config, callback, on_error, None)
        .map_err(|e| AudioError::Backend(e.to_string()))
}
