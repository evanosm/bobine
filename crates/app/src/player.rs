//! Lecture de la séquence (M2) : ce qu'on voit et entend suit le projet, à l'instant t.
//!
//! ```text
//!  projet ──(Timeline)──► thread rendu ──► pool de décodeurs (un thread par clip)
//!                            │    ▲              │ frames horodatées en temps de timeline
//!                            │    └──────────────┘
//!                            ├──► compositing wgpu (calques, transform, opacité) ──► écran
//!                            └──► thread mixeur ──► carte son ──► horloge maître
//! ```
//!
//! La carte son donne l'heure : la position de lecture est le nombre d'échantillons de la
//! timeline réellement joués (knowledge/03). Sans carte son, horloge murale.

use crate::frame_cache::DEFAULT_BUDGET_BYTES;
use crate::graphics_layers::{GraphicLayers, LayerSize, Upload};
use crate::mixer::{MixMessage, Mixer};
use crate::playback_quality::{self, AdaptiveScale, PlaybackQuality};
use crate::timeline::Timeline;
use crate::video_pool::{ClipFrame, VideoPool};
use crate::viewer_webview::{Frames, WebviewStats};
use editor_audio::{AudioClock, AudioOutput};
use editor_core::Flicks;
use editor_core::playback::video_layers_measured;
use editor_media::PixelLayout;
use editor_render::{
    LayerDraw, LayerLook, Placement, SurfaceMaker, Viewer, ViewerSurface, ViewportRect, YuvFrame,
    next_layer_key,
};
use serde::Serialize;
use specta::Type;
// `Arc` = pointeur partagé entre threads ; `Mutex` = verrou pour modifier la donnée à plusieurs.
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Statistiques de lecture, lues par l'UI et par le bench.
#[derive(Debug, Clone, Default, Serialize, Type)]
pub struct PlaybackStats {
    pub playing: bool,
    pub ended: bool,
    pub position_seconds: f64,
    pub duration_seconds: f64,
    /// Calques composés à l'instant affiché.
    pub layers: u32,
    pub decoded_frames: u32,
    pub presented_frames: u32,
    /// Frames décodées mais jamais affichées parce qu'une frame plus récente était déjà due.
    pub dropped_frames: u32,
    /// Qualité de lecture choisie dans le viewer (0.3), et calques lus depuis un proxy.
    pub quality: PlaybackQuality,
    /// Fraction du cadre affiché composée pour la dernière image (1, 0,5 ou 0,25 par côté) :
    /// < 1 en lecture si la qualité est réduite (par Auto ou par l'utilisateur), 1 à l'arrêt.
    pub render_scale: f64,
    /// Changements de palier d'Auto depuis le lancement.
    pub scale_changes: u32,
    /// Budget d'une image en lecture (ms) : une image de la séquence, au moins 1/60 s.
    pub frame_budget_ms: f64,
    /// Images présentées plus de 1,5 budget après la précédente (saccade visible), en lecture.
    pub slow_frames: u32,
    /// Temps CPU d'une image en lecture (choix des frames, envois au GPU, encodage du
    /// compositing), sans l'attente de la surface : moyenne et maximum (ms).
    pub frame_cpu_ms_avg: f64,
    pub frame_cpu_ms_max: f64,
    /// Attente moyenne de la surface (VSync, et GPU s'il est en retard), en lecture (ms).
    pub acquire_ms_avg: f64,
    /// Images comptées dans ces moyennes.
    pub timed_frames: u32,
    pub use_proxies: bool,
    pub proxy_layers: u32,
    /// Mémoire du cache de frames (budget : 512 Mo).
    pub frame_cache_mb: f64,
    /// Délai du dernier seek jusqu'à l'affichage de la frame exacte sur tous les calques.
    pub last_seek_ms: f64,
    /// Le plus long de ces délais depuis le lancement (critère : < 50 ms avec proxys).
    pub max_seek_ms: f64,
    /// Plus grand écart entre l'horloge audio et l'instant de la frame affichée (synchro A/V
    /// vue par le moteur ; critère : < 1 frame, au début et après 5 min).
    pub max_av_offset_ms: f64,
    /// Frames affichées avec plus d'une frame de retard sur l'horloge (décodage trop lent).
    pub late_frames: u32,
    /// Images présentées à l'écran par seconde (rafraîchissements du viewer).
    pub display_fps: f64,
    /// Fréquence maximale de l'écran (120 en ProMotion), 0 si inconnue (budget calculé à 60 Hz).
    pub display_max_hz: f64,
    /// V3 : plus long temps passé à dessiner les textes d'une image (ms, CPU),
    /// depuis le lancement. Budget à 60 i/s : bien moins de 16,7 ms.
    pub graphics_max_ms: f64,
    /// Temps total de ces dessins (ms) et nombre d'images qui en ont demandé : moyenne.
    pub graphics_total_ms: f64,
    pub graphics_frames: u32,
    /// Accélération matérielle du décodeur (`d3d11va`, `videotoolbox`…), `None` = logiciel.
    pub hw_accel: Option<String>,
    pub gpu: String,
    /// `true` si la vidéo est calée sur l'audio (horloge maître), `false` = horloge murale.
    pub audio_clock: bool,
    /// Latence de sortie de la carte son, compensée par l'horloge.
    pub audio_latency_ms: f64,
    /// Blocs audio joués en silence faute d'échantillons prêts (craquements possibles).
    pub audio_underruns: u32,
    /// Viewer dans la webview (0.5-G, Linux ou `BOBINE_VIEWER_WEBVIEW=1`) : mesures du transport.
    /// `None` = surface wgpu. Sur ce chemin, `acquire_ms_avg` est l'attente de la relecture.
    pub webview: Option<WebviewStats>,
}

enum Message {
    Resize(u32, u32),
    Viewport(ViewportRect),
    View(Option<ViewportRect>, [f64; 3]),
    Timeline(Arc<Timeline>),
    Seek(Flicks),
    Quality(PlaybackQuality),
    /// Avant / après du nettoyage de la voix (US-7.2) : transmis au mixeur, lecture seulement.
    BypassCleanVoice(bool),
    /// Fréquence maximale de l'écran de la fenêtre (changement d'écran), `None` si inconnue.
    DisplayHz(Option<f64>),
    Play,
    Pause,
    /// Navette JKL : vitesse de lecture (1 = normale, négatif = en arrière).
    Rate(f64),
    /// Viewer détaché (0.3.3) : dessiner dans la surface d'une autre fenêtre ; la réponse dit
    /// si elle est acceptée (sinon le viewer reste dans la fenêtre principale).
    Detach(ViewerSurface, u32, u32, Sender<Result<(), String>>),
    /// Retour dans la fenêtre principale ; la réponse arrive une fois la surface libérée.
    Attach(Sender<()>),
    /// Nouvelle taille de la fenêtre du viewer détaché (pixels physiques).
    ResizeDetached(u32, u32),
    /// Chemin webview : l'image va à la fenêtre du viewer détaché (taille en pixels physiques).
    DetachToWebview(u32, u32, Sender<Result<(), String>>),
    /// Recomposer l'image courante (une webview neuve attend sa première image).
    Redraw,
    Shutdown,
}

/// Poignée vers le thread de rendu. Stockée dans l'état Tauri (`app.manage`).
pub struct Player {
    tx: Sender<Message>,
    stats: Arc<Mutex<PlaybackStats>>,
    /// Crée la surface de la fenêtre du viewer détaché sur le même GPU (thread principal).
    surfaces: SurfaceMaker,
    /// Chemin webview (0.5-G) : la boîte de la dernière image, lue par le protocole
    /// `bobine-viewer`. `None` = surface wgpu.
    webview: Option<Arc<Frames>>,
}

impl Player {
    /// Crée la surface GPU sur `window` (ou, chemin webview, un viewer sans surface) puis démarre
    /// le thread de rendu (et le mixeur).
    pub fn spawn(window: tauri::WebviewWindow) -> anyhow::Result<Player> {
        let size = window.inner_size()?;
        let display_hz = crate::display::max_refresh_hz();
        let (viewer, webview) = if crate::viewer_webview::enabled() {
            tracing::info!("viewer dessiné par la webview (sans surface wgpu)");
            let viewer = Viewer::for_webview(size.width, size.height)?;
            (viewer, Some(Frames::new()))
        } else {
            (Viewer::new(window, size.width, size.height)?, None)
        };
        let surfaces = viewer.surface_maker();
        let stats = Arc::new(Mutex::new(PlaybackStats {
            gpu: viewer.adapter_info().to_owned(),
            use_proxies: true,
            render_scale: 1.0,
            display_max_hz: display_hz.unwrap_or(0.0),
            ..Default::default()
        }));
        // Pas de carte son (machine sans sortie audio) : la lecture marche quand même,
        // muette, sur l'horloge murale.
        let audio = match AudioOutput::open() {
            Ok(output) => Some(Arc::new(output)),
            Err(e) => {
                tracing::warn!(error = %e, "pas de sortie audio, lecture muette");
                None
            }
        };
        let mixer = match &audio {
            Some(output) => Some(spawn_mixer(output)?),
            None => None,
        };
        let (tx, rx) = mpsc::channel();
        let thread_stats = Arc::clone(&stats);
        let thread_webview = webview.clone();
        thread::Builder::new()
            .name("render".into())
            .spawn(move || {
                RenderLoop::new(viewer, audio, mixer, rx, thread_stats, display_hz)
                    .with_webview(thread_webview)
                    .run()
            })?;
        Ok(Player {
            tx,
            stats,
            surfaces,
            webview,
        })
    }

