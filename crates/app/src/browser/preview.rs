//! Préécoute du panneau Fichiers (0.3) : un son joué sans l'importer, sur une sortie audio à
//! part (volume séparé de la lecture du montage).
//!
//! Choix : décodage par `editor-media` (FFmpeg, `open_input` : fichiers locaux seulement) et
//! sortie `editor-audio` (cpal), comme le lecteur. Tous les formats que Bobine importe sont
//! donc écoutables (AIFF, CAF, Opus, WMA… que les WebView ne lisent pas toutes), et la WebView
//! n'a aucun accès au disque (pas de protocole d'asset à ouvrir).
//!
//! Un thread `browser-preview` possède la sortie et le décodeur ; l'UI lui envoie des ordres
//! et lit la position. La sortie se ferme après 30 s sans écoute.

use editor_audio::AudioOutput;
use editor_media::AudioDecoder;
use serde::Serialize;
use specta::Type;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// File gardée pleine : courte, pour qu'un changement de volume ou un arrêt s'entende vite.
const QUEUE_SECONDS: f64 = 0.15;
const IDLE_CLOSE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Type)]
pub struct PreviewStatus {
    /// Fichier en cours d'écoute, `None` à l'arrêt.
    pub path: Option<String>,
    /// Position entendue, en millisecondes depuis le début du fichier.
    pub position_ms: u64,
    pub duration_ms: u64,
    /// La lecture n'a pas pu démarrer (fichier illisible, pas de carte son).
    pub failed: bool,
}

enum Order {
    Play { path: PathBuf, from_ms: u64 },
    Stop,
    Volume(f32),
}

pub struct Preview {
    orders: Mutex<Sender<Order>>,
    status: Arc<Mutex<PreviewStatus>>,
}

impl Default for Preview {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(PreviewStatus::default()));
        let thread_status = Arc::clone(&status);
        let spawned = std::thread::Builder::new()
            .name("browser-preview".into())
            .spawn(move || run(rx, thread_status));
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "préécoute indisponible");
        }
        Preview {
            orders: Mutex::new(tx),
            status,
        }
    }
}

impl Preview {
    pub fn play(&self, path: PathBuf, from_ms: u64) {
        self.send(Order::Play { path, from_ms });
    }

    pub fn stop(&self) {
        self.send(Order::Stop);
    }

    /// `percent` de 0 à 100.
    pub fn set_volume(&self, percent: u32) {
        self.send(Order::Volume(percent.min(100) as f32 / 100.0));
    }

    pub fn status(&self) -> PreviewStatus {
        lock(&self.status).clone()
    }

    fn send(&self, order: Order) {
        // Thread arrêté (impossible en pratique) : la préécoute se tait, rien d'autre.
        let _ = lock(&self.orders).send(order);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// Ce qui joue en ce moment.
struct Playing {
    path: String,
    decoder: AudioDecoder,
    from_ms: u64,
    duration_ms: u64,
    /// Le décodeur a tout donné : on attend que la file se vide.
    drained: bool,
}

fn run(orders: Receiver<Order>, status: Arc<Mutex<PreviewStatus>>) {
    let mut output: Option<AudioOutput> = None;
    let mut playing: Option<Playing> = None;
    let mut volume = 0.8_f32;
    let mut last_use = Instant::now();
    loop {
        // Pendant l'écoute, on se réveille souvent pour garder la file pleine.
        let wait = if playing.is_some() {
            Duration::from_millis(10)
        } else {
            Duration::from_millis(500)
        };
        match orders.recv_timeout(wait) {
            Ok(Order::Play { path, from_ms }) => {
                last_use = Instant::now();
                playing = None;
                if output.is_none() {
                    output = AudioOutput::open()
                        .map_err(|e| tracing::warn!(error = %e, "sortie de préécoute"))
                        .ok();
                }
                match (&output, start(&path, from_ms, output.as_ref())) {
                    (Some(out), Some(started)) => {
                        out.reset();
                        out.set_paused(false);
                        *lock(&status) = PreviewStatus {
                            path: Some(started.path.clone()),
                            position_ms: from_ms,
                            duration_ms: started.duration_ms,
                            failed: false,
                        };
                        playing = Some(started);
                    }
                    _ => {
                        *lock(&status) = PreviewStatus {
                            failed: true,
                            ..PreviewStatus::default()
                        };
                    }
                }
            }
            Ok(Order::Stop) => {
                if let Some(out) = &output {
                    out.set_paused(true);
                    out.reset();
                }
                playing = None;
                *lock(&status) = PreviewStatus::default();
            }
            Ok(Order::Volume(v)) => volume = v,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }

        let (Some(out), Some(current)) = (&output, &mut playing) else {
            if playing.is_none() && output.is_some() && last_use.elapsed() > IDLE_CLOSE {
                output = None;
            }
            continue;
        };
        last_use = Instant::now();
        let rate = out.sample_rate();
        let target = (f64::from(rate) * QUEUE_SECONDS) as usize;
        while !current.drained && out.queued_frames() < target {
            match current.decoder.next_chunk() {
                Ok(Some(mut chunk)) => {
                    for s in &mut chunk.samples {
                        *s *= volume;
                    }
                    out.push(&chunk.samples);
                }
                Ok(None) | Err(_) => current.drained = true,
            }
        }
        // Position entendue = début + frames jouées, moins la latence de la carte.
        let latency_ms = out.output_latency().as_millis() as u64;
        let played_ms = out.played_frames() * 1000 / u64::from(rate.max(1));
        let position_ms = (current.from_ms + played_ms)
            .saturating_sub(latency_ms)
            .min(current.duration_ms.max(current.from_ms));
        if current.drained && out.queued_frames() == 0 {
            out.set_paused(true);
            playing = None;
            *lock(&status) = PreviewStatus::default();
            continue;
        }
        let mut shown = lock(&status);
        if shown.path.as_deref() == Some(current.path.as_str()) {
            shown.position_ms = position_ms;
        }
    }
}

fn start(path: &std::path::Path, from_ms: u64, output: Option<&AudioOutput>) -> Option<Playing> {
    let out = output?;
    let duration_ms = editor_media::probe(path)
        .ok()
        .map_or(0, |info| super::meta::flicks_to_ms(info.duration));
    let mut decoder = AudioDecoder::open(path, 0, out.sample_rate(), out.channels())
        .map_err(|e| tracing::debug!(error = %e, "préécoute impossible"))
        .ok()?;
    if from_ms > 0 {
        decoder.seek(super::meta::ms_to_flicks(from_ms)).ok()?;
    }
    Some(Playing {
        path: path.to_string_lossy().into_owned(),
        decoder,
        from_ms,
        duration_ms,
        drained: false,
    })
}