    /// Chemin webview : la boîte de la dernière image (`None` = surface wgpu).
    pub fn webview_frames(&self) -> Option<Arc<Frames>> {
        self.webview.clone()
    }

    /// Recompose l'image courante (sans rien changer d'autre).
    pub fn redraw(&self) {
        let _ = self.tx.send(Message::Redraw);
    }

    /// Chemin webview : l'image part vers la fenêtre du viewer détaché. `reply` reçoit le verdict.
    pub fn detach_to_webview(&self, width: u32, height: u32, reply: Sender<Result<(), String>>) {
        if let Err(mpsc::SendError(Message::DetachToWebview(_, _, reply))) =
            self.tx.send(Message::DetachToWebview(width, height, reply))
        {
            let _ = reply.send(Err("player stopped".into()));
        }
    }

    /// Fabrique de la surface d'une autre fenêtre (viewer détaché).
    pub fn surface_maker(&self) -> &SurfaceMaker {
        &self.surfaces
    }

    /// Confie `surface` au thread de rendu. `reply` reçoit le verdict (refus = viewer rattaché).
    pub fn detach(
        &self,
        surface: ViewerSurface,
        width: u32,
        height: u32,
        reply: Sender<Result<(), String>>,
    ) {
        if let Err(mpsc::SendError(Message::Detach(_, _, _, reply))) =
            self.tx.send(Message::Detach(surface, width, height, reply))
        {
            let _ = reply.send(Err("player stopped".into()));
        }
    }

    /// Ramène l'image dans la fenêtre principale et attend (au plus `wait`) que la surface
    /// détachée soit libérée : appelé avant de détruire la fenêtre du viewer.
    pub fn attach(&self, wait: Duration) {
        let (reply, done) = mpsc::channel();
        if self.tx.send(Message::Attach(reply)).is_ok() && done.recv_timeout(wait).is_err() {
            tracing::warn!("le viewer n'a pas confirmé son retour dans la fenêtre principale");
        }
    }

    pub fn resize_detached(&self, width: u32, height: u32) {
        let _ = self.tx.send(Message::ResizeDetached(width, height));
    }

    // Les envois peuvent échouer seulement si le thread de rendu est arrêté : on ignore.
    pub fn resize(&self, width: u32, height: u32) {
        let _ = self.tx.send(Message::Resize(width, height));
    }
    pub fn set_viewport(&self, rect: ViewportRect) {
        let _ = self.tx.send(Message::Viewport(rect));
    }
    /// Zoom et déplacement du viewer (cadre choisi par l'UI) et couleur du fond.
    pub fn set_view(&self, frame: Option<ViewportRect>, background: [f64; 3]) {
        let _ = self.tx.send(Message::View(frame, background));
    }
    /// Le projet a changé : la lecture suit le nouvel état.
    pub fn set_timeline(&self, timeline: Timeline) {
        let _ = self.tx.send(Message::Timeline(Arc::new(timeline)));
    }
    pub fn seek(&self, time: Flicks) {
        let _ = self.tx.send(Message::Seek(time));
    }
    /// Qualité de lecture du viewer (Auto, Pleine, 1/2, 1/4).
    pub fn set_quality(&self, quality: PlaybackQuality) {
        let _ = self.tx.send(Message::Quality(quality));
    }
    /// Avant / après (US-7.2) : `true` tant que l'utilisateur écoute sans le nettoyage de la voix.
    pub fn set_clean_voice_bypass(&self, bypass: bool) {
        let _ = self.tx.send(Message::BypassCleanVoice(bypass));
    }
    pub fn play(&self) {
        let _ = self.tx.send(Message::Play);
    }
    pub fn pause(&self) {
        let _ = self.tx.send(Message::Pause);
    }
    /// Vitesse de la navette (JKL), bornée à ±16 ; 0 ou une valeur invalide = vitesse normale.
    pub fn set_rate(&self, rate: f64) {
        let rate = if rate.is_finite() && rate != 0.0 {
            rate.clamp(-16.0, 16.0)
        } else {
            1.0
        };
        let _ = self.tx.send(Message::Rate(rate));
    }
    /// Fréquence maximale de l'écran de la fenêtre (`display::max_refresh_hz`).
    pub fn set_display_hz(&self, hz: Option<f64>) {
        let _ = self.tx.send(Message::DisplayHz(hz));
    }
    pub fn shutdown(&self) {
        let _ = self.tx.send(Message::Shutdown);
    }

    pub fn stats(&self) -> PlaybackStats {
        let mut stats = lock(&self.stats).clone();
        stats.webview = self.webview.as_ref().map(|frames| frames.stats());
        stats
    }
}

/// Verrouille un mutex même si un thread a paniqué en le tenant (les stats restent lisibles).
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Horloge murale : convertit le temps écoulé en position. Sert sans carte son, et pour la
/// navette (JKL) : `rate` = vitesse (2 = deux fois plus vite, négatif = en arrière).
struct Clock {
    /// `Some` pendant la lecture : instant et position du dernier démarrage.
    running_since: Option<(Instant, Flicks)>,
    paused_at: Flicks,
    rate: f64,
}

impl Clock {
    /// Horloge à l'arrêt sur `at`, vitesse normale.
    fn stopped(at: Flicks) -> Clock {
        Clock {
            running_since: None,
            paused_at: at,
            rate: 1.0,
        }
    }
    fn now(&self) -> Flicks {
        match self.running_since {
            Some((instant, origin)) => {
                let elapsed = duration_to_flicks(instant.elapsed());
                origin + Flicks((elapsed.0 as f64 * self.rate).round() as i64)
            }
            None => self.paused_at,
        }
    }
    fn play(&mut self) {
        if self.running_since.is_none() {
            self.running_since = Some((Instant::now(), self.paused_at));
        }
    }
    fn pause(&mut self) {
        self.paused_at = self.now();
        self.running_since = None;
    }
    fn seek(&mut self, time: Flicks) {
        self.paused_at = time;
        if self.running_since.is_some() {
            self.running_since = Some((Instant::now(), time));
        }
    }
    /// Change de vitesse sans sauter : repart de la position courante.
    fn set_rate(&mut self, rate: f64) {
        let now = self.now();
        self.rate = rate;
        self.seek(now);
    }
}

/// Démarre le thread du mixeur sur cette sortie ; renvoie sa boîte aux lettres.
fn spawn_mixer(output: &Arc<AudioOutput>) -> std::io::Result<Sender<MixMessage>> {
    let (mix_tx, mix_rx) = mpsc::channel();
    let mixer = Mixer::new(Arc::clone(output));
    thread::Builder::new()
        .name("audio-mix".into())
        .spawn(move || mixer.run(mix_rx))?;
    Ok(mix_tx)
}

/// Surveille la sortie audio et dit quand la rouvrir (casque débranché, périphérique disparu). Sans cela
/// l'horloge, qui est le nombre de frames jouées, ne bouge plus et la lecture fige. Pur : l'heure est
/// passée en paramètre, pour être testé sans carte son.
struct AudioWatch {
    frames: u64,
    advanced_at: Instant,
    was_playing: bool,
    tried_at: Instant,
}

/// Une lecture dont la carte ne joue plus rien depuis ce délai est considérée perdue.
const AUDIO_STALL: Duration = Duration::from_secs(2);
/// Écart minimal entre deux ouvertures (énumérer les périphériques n'est pas gratuit).
const AUDIO_RETRY: Duration = Duration::from_secs(3);

impl AudioWatch {
    fn new(now: Instant) -> AudioWatch {
        AudioWatch {
            frames: 0,
            advanced_at: now,
            was_playing: false,
            tried_at: now,
        }
    }

    /// `lost` : le flux a signalé une erreur, ou il n'y a pas de sortie du tout. `playing` : la lecture
    /// attend du son de la carte. `frames` : frames jouées (se remet à 0 à chaque seek).
    fn should_reopen(&mut self, lost: bool, playing: bool, frames: u64, now: Instant) -> bool {
        // La boucle dort à l'arrêt : à la reprise, le délai de figement repart de zéro.
        if frames != self.frames || !playing || !self.was_playing {
            self.frames = frames;
            self.advanced_at = now;
        }
        self.was_playing = playing;
        let stalled = playing && now.duration_since(self.advanced_at) >= AUDIO_STALL;
        if !(lost || stalled) || now.duration_since(self.tried_at) < AUDIO_RETRY {
            return false;
        }
        self.tried_at = now;
        true
    }
}

/// L'horloge de la lecture : la carte son si elle existe, sinon l'horloge murale.
enum PlaybackClock {
    Wall(Clock),
    Audio {
        output: Arc<AudioOutput>,
        clock: AudioClock,
        playing: bool,
        /// Navette à une autre vitesse que 1 : horloge murale accélérée, carte son muette.
        shuttle: Option<Clock>,
    },
}

impl PlaybackClock {
    /// Horloge de la carte son si elle existe (en pause), sinon horloge murale.
    fn new(audio: Option<Arc<AudioOutput>>) -> PlaybackClock {
        match audio {
            Some(output) => {
                output.set_paused(true);
                PlaybackClock::Audio {
                    clock: AudioClock {
                        origin: Flicks::ZERO,
                        sample_rate: output.sample_rate(),
                        output_latency: Flicks::ZERO,
                    },
                    output,
                    playing: false,
                    shuttle: None,
                }
            }
            None => PlaybackClock::Wall(Clock::stopped(Flicks::ZERO)),
        }
    }

    fn now(&mut self) -> Flicks {
        match self {
            PlaybackClock::Wall(c) => c.now(),
            PlaybackClock::Audio {
                shuttle: Some(s), ..
            } => s.now(),
            PlaybackClock::Audio { output, clock, .. } => {
                clock.output_latency = duration_to_flicks(output.output_latency());
                clock.position(output.played_frames())
            }
        }
    }
    fn is_running(&self) -> bool {
        match self {
            PlaybackClock::Wall(c) => c.running_since.is_some(),
            PlaybackClock::Audio { playing, .. } => *playing,
        }
    }
    fn play(&mut self) {
        match self {
            PlaybackClock::Wall(c) => c.play(),
            PlaybackClock::Audio {
                output,
                playing,
                shuttle,
                ..
            } => {
                *playing = true;
                match shuttle {
                    Some(s) => s.play(),
                    None => output.set_paused(false),
                }
            }
        }
    }
    fn pause(&mut self) {
        match self {
            PlaybackClock::Wall(c) => c.pause(),
            PlaybackClock::Audio {
                output,
                playing,
                shuttle,
                ..
            } => {
                *playing = false;
                output.set_paused(true);
                if let Some(s) = shuttle {
                    s.pause();
                }
            }
        }
    }
    /// Repart de `time`. Le compteur de la carte repart de 0 : `origin` = `time`.
    fn seek(&mut self, time: Flicks) {
        match self {
            PlaybackClock::Wall(c) => c.seek(time),
            PlaybackClock::Audio {
                output,
                clock,
                shuttle,
                ..
            } => {
                output.reset();
                clock.origin = time;
                if let Some(s) = shuttle {
                    s.seek(time);
                }
            }
        }
    }
    /// Vitesse de la navette. Hors de 1, le son se tait (pas d'`atempo` en direct) et une
    /// horloge murale prend le relais ; à 1, la carte son redevient l'horloge maître.
    /// L'appelant refait ensuite un seek à la position courante (mixeur et décodeurs).
    fn set_rate(&mut self, rate: f64) {
        let now = self.now();
        match self {
            PlaybackClock::Wall(c) => c.set_rate(rate),
            PlaybackClock::Audio {
                output,
                playing,
                shuttle,
                ..
            } => {
                if rate == 1.0 {
                    *shuttle = None;
                    output.set_paused(!*playing);
                } else {
                    let mut clock = Clock::stopped(now);
                    clock.rate = rate;
                    if *playing {
                        clock.play();
                    }
                    *shuttle = Some(clock);
                    output.set_paused(true);
                }
            }
        }
    }
    fn rate(&self) -> f64 {
        match self {
            PlaybackClock::Wall(c) => c.rate,
            PlaybackClock::Audio { shuttle, .. } => shuttle.as_ref().map_or(1.0, |s| s.rate),
        }
    }
}

fn duration_to_flicks(d: Duration) -> Flicks {
    // 1 ns = 0,7056 flick.
    Flicks((d.as_nanos() * 7056 / 10_000) as i64)
}

struct RenderLoop {
    viewer: Viewer,
    mixer: Option<Sender<MixMessage>>,
    rx: Receiver<Message>,
    stats: Arc<Mutex<PlaybackStats>>,
    timeline: Option<Arc<Timeline>>,
    pool: VideoPool,
    /// Texte (V3), dessiné sur le CPU comme à l'export.
    graphics: GraphicLayers,
    clock: PlaybackClock,
    audio_watch: AudioWatch,
    /// Il faut redessiner (à l'arrêt, on ne dessine que si quelque chose a changé).
    dirty: bool,
    /// Un clip visible attend encore sa première frame (après un seek, par exemple).
    waiting: bool,
    /// Instant du dernier seek pas encore entièrement affiché.
    seek_started: Option<Instant>,
    fps_window: (Instant, u32),
    /// Qualité de lecture (0.3) et régulateur d'Auto.
    quality: PlaybackQuality,
    adaptive: AdaptiveScale,
    /// Instant de la dernière image présentée en lecture (`None` après une pause ou un seek).
    last_present: Option<Instant>,
    /// Fréquence maximale de l'écran, `None` si inconnue (0.3, ProMotion).
    display_hz: Option<f64>,
    /// En lecture : instant avant lequel il est inutile de dessiner à nouveau (voir
    /// `playback_quality::render_period`). Sans lui, un écran 120 Hz recomposait 120 fois par
    /// seconde une séquence à 30 i/s.
    next_render: Option<Instant>,
    /// Navette par seeks (en arrière, ou au-delà de `SCAN_ABOVE`) : instant affiché et heure
    /// du dernier seek. Les décodeurs ne lisent qu'en avant : en arrière, ou trop vite pour
    /// décoder chaque image, on saute d'image en image (seeks numérotés, jamais de décodeur
    /// relancé). `None` = lecture continue.
    scan: Option<(Flicks, Instant)>,
    /// La dernière image n'a pas été présentée (fenêtre cachée ou occultée) : à redemander.
    unpresented: bool,
    /// Chemin webview (0.5-G) : chaque image composée y est publiée pour la webview.
    webview: Option<Arc<Frames>>,
    /// Images sautées par la webview au dernier compte (qualité Auto).
    webview_skipped: u32,
    /// Chemin webview : calques de la dernière image publiée (rien de changé, rien à envoyer).
    last_draws: Vec<LayerDraw>,
    /// Mélange d'images (0.6.5), par clip : horodatage de l'image suivante envoyée au viewer et
    /// dernier poids dessiné (un poids qui change à l'arrêt demande une nouvelle image).
    blended: HashMap<String, (Flicks, f32)>,
}

/// Au-delà de cette vitesse avant, la navette saute d'image en image au lieu de tout décoder.
const SCAN_ABOVE: f64 = 2.0;
/// Écart minimal entre deux sauts de la navette, et attente maximale d'un saut pas encore
/// affiché (un seek plus fréquent que le décodage n'affiche plus rien : piège du 0.3).
const SCAN_MIN_STEP: Duration = Duration::from_millis(40);
const SCAN_MAX_WAIT: Duration = Duration::from_millis(400);

/// La navette saute d'image en image à cette vitesse (sinon, lecture continue).
fn scans_at(rate: f64) -> bool {
    rate < 0.0 || rate > SCAN_ABOVE
}

/// Marge retirée à la cadence de dessin : la VSync (`get_current_texture`) fait le reste du
/// calage, on ne veut pas manquer l'image d'écran visée en se réveillant un peu trop tard.
const PACING_MARGIN: Duration = Duration::from_millis(2);
/// Fenêtre cachée ou occultée à l'arrêt : on redemande une image à ce rythme (une fenêtre
/// réduite coûte un calcul de l'image et un test d'occultation par période).
const UNPRESENTED_RETRY: Duration = Duration::from_millis(100);

impl RenderLoop {
    fn new(
        viewer: Viewer,
        audio: Option<Arc<AudioOutput>>,
        mixer: Option<Sender<MixMessage>>,
        rx: Receiver<Message>,
        stats: Arc<Mutex<PlaybackStats>>,
        display_hz: Option<f64>,
    ) -> RenderLoop {
        let clock = PlaybackClock::new(audio);
        lock(&stats).audio_clock = matches!(clock, PlaybackClock::Audio { .. });
        // Vidéos 10 bits gardées en P010 si le GPU sait afficher des textures 16 bits.
        let mut pool = VideoPool::new(viewer.supports_10bit(), DEFAULT_BUDGET_BYTES);
        // Zéro-copie (0.3, macOS) : images VideoToolbox lues par le GPU sans copie CPU.
        pool.enable_gpu_frames(crate::video_pool::zero_copy_enabled());
        RenderLoop {
            viewer,
            mixer,
            rx,
            stats,
            timeline: None,
            pool,
            graphics: GraphicLayers::live(),
            clock,
            audio_watch: AudioWatch::new(Instant::now()),
            dirty: true,
            waiting: false,
            seek_started: None,
            fps_window: (Instant::now(), 0),
            quality: PlaybackQuality::default(),
            adaptive: AdaptiveScale::default(),
            last_present: None,
            display_hz,
            next_render: None,
            scan: None,
            unpresented: false,
            webview: None,
            webview_skipped: 0,
            last_draws: Vec::new(),
            blended: HashMap::new(),
        }
    }

    fn with_webview(mut self, webview: Option<Arc<Frames>>) -> RenderLoop {
        self.webview = webview;
        self
    }

    fn run(mut self) {
        loop {
            let playing = self.clock.is_running();
            // En lecture : messages traités sans attendre, la VSync cadence la boucle (et
            // `next_render` l'empêche d'aller plus vite que la séquence : on attend alors un
            // message jusqu'à cet instant). À l'arrêt : on attend un message, ou quelques ms
            // si un décodeur doit encore livrer la frame de la position courante.
            let first = if playing {
                let wait = self.next_render.map_or(Duration::ZERO, |at| {
                    at.saturating_duration_since(Instant::now())
                });
                let received = if wait.is_zero() {
                    self.rx.try_recv().map_err(|e| match e {
                        TryRecvError::Empty => RecvTimeoutError::Timeout,
                        TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
                    })
                } else {
                    self.rx.recv_timeout(wait)
                };
                match received {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else if self.dirty || self.waiting {
                match self.rx.recv_timeout(Duration::from_millis(4)) {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else if self.unpresented {
                match self.rx.recv_timeout(UNPRESENTED_RETRY) {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match self.rx.recv() {
                    Ok(m) => Some(m),
                    Err(_) => return,
                }
            };
            // Le premier message puis tous ceux déjà en attente. On les collecte d'abord :
            // `self.rx` ne peut pas rester emprunté pendant que `handle` modifie `self`.
            let messages: Vec<Message> = first.into_iter().chain(self.rx.try_iter()).collect();
            for message in messages {
                if !self.handle(message) {
                    self.send_to_mixer(MixMessage::Shutdown);
                    return;
                }
            }
            self.check_audio();

            let frame_started = Instant::now();
            let _frame_span = tracing::trace_span!("player.frame").entered();
            let draws = {
                let _span = tracing::trace_span!("player.advance").entered();
                self.advance()
            };
            let playing = self.clock.is_running();
            let render_now = if self.webview.is_some() {
                self.webview_due(&draws, frame_started)
            } else {
                playing || self.dirty || self.unpresented
            };
            if render_now {
                // Qualité de lecture (0.3) : taille du compositing de CETTE image.
                let scale = playback_quality::render_scale(self.quality, playing, &self.adaptive);
                self.viewer.set_render_scale(scale);
                let presented = match self.viewer.render(&draws) {
                    Ok(presented) => presented,
                    // Fenêtre du viewer détaché perdue : l'image revient dans la principale,
                    // la lecture continue.
                    Err(e) if self.viewer.is_detached() => {
                        tracing::warn!(error = %e, "surface du viewer détaché perdue, retour");
                        self.viewer.attach();
                        self.dirty = true;
                        continue;
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "rendu impossible, arrêt du viewer");
                        return;
                    }
                };
                self.dirty = false;
                // Fenêtre cachée ou occultée (fenêtre du viewer pas encore affichée…) : l'image
                // sera redemandée, sans attendre un message (`UNPRESENTED_RETRY`).
                self.unpresented = !presented;
                // Chemin webview : l'image relue part dans la boîte (la précédente, pas encore
                // prise, est sautée).
                if let (Some(frames), Some(image)) =
                    (&self.webview, self.viewer.take_webview_image())
                {
                    frames.publish(image);
                }
                if presented {
                    self.count_presented_frame();
                    self.measure_frame(frame_started, playing, scale);
                }
                if self.webview.is_some() {
                    self.last_draws = draws;
                } else {
                    self.next_render = playing
                        .then_some(self.timeline.as_ref())
                        .flatten()
                        .and_then(|t| {
                            playback_quality::render_period(t.sequence.fps, self.display_hz)
                        })
                        .map(|period| frame_started + period.saturating_sub(PACING_MARGIN));
                }
            }
            // Chemin webview : pas de VSync pour cadencer la boucle, on regarde deux fois par
            // période d'écran si l'image a changé (`webview_due`).
            if self.webview.is_some() {
                self.next_render = playing.then(|| {
                    frame_started + playback_quality::webview_poll_period(self.display_hz)
                });
            }
        }
    }

    /// Chemin webview : faut-il composer et publier une image ? À l'arrêt, comme la surface (un
    /// changement). En lecture, seulement si l'image a changé (nouvelle image vidéo ou texte, calque
    /// déplacé ou animé, réglage du viewer) et au plus une fois par période d'écran : chaque image
    /// est relue et transmise, on n'envoie pas deux fois la même.
    fn webview_due(&self, draws: &[LayerDraw], now: Instant) -> bool {
        let changed = self.dirty || self.unpresented;
        if !self.clock.is_running() {
            return changed;
        }
        let spaced = self.last_present.is_none_or(|at| {
            now.saturating_duration_since(at)
                >= playback_quality::webview_min_interval(self.display_hz)
        });
        (changed || draws != self.last_draws.as_slice()) && spaced
    }

    /// Renvoie `false` pour arrêter la boucle.
    fn handle(&mut self, message: Message) -> bool {
        match message {
            Message::Resize(w, h) => self.viewer.resize(w, h),
            Message::Viewport(rect) => self.viewer.set_viewport(rect),
            Message::View(frame, background) => {
                self.viewer.set_frame(frame);
                self.viewer.set_background(background);
            }
            Message::Timeline(timeline) => self.set_timeline(timeline),
            Message::Seek(time) => self.seek(time),
            Message::BypassCleanVoice(bypass) => {
                self.send_to_mixer(MixMessage::BypassCleanVoice(bypass));
            }
            Message::Quality(quality) => {
                let enabled = quality.uses_proxies();
                let switch_files = enabled != lock(&self.stats).use_proxies;
                self.quality = quality;
                if switch_files && let Some(timeline) = self.timeline.clone() {
                    let now = self.clock.now();
                    self.pool.set_use_proxies(&timeline, enabled, now);
                    // Le nouveau fichier repart de la position courante.
                    self.seek(now);
                }
                let mut stats = lock(&self.stats);
                stats.quality = quality;
                stats.use_proxies = enabled;
            }
            Message::Play => {
                if let Some(timeline) = self.timeline.clone() {
                    // Relancer une lecture terminée, ou posée sur la dernière image (touche Fin),
                    // repart du début. Marge de deux images : la position vient de secondes
                    // arrondies côté UI et la durée ne tombe pas forcément sur une image.
                    let duration = timeline.sequence.duration();
                    let two_frames = Flicks::from_frame(2, timeline.sequence.fps);
                    let position = self.position();
                    // En arrière (navette J), on part d'où l'on est : au début, rien ne bouge.
                    let forward = self.clock.rate() > 0.0;
                    if forward && (lock(&self.stats).ended || duration - position < two_frames) {
                        self.seek(Flicks::ZERO);
                    }
                    self.clock.play();
                    self.last_present = None;
                    self.next_render = None;
                    self.adaptive.interrupt();
                    if let Some(scan) = &mut self.scan {
                        scan.1 = Instant::now();
                    }
                }
            }
            Message::Pause => {
                self.clock.pause();
                self.last_present = None;
                // Navette par sauts : l'horloge s'arrête sur l'image affichée.
                if let Some((at, _)) = self.scan {
                    self.clock.seek(at);
                }
            }
            Message::Rate(rate) => {
                let position = self.position();
                self.clock.set_rate(rate);
                self.seek(position);
            }
            Message::DisplayHz(hz) => {
                self.display_hz = hz;
                lock(&self.stats).display_max_hz = hz.unwrap_or(0.0);
            }
            Message::Detach(surface, width, height, reply) => {
                let result = self.viewer.detach(surface, width, height);
                if let Err(e) = &result {
                    tracing::warn!(error = %e, "viewer détaché refusé, il reste rattaché");
                }
                let _ = reply.send(result.map_err(|e| e.to_string()));
            }
            Message::Attach(reply) => {
                self.viewer.attach();
                let _ = reply.send(());
            }
            Message::ResizeDetached(w, h) => self.viewer.resize_detached(w, h),
            Message::DetachToWebview(width, height, reply) => {
                let result = self.viewer.detach_to_webview(width, height);
                let _ = reply.send(result.map_err(|e| e.to_string()));
            }
            Message::Redraw => {} // `dirty` est posé ci-dessous
            Message::Shutdown => return false,
        }
        self.dirty = true;
        true
    }

    /// La sortie audio est-elle perdue (périphérique disparu, flux figé) ? Si oui, la rouvre.
    fn check_audio(&mut self) {
        let (lost, playing, frames) = match &self.clock {
            // Sans sortie (aucune carte au lancement, ou perdue et pas encore retrouvée) : on réessaie.
            PlaybackClock::Wall(_) => (true, false, 0),
            PlaybackClock::Audio {
                output,
                playing,
                shuttle,
                ..
            } => (
                output.is_lost(),
                *playing && shuttle.is_none(),
                output.played_frames(),
            ),
        };
        if self
            .audio_watch
            .should_reopen(lost, playing, frames, Instant::now())
        {
            self.reopen_audio();
        }
    }

    /// Rouvre la sortie sur le périphérique par défaut du moment et reprend la lecture là où elle en
    /// était. Sans périphérique, la lecture continue muette sur l'horloge murale (elle ne fige pas).
    fn reopen_audio(&mut self) {
        let was_wall = matches!(self.clock, PlaybackClock::Wall(_));
        let output = match AudioOutput::open() {
            Ok(output) => Some(Arc::new(output)),
            Err(e) => {
                if was_wall {
                    return; // toujours rien : on ne dérange pas la lecture à chaque essai
                }
                tracing::warn!(error = %e, "sortie audio perdue, lecture muette");
                None
            }
        };
        let position = self.position();
        let playing = self.clock.is_running();
        let rate = self.clock.rate();
        let mut clock = PlaybackClock::new(output.clone());
        if rate != 1.0 {
            clock.set_rate(rate);
        }
        self.clock = clock;
        lock(&self.stats).audio_clock = output.is_some();
        if let Some(output) = &output {
            tracing::info!("sortie audio rouverte");
            if self.mixer.is_some() {
                self.send_to_mixer(MixMessage::Output(Arc::clone(output)));
            } else {
                match spawn_mixer(output) {
                    Ok(mixer) => self.mixer = Some(mixer),
                    Err(e) => tracing::warn!(error = %e, "mixeur audio non démarré"),
                }
            }
            if let Some(timeline) = self.timeline.clone() {
                self.send_to_mixer(MixMessage::Timeline(timeline));
            }
        }
        // Remet horloge, mixeur et décodeurs vidéo sur la position d'avant la coupure.
        self.seek(position);
        if playing {
            self.clock.play();
        }
        self.dirty = true;
    }

    fn set_timeline(&mut self, timeline: Arc<Timeline>) {
        let seq = &timeline.sequence;
        self.viewer.set_canvas(seq.width, seq.height);
        self.graphics.preload_vectors(&timeline);
        self.send_to_mixer(MixMessage::Timeline(Arc::clone(&timeline)));
        // Les décodeurs des clips modifiés sont relancés au prochain `advance` (via `sync`).
        self.timeline = Some(timeline);
    }

    fn seek(&mut self, time: Flicks) {
        let time = time.max(Flicks::ZERO);
        self.clock.seek(time);
        self.send_to_mixer(MixMessage::Seek(time));
        self.scan = scans_at(self.clock.rate()).then(|| (time, Instant::now()));
        self.seek_decoders(time);
    }

    /// Instant montré à l'écran : celui du dernier saut de la navette, sinon l'horloge.
    fn position(&mut self) -> Flicks {
        match self.scan {
            Some((at, _)) => at,
            None => self.clock.now(),
        }
    }

    /// Envoie les décodeurs à `time` sans toucher à l'horloge (sauts de la navette).
    fn seek_decoders(&mut self, time: Flicks) {
        if let Some(timeline) = self.timeline.clone() {
            let paused = !self.clock.is_running();
            // Frame en cache la plus proche : affichée tout de suite, la frame exacte suivra.
            for (clip, frame) in self.pool.seek(&timeline, time, paused) {
                self.upload(&clip.0, &frame);
            }
        }
        lock(&self.stats).ended = false;
        self.seek_started = Some(Instant::now());
        // L'attente des frames après un seek n'est pas une image lente (qualité Auto).
        self.last_present = None;
        self.adaptive.interrupt();
    }

    fn send_to_mixer(&self, message: MixMessage) {
        if let Some(mixer) = &self.mixer {
            let _ = mixer.send(message);
        }
    }

    /// Calcule l'instant affiché, récupère les frames dues et renvoie les calques à dessiner.
    fn advance(&mut self) -> Vec<LayerDraw> {
        let Some(timeline) = self.timeline.clone() else {
            return Vec::new();
        };
        let duration = timeline.sequence.duration();
        let mut now = self.clock.now();
        let ended = self.clock.is_running() && now >= duration;
        if ended {
            self.clock.pause();
            now = duration;
        }
        // Navette arrière arrivée au début : arrêt sur la première image.
        if self.clock.is_running() && now <= Flicks::ZERO && self.clock.rate() < 0.0 {
            self.clock.pause();
            self.clock.seek(Flicks::ZERO);
            now = Flicks::ZERO;
        }
        if let Some((at, since)) = self.scan {
            // Saut suivant quand le précédent est affiché (ou trop long), jamais en rafale.
            let settled = self.seek_started.is_none() || since.elapsed() >= SCAN_MAX_WAIT;
            if now != at && settled && since.elapsed() >= SCAN_MIN_STEP {
                self.scan = Some((now, Instant::now()));
                self.seek_decoders(now);
                self.seek_started = Some(Instant::now());
            } else {
                now = at;
            }
        }

        // Décodeurs : un par clip visible maintenant ou dans les 2 s. Les calques des clips
        // sortis de la plage sont libérés.
        {
            let _span = tracing::trace_span!("player.sync").entered();
            self.pool.sync(&timeline, now);
        }
        // Autolayout (0.6-G) : textes mesurés par le moteur du lecteur, comme à l'export.
        let layers = video_layers_measured(
            &timeline.sequence,
            now,
            &mut self.graphics.measure(&timeline),
        );
        // Calques dessinés (texte) : gardés tant qu'ils sont à l'image.
        self.graphics
            .retain(|key| layers.iter().any(|l| l.clip.0 == key));
        let (pool, graphics) = (&self.pool, &self.graphics);
        self.viewer
            .retain_layers(|key| pool.has_clip(key) || graphics.has(key));
        self.blended
            .retain(|key, _| layers.iter().any(|l| &l.clip.0 == key));

        let (mut decoded, mut dropped, mut presented, mut late) = (0, 0, 0, 0);
        let mut av_offset = Flicks::ZERO;
        let frame_duration = Flicks::from_frame(1, timeline.sequence.fps);
        let mut draws = Vec::with_capacity(layers.len());
        self.waiting = false;
        let mut graphics_time = Duration::ZERO;
        for layer in &layers {
            if layer.is_adjustment() {
                draws.push(adjustment_draw(layer));
                continue;
            }
            if GraphicLayers::handles(layer, &timeline) {
                let started = Instant::now();
                let mut sink = ViewerUpload {
                    viewer: &mut self.viewer,
                    uploaded: false,
                };
                let size = {
                    let _span = tracing::trace_span!("player.graphics").entered();
                    self.graphics.prepare(layer, &timeline, &mut sink)
                };
                graphics_time += started.elapsed();
                if sink.uploaded {
                    self.dirty = true;
                }
                if let Some(size) = size {
                    draws.push(layer_draw(layer, size));
                }
                continue;
            }
            let pulled = {
                let _span = tracing::trace_span!("player.pull").entered();
                self.pool.pull(&layer.clip, now)
            };
            self.waiting |= self.pool.awaiting_first_frame(&layer.clip);
            decoded += pulled.decoded;
            dropped += pulled.dropped;
            if let Some(frame) = pulled.frame {
                if let ClipFrame::Video { time, .. } = &frame
                    && self.clock.is_running()
                {
                    // Écart de la frame à l'horloge, en lecture seulement (un seek à l'arrêt
                    // affiche volontairement une frame un peu antérieure).
                    av_offset = av_offset.max(now - *time);
                    if now - *time > frame_duration {
                        late += 1;
                    }
                }
                self.upload(&layer.clip.0, &frame);
                presented += 1;
                self.dirty = true;
            }
            let blend = self.blend_next_frame(layer);
            let Some(source) = layer.media().and_then(|m| timeline.source(m)) else {
                continue;
            };
            if self.viewer.has_layer(&layer.clip.0) {
                let size = LayerSize::Source(source.info.width, source.info.height);
                draws.push(LayerDraw {
                    blend,
                    ..layer_draw(layer, size)
                });
            }
        }
        // Masques (0.6) : le même code qu'à l'export.
        {
            let mut sink = ViewerUpload {
                viewer: &mut self.viewer,
                uploaded: false,
            };
            let canvas = (timeline.sequence.width, timeline.sequence.height);
            self.graphics
                .prepare_masks(&layers, &mut draws, canvas, &mut sink);
            if sink.uploaded {
                self.dirty = true;
            }
        }
        // Image de SVG demandée au fil des SVG (0.6) : on repasse dans quelques ms pour la montrer.
        self.waiting |= self.graphics.pending();
        // Compositions HyperFrames pas encore rendues (0.9) : la tête de lecture guide leur aperçu en direct.
        crate::hf_live::publish(&timeline, &layers, now, self.clock.is_running());

        let mut stats = lock(&self.stats);
        if !self.waiting
            && let Some(started) = self.seek_started.take()
        {
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            stats.last_seek_ms = ms;
            stats.max_seek_ms = stats.max_seek_ms.max(ms);
        }
        stats.decoded_frames += decoded;
        stats.dropped_frames += dropped;
        stats.presented_frames += presented;
        stats.late_frames += late;
        if graphics_time > Duration::ZERO {
            let ms = graphics_time.as_secs_f64() * 1000.0;
            stats.graphics_max_ms = stats.graphics_max_ms.max(ms);
            stats.graphics_total_ms += ms;
            stats.graphics_frames += 1;
        }
        stats.max_av_offset_ms = stats
            .max_av_offset_ms
            .max(av_offset.as_seconds_f64() * 1000.0);
        stats.position_seconds = now.as_seconds_f64();
        stats.duration_seconds = duration.as_seconds_f64();
        stats.layers = draws.len() as u32;
        stats.playing = self.clock.is_running();
        if ended {
            stats.ended = true;
        }
        stats.hw_accel = lock(&self.pool.hw_accel).clone();
        stats.proxy_layers = self.pool.proxy_layers();
        stats.frame_cache_mb = self.pool.cache_bytes() as f64 / (1024.0 * 1024.0);
        if let PlaybackClock::Audio { output, .. } = &self.clock {
            stats.audio_latency_ms = output.output_latency().as_secs_f64() * 1000.0;
            stats.audio_underruns = output.underruns() as u32;
        }
        draws
    }

    /// Mélange d'images (0.6.5) : envoie au viewer l'image suivante du clip (celle que le pool
    /// garde, pas encore due) et renvoie son poids, calculé par `retime_blend` comme à l'export.
    /// `None` : pas de mélange (réglage, fin de clip, image suivante pas encore décodée).
    fn blend_next_frame(&mut self, layer: &editor_core::playback::VideoLayer) -> Option<f32> {
        let key = &layer.clip.0;
        let next_key = next_layer_key(key);
        let wanted = blends_frames(layer);
        let pair = if wanted {
            self.pool.blend_pair(&layer.clip)
        } else {
            None
        };
        let blended = pair.and_then(|(shown, next)| {
            retime_blend(layer, shown, next.pts).map(|weight| (next, weight))
        });
        let Some((next, weight)) = blended else {
            if self.blended.remove(key).is_some() {
                self.viewer.remove_layer(&next_key);
                self.dirty = true;
            }
            // À l'arrêt, l'image suivante arrive juste après l'image due : on repasse la prendre.
            self.waiting |= wanted && self.pool.awaiting_next_frame(&layer.clip);
            return None;
        };
        let previous = self.blended.get(key).copied();
        if previous.map(|(pts, _)| pts) != Some(next.pts) || !self.viewer.has_layer(&next_key) {
            let frame = ClipFrame::Video {
                time: Flicks::ZERO,
                frame: next.clone(),
            };
            self.upload(&next_key, &frame);
        }
        if previous != Some((next.pts, weight)) {
            self.dirty = true;
        }
        self.blended.insert(key.clone(), (next.pts, weight));
        Some(weight)
    }

    fn upload(&mut self, key: &str, frame: &ClipFrame) {
        let _span = tracing::trace_span!("player.upload").entered();
        match frame {
            ClipFrame::Video { frame, .. } => {
                let color = crate::export::yuv_color(&frame.color);
                if frame.surface.is_some() {
                    // Zéro-copie : la texture du calque EST l'image du décodeur.
                    if self.upload_surface(key, frame, color) {
                        return;
                    }
                    // Repli : la même image copiée sur le CPU, par le chemin habituel.
                    match frame.as_ref().clone().into_cpu() {
                        Ok(cpu) => self.upload(
                            key,
                            &ClipFrame::Video {
                                time: Flicks::ZERO,
                                frame: Arc::new(cpu),
                            },
                        ),
                        Err(e) => tracing::warn!(error = %e, "image GPU illisible"),
                    }
                    return;
                }
                let yuv = YuvFrame {
                    width: frame.width,
                    height: frame.height,
                    ten_bit: frame.layout == PixelLayout::P010,
                    y: &frame.y,
                    uv: &frame.uv,
                };
                self.viewer
                    .upload_yuv(key, &yuv, color, frame.rotation_degrees);
            }
            ClipFrame::Still(image) => {
                self.viewer
                    .upload_rgba(key, image.width, image.height, &image.data);
            }
        }
    }

    /// Zéro-copie (0.3) : envoie une image restée sur le GPU. `false` : repli CPU à faire.
    #[cfg(target_os = "macos")]
    fn upload_surface(
        &mut self,
        key: &str,
        frame: &editor_media::VideoFrame,
        color: editor_render::YuvColor,
    ) -> bool {
        let Some(editor_media::GpuSurface::VideoToolbox(mac)) = &frame.surface else {
            return false;
        };
        self.viewer.upload_pixel_buffer(
            key,
            mac.pixel_buffer(),
            frame.layout == PixelLayout::P010,
            color,
            frame.rotation_degrees,
        )
    }

    #[cfg(not(target_os = "macos"))]
    fn upload_surface(
        &mut self,
        _key: &str,
        _frame: &editor_media::VideoFrame,
        _color: editor_render::YuvColor,
    ) -> bool {
        false
    }

    /// Mesures d'une image présentée et régulateur d'Auto (en lecture seulement).
    fn measure_frame(&mut self, started: Instant, playing: bool, scale: f32) {
        let timing = self.viewer.last_timing();
        let now = Instant::now();
        let previous = self.last_present.replace(now);
        let mut stats = lock(&self.stats);
        stats.render_scale = f64::from(scale);
        if !playing {
            self.last_present = None;
            return;
        }
        let Some(fps) = self.timeline.as_ref().map(|t| t.sequence.fps) else {
            return;
        };
        let budget = playback_quality::frame_budget(fps, self.display_hz);
        stats.frame_budget_ms = budget.as_secs_f64() * 1000.0;
        let cpu = started.elapsed().saturating_sub(timing.acquire);
        let cpu_ms = cpu.as_secs_f64() * 1000.0;
        let n = f64::from(stats.timed_frames);
        stats.frame_cpu_ms_avg = (stats.frame_cpu_ms_avg * n + cpu_ms) / (n + 1.0);
        stats.acquire_ms_avg =
            (stats.acquire_ms_avg * n + timing.acquire.as_secs_f64() * 1000.0) / (n + 1.0);
        stats.frame_cpu_ms_max = stats.frame_cpu_ms_max.max(cpu_ms);
        stats.timed_frames += 1;
        let Some(previous) = previous else {
            return;
        };
        let mut interval = now - previous;
        // Chemin webview : le rendu ne voit pas la webview. Une image sautée depuis la précédente
        // = la webview n'a pas suivi, l'image compte comme trop lente (Auto baisse la taille).
        if let Some(frames) = &self.webview {
            let skipped = frames.stats().skipped;
            if skipped > self.webview_skipped {
                interval = interval.max(budget * 2);
            }
            self.webview_skipped = skipped;
        }
        if playback_quality::is_slow(interval, budget) {
            stats.slow_frames += 1;
        }
        if self.quality == PlaybackQuality::Auto && self.adaptive.observe(interval, budget) {
            stats.scale_changes += 1;
            tracing::debug!(scale = self.adaptive.scale(), "qualité de lecture Auto");
        }
    }

    fn count_presented_frame(&mut self) {
        let (since, count) = &mut self.fps_window;
        *count += 1;
        let elapsed = since.elapsed();
        if elapsed >= Duration::from_secs(1) {
            lock(&self.stats).display_fps = *count as f64 / elapsed.as_secs_f64();
            self.fps_window = (Instant::now(), 0);
        }
    }
}

/// Le viewer comme destination des calques dessinés (V3).
struct ViewerUpload<'a> {
    viewer: &'a mut Viewer,
    /// Une nouvelle image est partie : il faudra redessiner.
    uploaded: bool,
}

impl Upload for ViewerUpload<'_> {
    fn premultiplied(&mut self, key: &str, width: u32, height: u32, pixels: &[u8]) {
        self.viewer
            .upload_rgba_premultiplied(key, width, height, pixels);
        self.uploaded = true;
    }

    fn has(&self, key: &str) -> bool {
        self.viewer.has_layer(key)
    }

    fn mask(&mut self, key: &str, width: u32, height: u32, alpha: &[u8]) {
        self.viewer.upload_mask(key, width, height, alpha);
        self.uploaded = true;
    }

    fn has_mask(&self, key: &str) -> bool {
        self.viewer.has_mask(key)
    }
}

/// Calque d'effets (0.6-F) à composer : aucune image, sa pile travaille ce qui est dessous. Même
/// conversion au viewer et à l'export.
pub fn adjustment_draw(layer: &editor_core::playback::VideoLayer) -> LayerDraw {
    LayerDraw {
        adjustment: true,
        ..layer_draw(layer, LayerSize::Pixels([1.0, 1.0]))
    }
}

/// Mélange d'images (0.6.5) réglé sur ce calque (`Clip::blends_frames`).
pub fn blends_frames(layer: &editor_core::playback::VideoLayer) -> bool {
    matches!(
        layer.content,
        editor_core::playback::LayerContent::Media {
            blend_until: Some(_),
            ..
        }
    )
}

/// Mélange d'images (0.6.5) : poids (0 à 1) de l'image suivante, horodatée `next_pts`, quand
/// l'image affichée est à `shown_pts` (temps du média). Le poids est la place de l'instant
/// montré (`source_time` du calque) entre les deux images ; à vitesse constante, c'est aussi sa
/// place en temps de timeline. Une image suivante hors de la matière du clip (`blend_until`) ne
/// compte pas : le lecteur ne la décode pas. Le MÊME calcul au lecteur, à l'export et dans
/// `reference_render` : aperçu = export. `None` : pas de mélange.
pub fn retime_blend(
    layer: &editor_core::playback::VideoLayer,
    shown_pts: Flicks,
    next_pts: Flicks,
) -> Option<f32> {
    let editor_core::playback::LayerContent::Media {
        source_time,
        blend_until: Some(until),
        ..
    } = layer.content
    else {
        return None;
    };
    let gap = next_pts - shown_pts;
    if gap <= Flicks::ZERO || next_pts >= until {
        return None;
    }
    let into = (source_time - shown_pts).clamp(Flicks::ZERO, gap);
    // Un poids, pas un temps : le flottant ne sert qu'au dosage du mélange.
    Some((into.0 as f64 / gap.0 as f64) as f32)
}

/// Calque à composer : même calcul au viewer et à l'export (`export.rs` l'appelle aussi).
pub fn layer_draw(layer: &editor_core::playback::VideoLayer, size: LayerSize) -> LayerDraw {
    let (source_size, pixel_size) = match size {
        LayerSize::Pixels(px) => ((px[0].round() as u32, px[1].round() as u32), Some(px)),
        LayerSize::Source(w, h) => ((w, h), None),
    };
    LayerDraw {
        key: layer.clip.0.clone(),
        source_size,
        pixel_size,
        placement: Placement {
            position: [layer.position.x, layer.position.y],
            scale: layer.scale,
            rotation_deg: layer.rotation,
            anchor: [layer.anchor.x, layer.anchor.y],
            scale_xy: [layer.scale_xy.x, layer.scale_xy.y],
            // Objet nul et parenté (0.5) : repère des parents, appliqué après le placement.
            parent: editor_render::ParentPlacement {
                offset: [layer.parent.offset.x, layer.parent.offset.y],
                scale: layer.parent.scale,
                rotation_deg: layer.parent.rotation,
            },
        },
        opacity: layer.opacity,
        look: layer_look(layer),
        blur: layer.blur,
        effects: layer.effects.iter().map(effect_draw).collect(),
        adjustment: false,
        // Posé par `GraphicLayers::prepare_masks` une fois l'image des masques envoyée.
        mask: false,
        // Posé par le lecteur ou l'export avec l'image suivante (`retime_blend`).
        blend: None,
    }
}

/// Un effet d'image évalué par `core` (0.5), tel que le compositing le dessine : la même
/// conversion au viewer et à l'export.
fn effect_draw(effect: &editor_core::clip_effects::ImageEffect) -> editor_render::EffectDraw {
    use editor_core::clip_effects::ImageEffect;
    use editor_render::{ColorValues, EffectDraw};
    match *effect {
        ImageEffect::Blur {
            radius,
            transparent,
        } => EffectDraw::Blur {
            radius,
            transparent,
        },
        ImageEffect::DirectionalBlur { dx, dy } => EffectDraw::DirectionalBlur { dx, dy },
        ImageEffect::RadialBlur {
            spin,
            center,
            amount,
        } => EffectDraw::RadialBlur {
            spin,
            center,
            amount,
        },
        ImageEffect::Sharpen { amount, radius } => EffectDraw::Sharpen { amount, radius },
        ImageEffect::Glow {
            threshold,
            radius,
            strength,
            tint,
        } => EffectDraw::Glow {
            threshold,
            radius,
            strength,
            tint,
        },
        ImageEffect::Chromatic { dx, dy, edges } => EffectDraw::Chromatic { dx, dy, edges },
        ImageEffect::Grain {
            amount,
            size,
            color,
            seed,
            frame,
        } => EffectDraw::Grain {
            amount,
            size,
            color,
            seed,
            frame,
        },
        ImageEffect::Curves { points } => EffectDraw::Curves { points },
        ImageEffect::Lut { key, amount } => EffectDraw::Lut { key, amount },
        ImageEffect::ChromaKey {
            color,
            tolerance,
            softness,
            spill,
        } => EffectDraw::ChromaKey {
            color,
            tolerance,
            softness,
            spill,
        },
        ImageEffect::Shadow {
            dx,
            dy,
            softness,
            opacity,
            color,
            stroke,
            stroke_color,
        } => EffectDraw::Shadow {
            dx,
            dy,
            softness,
            opacity,
            color,
            stroke,
            stroke_color,
        },
        ImageEffect::Mosaic { size } => EffectDraw::Mosaic { size },
        ImageEffect::Glitch {
            amount,
            block,
            rgb,
            seed,
            step,
        } => EffectDraw::Glitch {
            amount,
            block,
            rgb,
            seed,
            step,
        },
        ImageEffect::MotionBlur { dx, dy } => EffectDraw::MotionBlur { dx, dy },
        ImageEffect::Color(g) => EffectDraw::Color(ColorValues {
            exposure: g.exposure,
            contrast: g.contrast,
            highlights: g.highlights,
            shadows: g.shadows,
            saturation: g.saturation,
            vibrance: g.vibrance,
            temperature: g.temperature,
            tint: g.tint,
            fade: g.fade,
            split_shadows: g.split_shadows,
            split_highlights: g.split_highlights,
            split_amount: g.split_amount,
            mono: g.mono,
        }),
        ImageEffect::Vignette {
            amount,
            radius,
            softness,
            roundness,
        } => EffectDraw::Vignette {
            amount,
            radius,
            softness,
            roundness,
        },
        ImageEffect::CornerPin { offsets } => EffectDraw::CornerPin { offsets },
        ImageEffect::Flash { color, amount } => EffectDraw::Flash { color, amount },
    }
}

/// Recadrage, coins arrondis et teinte d'un calque (V4) pour le compositing.
fn layer_look(layer: &editor_core::playback::VideoLayer) -> LayerLook {
    let crop = &layer.crop;
    LayerLook {
        crop: [crop.left, crop.top, crop.right, crop.bottom],
        corner_radius: crop.radius,
        tint: layer.tint,
        in_transition: layer.in_transition,
        blend: match layer.blend_mode {
            editor_core::model::BlendMode::Normal => editor_render::LayerBlend::Normal,
            editor_core::model::BlendMode::Add => editor_render::LayerBlend::Add,
            editor_core::model::BlendMode::Screen => editor_render::LayerBlend::Screen,
            editor_core::model::BlendMode::Multiply => editor_render::LayerBlend::Multiply,
        },
        clip_boxes: layer
            .clip_boxes
            .iter()
            .map(|c| editor_render::ClipBox {
                half: [c.half.x, c.half.y],
                radius: c.radius,
                to_box: editor_render::ParentPlacement {
                    offset: [c.to_box.offset.x, c.to_box.offset.y],
                    scale: c.to_box.scale,
                    rotation_deg: c.to_box.rotation,
                },
            })
            .collect(),
    }
}

/// T4 : images de référence du rendu (export, zéro-copie, lecteur, cache, proxy).
#[cfg(test)]
mod reference_render;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_anchor_of_a_clip_reaches_the_placement_used_by_the_player_and_the_export() {
        // Le lecteur et l'export appellent tous deux `layer_draw` : un seul calcul du placement.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../core/tests/fixtures/projet-v4-complet.json");
        let project = editor_core::persist::load_project(&path).unwrap();
        let layers = editor_core::playback::video_layers_at(
            project.active().unwrap(),
            Flicks::from_seconds(5),
        );
        let c2 = layers.iter().find(|l| l.clip.0 == "c2").unwrap();
        let draw = layer_draw(c2, LayerSize::Source(1920, 1080));
        assert_eq!(draw.placement.anchor, [120.0, -80.0]);
    }

    #[test]
    fn the_parent_of_a_clip_reaches_the_placement_used_by_the_player_and_the_export() {
        use editor_core::command::{AddNull, AddTextClip, AddTrack, SetClipProp, SetParent};
        use editor_core::ids::{ClipId, ProjectId, SequenceId, TrackId};
        use editor_core::model::{Project, PropPath, PropValue, TrackKind, Vec2};
        use editor_core::{Command, Editor, Origin, Transaction};
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let commands = vec![
            Command::AddTrack(AddTrack {
                id: TrackId::new("v2"),
                kind: TrackKind::Video,
                index: None,
                name: None,
            }),
            Command::AddTextClip(AddTextClip {
                id: ClipId::new("title"),
                track: TrackId::new("s.v1"),
                at: Flicks::ZERO,
                duration: None,
                text: "Jour 1".into(),
                style: None,
                position: None,
                mode: None,
            }),
            Command::AddNull(AddNull {
                id: ClipId::new("n"),
                track: TrackId::new("v2"),
                at: Flicks::ZERO,
                duration: None,
            }),
            Command::SetParent(SetParent {
                clips: vec![ClipId::new("title")],
                parent: ClipId::new("n"),
                at: None,
            }),
            Command::SetClipProp(SetClipProp {
                clip: ClipId::new("n"),
                prop: PropPath::Position,
                value: PropValue::Vec2(Vec2 { x: 300.0, y: -50.0 }),
            }),
        ];
        editor
            .dispatch(&Transaction {
                label: "test".into(),
                origin: Origin::User,
                commands,
            })
            .unwrap();
        let layers = editor_core::playback::video_layers_at(
            editor.project().active().unwrap(),
            Flicks::from_seconds(1),
        );
        // Le nul n'est pas dessiné ; le titre porte son repère.
        assert_eq!(layers.len(), 1);
        let draw = layer_draw(&layers[0], LayerSize::Pixels([200.0, 100.0]));
        assert_eq!(draw.placement.parent.offset, [300.0, -50.0]);
    }

    /// Calque média qui montre `source_time` (secondes / 100), mélange jusqu'à `until`.
    fn media_layer(source_time: i64, until: Option<i64>) -> editor_core::playback::VideoLayer {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../core/tests/fixtures/projet-v4-complet.json");
        let project = editor_core::persist::load_project(&path).unwrap();
        let mut layer = editor_core::playback::video_layers_at(
            project.active().unwrap(),
            Flicks::from_seconds(5),
        )
        .remove(0);
        layer.content = editor_core::playback::LayerContent::Media {
            media: editor_core::ids::MediaId::new("m"),
            svg_layer: None,
            source_time: cs(source_time),
            blend_until: until.map(cs),
        };
        layer
    }

    fn cs(n: i64) -> Flicks {
        Flicks(n * editor_core::time::FLICKS_PER_SECOND / 100)
    }

    #[test]
    fn halfway_between_two_frames_the_next_frame_weighs_half() {
        let layer = media_layer(150, Some(1000));
        assert_eq!(retime_blend(&layer, cs(100), cs(200)), Some(0.5));
    }

    #[test]
    fn on_the_shown_frame_the_next_frame_weighs_nothing() {
        let layer = media_layer(100, Some(1000));
        assert_eq!(retime_blend(&layer, cs(100), cs(200)), Some(0.0));
        // Un instant au-delà de l'image suivante (arrondi) ne dépasse jamais 1.
        let late = media_layer(250, Some(1000));
        assert_eq!(retime_blend(&late, cs(100), cs(200)), Some(1.0));
    }

    #[test]
    fn repeated_frames_never_blend() {
        let layer = media_layer(150, None);
        assert_eq!(retime_blend(&layer, cs(100), cs(200)), None);
        assert!(!blends_frames(&layer));
        let draw = layer_draw(&layer, LayerSize::Source(1920, 1080));
        assert_eq!(draw.blend, None);
    }

    #[test]
    fn a_next_frame_past_the_clip_material_is_not_blended() {
        // Le lecteur ne décode rien au-delà de la matière du clip : l'export ne la mêle pas non plus.
        let layer = media_layer(150, Some(200));
        assert_eq!(retime_blend(&layer, cs(100), cs(200)), None);
        assert_eq!(retime_blend(&layer, cs(200), cs(100)), None, "désordre");
    }

    #[test]
    fn one_second_of_wall_clock_is_one_second_of_flicks() {
        assert_eq!(
            duration_to_flicks(Duration::from_secs(1)),
            Flicks::from_seconds(1)
        );
    }

    #[test]
    fn paused_clock_does_not_move() {
        let clock = Clock::stopped(Flicks::from_seconds(3));
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(clock.now(), Flicks::from_seconds(3));
    }

    #[test]
    fn pausing_keeps_the_current_position() {
        let mut clock = Clock::stopped(Flicks::ZERO);
        clock.play();
        std::thread::sleep(Duration::from_millis(20));
        clock.pause();
        let position = clock.now();
        assert!(position >= duration_to_flicks(Duration::from_millis(20)));
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(clock.now(), position);
    }

    #[test]
    fn seeking_a_running_clock_continues_from_the_new_position() {
        let mut clock = Clock::stopped(Flicks::ZERO);
        clock.play();
        clock.seek(Flicks::from_seconds(10));
        assert!(clock.now() >= Flicks::from_seconds(10));
        assert!(clock.now() < Flicks::from_seconds(11));
    }

    #[test]
    fn a_shuttle_at_4x_advances_four_times_faster_than_the_wall_clock() {
        let mut clock = Clock::stopped(Flicks::ZERO);
        clock.set_rate(4.0);
        clock.play();
        std::thread::sleep(Duration::from_millis(50));
        let position = clock.now();
        assert!(position >= duration_to_flicks(Duration::from_millis(200)));
        assert!(position < duration_to_flicks(Duration::from_millis(1000)));
    }

    #[test]
    fn a_reverse_shuttle_moves_back_from_where_it_started() {
        let mut clock = Clock::stopped(Flicks::from_seconds(10));
        clock.set_rate(-2.0);
        clock.play();
        std::thread::sleep(Duration::from_millis(20));
        assert!(
            clock.now() <= Flicks::from_seconds(10) - duration_to_flicks(Duration::from_millis(40))
        );
    }

    #[test]
    fn changing_speed_keeps_the_current_position() {
        let mut clock = Clock::stopped(Flicks::from_seconds(5));
        clock.set_rate(8.0);
        assert_eq!(clock.now(), Flicks::from_seconds(5));
    }

    #[test]
    fn only_reverse_and_fast_shuttles_jump_from_frame_to_frame() {
        assert!(scans_at(-1.0));
        assert!(scans_at(4.0));
        assert!(!scans_at(1.0));
        assert!(!scans_at(2.0));
        assert!(!scans_at(0.25));
    }

    fn watch() -> (AudioWatch, Instant) {
        let start = Instant::now();
        (AudioWatch::new(start), start)
    }

    #[test]
    fn a_stream_in_error_is_reopened_once_the_retry_delay_has_passed() {
        let (mut watch, start) = watch();
        // Juste après l'ouverture initiale : pas de nouvel essai immédiat.
        assert!(!watch.should_reopen(true, false, 0, start + Duration::from_secs(1)));
        assert!(watch.should_reopen(true, false, 0, start + Duration::from_secs(4)));
        // Et pas d'essai en rafale ensuite.
        assert!(!watch.should_reopen(true, false, 0, start + Duration::from_secs(5)));
        assert!(watch.should_reopen(true, false, 0, start + Duration::from_secs(8)));
    }

    #[test]
    fn a_playing_clock_whose_frames_stop_advancing_is_reopened() {
        let (mut watch, start) = watch();
        let at = |s| start + Duration::from_secs(s);
        assert!(!watch.should_reopen(false, true, 1000, at(4)));
        // Les frames avancent : tout va bien, même longtemps après.
        assert!(!watch.should_reopen(false, true, 2000, at(5)));
        assert!(!watch.should_reopen(false, true, 3000, at(6)));
        // Elles se figent à 3000 : après 2 s, la sortie est considérée perdue.
        assert!(!watch.should_reopen(false, true, 3000, at(7)));
        assert!(watch.should_reopen(false, true, 3000, at(8)));
    }

    #[test]
    fn a_paused_player_or_a_healthy_stream_is_never_reopened() {
        let (mut watch, start) = watch();
        for s in 4..60 {
            assert!(!watch.should_reopen(false, false, 500, start + Duration::from_secs(s)));
        }
        // Reprise de lecture après une longue pause : le délai de figement repart de zéro.
        let resume = start + Duration::from_secs(60);
        assert!(!watch.should_reopen(false, true, 500, resume));
        assert!(!watch.should_reopen(false, true, 500, resume + Duration::from_secs(1)));
    }
}
