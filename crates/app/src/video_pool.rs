//! Pool de décodeurs vidéo : un thread par clip visible ou sur le point de l'être
//! (knowledge/03 : « un décodeur par clip actif », « pré-ouverture à 2 s »).
//!
//! ```text
//!  clip A ── thread « clip-video » ──(canal borné)──┐
//!  clip B ── thread « clip-video » ──(canal borné)──┼──► thread de rendu (compositing)
//!  image  ── décodée une fois en RGBA ──────────────┘          │
//!                                                     cache LRU de frames (scrubbing)
//! ```
//!
//! Chaque thread décode son clip (le proxy s'il existe et que les proxys sont activés,
//! sinon l'original) et envoie des frames horodatées **en temps de timeline**. Le rendu
//! prend, pour chaque clip, la frame la plus récente déjà due.
//!
//! Un seek ne relance PAS le thread : il lui envoie une nouvelle position (une « demande »
//! numérotée). Le décodeur reste ouvert (pas de nouveau périphérique matériel, pas de
//! réouverture de fichier), seule la dernière demande compte, et un seek en cours est
//! abandonné dès qu'une demande plus récente arrive. Les frames portent le numéro de la
//! demande qui les a produites : celles d'une demande dépassée sont ignorées.
//!
//! V4 :
//! - **vitesse** : les frames sont horodatées par la correspondance média ↔
//!   timeline du clip (`Clip::local_at_source`) ; au ralenti, une frame reste affichée plus
//!   longtemps (interpolation par répétition) ;
//! - **transitions** : un clip est décodé sur toute sa plage de lecture, poignées comprises
//!   (`PlayedClip.start/end`).
use crate::frame_cache::FrameCache;
use crate::timeline::{MediaSource, Timeline};
use editor_core::Flicks;
use editor_core::ids::ClipId;
use editor_core::model::Clip;
use editor_core::playback::{PlayedClip, video_clips_in_range};
use editor_core::time::FLICKS_PER_SECOND;
use editor_media::{
    ColorInfo, DecoderOptions, RgbaImage, VideoDecoder, VideoFrame, decode_still_rgba,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Frames décodées d'avance par clip. Petit pour la RAM : une frame 4K NV12 ≈ 12 Mo,
/// et plusieurs clips peuvent être actifs en même temps.
const DECODE_AHEAD: usize = 3;

/// Pré-ouverture : un clip qui commence dans moins de 2 s a déjà son décodeur prêt.
pub const PREOPEN: Flicks = Flicks(2 * FLICKS_PER_SECOND);

/// À l'arrêt, frames préchargées de part et d'autre de la tête de lecture (proxys seulement).
const WARM_AROUND: Flicks = Flicks(FLICKS_PER_SECOND);

/// Une frame en cache plus ancienne que ça n'est pas montrée comme « frame la plus proche ».
const NEAREST_MAX_GAP: Flicks = Flicks(FLICKS_PER_SECOND / 2);

/// Mélange d'images (0.6.5) : à l'arrêt, le lecteur repasse tant que l'image suivante n'est pas
/// arrivée, au plus ce temps après l'image affichée (en fin de clip, il n'y en a pas).
const NEXT_FRAME_WAIT: Duration = Duration::from_millis(250);

/// Saut vers l'avant rattrapé en décodant, sans seek (moins cher qu'un retour à la keyframe).
const FORWARD_SKIP: Flicks = Flicks(2 * FLICKS_PER_SECOND);

/// Une frame du média est montrée dès que l'instant voulu atteint son horodatage MOINS cette
/// tolérance (1 ms) : un arrondi de calcul (cadences différentes, vitesse, rampe) ne fait
/// jamais sauter une image. La même règle sert à l'export : mêmes images des deux côtés.
pub const FRAME_TOLERANCE: Flicks = Flicks(FLICKS_PER_SECOND / 1000);

/// Lecture inverse (E1) : le décodeur recule par morceaux de média de cette durée (seek au
/// début du morceau, décodage vers l'avant, frames envoyées de la plus récente à la plus ancienne).
pub const REVERSE_CHUNK: Flicks = Flicks(FLICKS_PER_SECOND * 2 / 5);

/// Ce qu'un décodeur de clip envoie au rendu.
pub enum ClipFrame {
    Video {
        time: Flicks,
        frame: Arc<VideoFrame>,
    },
    Still(RgbaImage),
}

impl ClipFrame {
    fn time(&self) -> Flicks {
        match self {
            ClipFrame::Video { time, .. } => *time,
            ClipFrame::Still(_) => Flicks(i64::MIN), // toujours « due »
        }
    }
}

/// Le fichier réellement décodé pour un clip : l'original ou son proxy.
#[derive(Debug, Clone, PartialEq)]
struct VideoFile {
    path: PathBuf,
    is_proxy: bool,
    /// Proxy : couleur (matrice, courbe HDR) et rotation de l'original, que le proxy ne
    /// porte pas. La plage reste celle que le décodeur donne au proxy (limitée : ProRes, et
    /// MJPEG ramené en plage limitée par swscale).
    original_color: Option<ColorInfo>,
    original_rotation: i32,
    /// Tenter le décodage matériel : l'original, ou un proxy ProRes (VideoToolbox, 0.3).
    hardware: bool,
}

impl VideoFile {
    fn choose(source: &MediaSource, use_proxies: bool) -> VideoFile {
        match (&source.proxy, use_proxies) {
            (Some(proxy), true) => VideoFile {
                path: proxy.path.clone(),
                is_proxy: true,
                original_color: Some(proxy.color),
                original_rotation: proxy.rotation_degrees,
                hardware: proxy.codec.hardware_decode(),
            },
            _ => VideoFile {
                path: source.path.clone(),
                is_proxy: false,
                original_color: None,
                original_rotation: 0,
                hardware: true,
            },
        }
    }

    /// Applique les métadonnées de l'original à une frame de proxy.
    fn fix(&self, mut frame: VideoFrame) -> VideoFrame {
        if let Some(color) = self.original_color {
            frame.color.matrix = color.matrix;
            frame.color.transfer = color.transfer;
            frame.rotation_degrees = self.original_rotation;
        }
        frame
    }
}

/// Position demandée au décodeur. `generation` augmente à chaque seek.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Request {
    generation: u64,
    /// Instant de la timeline à partir duquel décoder.
    start: Flicks,
}

/// Partagé entre le pool (qui écrit la demande) et le thread du décodeur (qui la lit).
struct Shared {
    request: Mutex<Request>,
    stop: AtomicBool,
}

impl Shared {
    fn request(&self) -> Request {
        *self
            .request
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn set_request(&self, request: Request) {
        *self
            .request
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = request;
    }
}

/// Un clip en cours de décodage.
struct ClipWorker {
    /// Le clip tel qu'il était au lancement : s'il change dans le projet, on relance.
    clip: Clip,
    /// Plage de lecture (poignées des transitions comprises, V4) : relance si elle change.
    span: (Flicks, Flicks),
    file: VideoFile,
    still: bool,
    shared: Arc<Shared>,
    /// Numéro de la demande en cours : les frames d'une demande plus ancienne sont jetées.
    generation: u64,
    frames: Receiver<(u64, ClipFrame)>,
    /// Prochaine frame reçue, pas encore due (aussi l'image suivante du mélange d'images).
    pending: Option<ClipFrame>,
    /// Au moins une frame reçue pour la demande en cours.
    received: bool,
    /// Horodatage (temps du média) et moment de réception de la dernière frame vidéo rendue :
    /// le mélange d'images (0.6.5) la mêle à `pending`.
    shown: Option<(Flicks, Instant)>,
    /// Le thread a terminé (erreur, image envoyée) : plus rien à attendre.
    finished: bool,
}

impl Drop for ClipWorker {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// Résultat d'un tour de rendu pour un clip.
pub struct Pulled {
    /// Frame à envoyer au GPU (la plus récente déjà due), s'il y en a une nouvelle.
    pub frame: Option<ClipFrame>,
    pub decoded: u32,
    /// Frames décodées mais jamais affichées parce qu'une plus récente était déjà due.
    pub dropped: u32,
}

pub struct VideoPool {
    workers: HashMap<ClipId, ClipWorker>,
    /// Accélération matérielle du dernier décodeur ouvert (pour les stats).
    pub hw_accel: Arc<Mutex<Option<String>>>,
    options: DecoderOptions,
    use_proxies: bool,
    cache: Arc<Mutex<FrameCache>>,
    /// Numéro du dernier préchargement : un préchargement dépassé s'arrête.
    warm_generation: Arc<AtomicU64>,
    /// Zéro-copie (0.3) : les décodeurs matériels rendent des images restées sur le GPU.
    /// Seul le lecteur l'active (l'export et ses aperçus lisent les plans CPU).
    gpu_frames: bool,
}

/// Zéro-copie (0.3, macOS) activé, sauf `BOBINE_ZERO_COPY=0` (repli sur l'ancien chemin, lu
/// au lancement : diagnostic ou mesure avant / après).
pub fn zero_copy_enabled() -> bool {
    cfg!(target_os = "macos") && std::env::var("BOBINE_ZERO_COPY").map_or(true, |v| v != "0")
}

fn lock_cache(cache: &Mutex<FrameCache>) -> std::sync::MutexGuard<'_, FrameCache> {
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl VideoPool {
    /// `keep_10bit` : le GPU sait afficher du P010 (sinon conversion en 8 bits au décodage).
    pub fn new(keep_10bit: bool, cache_budget: usize) -> VideoPool {
        VideoPool {
            workers: HashMap::new(),
            hw_accel: Arc::default(),
            options: DecoderOptions {
                keep_10bit,
                ..DecoderOptions::default()
            },
            use_proxies: true,
            cache: Arc::new(Mutex::new(FrameCache::new(cache_budget))),
            warm_generation: Arc::default(),
            gpu_frames: false,
        }
    }

    /// Zéro-copie (0.3) : pris en compte par les décodeurs lancés ensuite.
    pub fn enable_gpu_frames(&mut self, enabled: bool) {
        self.gpu_frames = enabled;
    }

    /// Proxys ou originaux (bouton du viewer). Les décodeurs concernés sont relancés.
    pub fn set_use_proxies(&mut self, timeline: &Timeline, use_proxies: bool, now: Flicks) {
        self.use_proxies = use_proxies;
        self.sync(timeline, now);
    }

    /// Mémoire occupée par le cache de frames.
    pub fn cache_bytes(&self) -> usize {
        lock_cache(&self.cache).used_bytes()
    }

    /// Nombre de clips visibles lus depuis leur proxy.
    pub fn proxy_layers(&self) -> u32 {
        self.workers.values().filter(|w| w.file.is_proxy).count() as u32
    }

    /// Garde un décodeur pour chaque clip visible entre `now` et `now + PREOPEN`, relance ceux
    /// dont le clip ou le fichier lu ont changé, arrête les autres.
    pub fn sync(&mut self, timeline: &Timeline, now: Flicks) {
        let horizon = now + PREOPEN;
        let wanted: Vec<PlayedClip> = video_clips_in_range(&timeline.sequence, now, horizon)
            .into_iter()
            // Un texte est dessiné par `graphics_layers`, pas décodé ici.
            .filter(|p| p.clip.media().and_then(|m| timeline.source(m)).is_some())
            .collect();

        self.workers
            .retain(|id, _| wanted.iter().any(|p| &p.clip.id == id));
        for played in wanted {
            let clip = &played.clip;
            let Some(media) = clip.media() else {
                continue;
            };
            let Some(source) = timeline.source(media) else {
                continue;
            };
            // SVG (0.6-D) : dessiné à l'échelle d'affichage par `graphics_layers`, pas décodé.
            // Composition HyperFrames (0.9) : pas de décodeur FFmpeg (rendu au lot 2c).
            if source.vector || source.composition {
                continue;
            }
            // Lecture inverse (E1) : le proxy (toutes images clés) s'il existe, même si les
            // originaux sont demandés : reculer dans un original coûte cher.
            let file = VideoFile::choose(source, self.use_proxies || clip.props.reversed);
            let span = (played.start, played.end);
            let up_to_date = self.workers.get_mut(&clip.id).is_some_and(|w| {
                let same = same_decoding(&w.clip, clip) && w.file == file && w.span == span;
                // Opacité, transform, effets… : le décodeur continue, seule sa copie change.
                if same {
                    w.clip = clip.clone();
                }
                same
            });
            if !up_to_date {
                let still = timeline.is_still(media);
                let worker = self.spawn(clip.clone(), span, file, still, now);
                self.workers.insert(clip.id.clone(), worker);
            }
        }
    }

    /// Seek : chaque décodeur repart de `now`, sans être rouvert. Renvoie, pour les clips
    /// dont une frame proche est en cache, cette frame à afficher tout de suite (la frame
    /// exacte suit quand le décodeur la livre). À l'arrêt (`paused`), précharge ±1 s autour
    /// de la tête de lecture pour les clips lus depuis leur proxy.
    pub fn seek(
        &mut self,
        timeline: &Timeline,
        now: Flicks,
        paused: bool,
    ) -> Vec<(ClipId, ClipFrame)> {
        self.sync(timeline, now);
        let warm = self.warm_generation.fetch_add(1, Ordering::Relaxed) + 1;
        let mut provisional = Vec::new();
        for (id, worker) in &mut self.workers {
            if worker.still {
                continue; // une image fixe n'a rien à rechercher
            }
            worker.generation += 1;
            worker.pending = None;
            worker.received = false;
            let start = now.max(worker.span.0);
            worker.shared.set_request(Request {
                generation: worker.generation,
                start,
            });

            let clip = &worker.clip;
            let media_time = clip.source_time_at(start - clip.timeline_start);
            let cached =
                lock_cache(&self.cache).nearest(&worker.file.path, media_time, NEAREST_MAX_GAP);
            if let Some(frame) = cached {
                let shown_from = frame.pts - FRAME_TOLERANCE;
                let time = start.max(clip.timeline_start + clip.local_at_source(shown_from));
                worker.shown = Some((frame.pts, Instant::now()));
                provisional.push((id.clone(), ClipFrame::Video { time, frame }));
            }
            if paused && worker.file.is_proxy {
                spawn_warm(
                    worker.file.clone(),
                    media_time,
                    Arc::clone(&self.cache),
                    Arc::clone(&self.warm_generation),
                    warm,
                );
            }
        }
        provisional
    }

    /// Vrai si un décodeur tourne pour ce clip (clé de calque = id du clip).
    pub fn has_clip(&self, key: &str) -> bool {
        self.workers.keys().any(|id| id.0 == key)
    }

    /// Vrai si le décodeur de `clip` n'a pas encore livré la frame de la position demandée.
    pub fn awaiting_first_frame(&self, clip: &ClipId) -> bool {
        self.workers
            .get(clip)
            .is_some_and(|w| !w.received && !w.finished)
    }

    /// Frame à afficher pour `clip` à l'instant `now`.
    pub fn pull(&mut self, clip: &ClipId, now: Flicks) -> Pulled {
        let mut result = Pulled {
            frame: None,
            decoded: 0,
            dropped: 0,
        };
        let Some(worker) = self.workers.get_mut(clip) else {
            return result;
        };
        loop {
            if worker.pending.is_none() {
                match worker.frames.try_recv() {
                    // Frame d'une demande dépassée (d'avant le dernier seek) : jetée.
                    Ok((generation, _)) if generation != worker.generation => continue,
                    Ok((_, frame)) => {
                        result.decoded += 1;
                        worker.received = true;
                        if let ClipFrame::Video { frame, .. } = &frame {
                            lock_cache(&self.cache).insert(&worker.file.path, Arc::clone(frame));
                        }
                        worker.pending = Some(frame);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        worker.finished = true;
                        break;
                    }
                }
            }
            match worker.pending.take() {
                Some(frame) if frame.time() <= now => {
                    if result.frame.is_some() {
                        result.dropped += 1;
                    }
                    result.frame = Some(frame);
                }
                other => {
                    worker.pending = other;
                    break;
                }
            }
        }
        if let Some(ClipFrame::Video { frame, .. }) = &result.frame {
            worker.shown = Some((frame.pts, Instant::now()));
        }
        result
    }

    /// Mélange d'images (0.6.5) : horodatage (temps du média) de la dernière image vidéo rendue
    /// pour `clip` et l'image qui la suit, déjà décodée mais pas encore due. `None` tant que la
    /// suivante n'est pas arrivée (ou en fin de clip).
    pub fn blend_pair(&self, clip: &ClipId) -> Option<(Flicks, Arc<VideoFrame>)> {
        let worker = self.workers.get(clip)?;
        let (shown, _) = worker.shown?;
        match &worker.pending {
            Some(ClipFrame::Video { frame, .. }) => Some((shown, Arc::clone(frame))),
            _ => None,
        }
    }

    /// Mélange d'images : l'image suivante de `clip` peut encore arriver (le lecteur repasse).
    pub fn awaiting_next_frame(&self, clip: &ClipId) -> bool {
        self.workers.get(clip).is_some_and(|w| {
            w.pending.is_none()
                && !w.finished
                && w.shown
                    .is_some_and(|(_, at)| at.elapsed() < NEXT_FRAME_WAIT)
        })
    }

    fn spawn(
        &self,
        clip: Clip,
        span: (Flicks, Flicks),
        file: VideoFile,
        still: bool,
        now: Flicks,
    ) -> ClipWorker {
        let (tx, rx) = mpsc::sync_channel(DECODE_AHEAD);
        // Le clip peut commencer plus tard (pré-ouverture) : on décode depuis son début.
        let request = Request {
            generation: 0,
            start: now.max(span.0),
        };
        let shared = Arc::new(Shared {
            request: Mutex::new(request),
            stop: AtomicBool::new(false),
        });
        tracing::debug!(
            clip = %clip.id.0,
            proxy = file.is_proxy,
            start = request.start.as_seconds_f64(),
            "décodeur de clip lancé"
        );
        let (thread_clip, thread_file, thread_shared) =
            (clip.clone(), file.clone(), Arc::clone(&shared));
        let hw_accel = Arc::clone(&self.hw_accel);
        // Un proxy MJPEG se décode vite en logiciel (aucun décodeur matériel ne le prend) :
        // pas de tentative matérielle. Un proxy ProRes passe par VideoToolbox (0.3).
        let options = DecoderOptions {
            hardware: file.hardware,
            ..self.options
        };
        // Pas en lecture inverse : un morceau de 0,4 s garderait des dizaines de tampons du décodeur.
        let gpu_frames = self.gpu_frames && options.hardware && !clip.props.reversed;
        let spawned = thread::Builder::new()
            .name("clip-video".into())
            .spawn(move || {
                if still {
                    decode_still(&thread_file.path, &tx);
                } else {
                    decode_clip(
                        &thread_clip,
                        span.1,
                        &thread_file,
                        options,
                        gpu_frames,
                        &tx,
                        &thread_shared,
                        &hw_accel,
                    );
                }
            });
        if let Err(e) = spawned {
            tracing::error!(error = %e, "impossible de lancer un décodeur de clip");
        }
        ClipWorker {
            clip,
            span,
            file,
            still,
            shared,
            generation: 0,
            frames: rx,
            pending: None,
            received: false,
            shown: None,
            finished: false,
        }
    }
}

fn decode_still(path: &std::path::Path, tx: &SyncSender<(u64, ClipFrame)>) {
    match decode_still_rgba(path) {
        Ok(image) => {
            let _ = tx.send((0, ClipFrame::Still(image)));
        }
        Err(e) => tracing::warn!(error = %e, path = %path.display(), "image illisible"),
    }
}

/// Ce qui change les images à décoder : le média, la plage lue, la place sur la timeline, la
/// vitesse et le sens. Le reste (transform, opacité, effets, volume) se règle au compositing :
/// relancer le décodeur à chaque image d'un geste dans le viewer faisait saccader une source 4K
/// et grimper la mémoire (audit viewer-1).
fn same_decoding(a: &Clip, b: &Clip) -> bool {
    a.source == b.source
        && a.source_in == b.source_in
        && a.duration == b.duration
        && a.timeline_start == b.timeline_start
        && a.props.speed == b.props.speed
        && a.props.reversed == b.props.reversed
}

/// Précharge dans le cache les frames du proxy autour de `media_time` (±1 s), pour que les
/// petits déplacements à l'arrêt (flèches, scrubbing court) s'affichent instantanément.
fn spawn_warm(
    file: VideoFile,
    media_time: Flicks,
    cache: Arc<Mutex<FrameCache>>,
    latest: Arc<AtomicU64>,
    generation: u64,
) {
    let spawned = thread::Builder::new()
        .name("clip-warm".into())
        .spawn(move || {
            let superseded = || latest.load(Ordering::Relaxed) != generation;
            // Laisse d'abord le décodeur principal livrer la frame exacte.
            thread::sleep(Duration::from_millis(30));
            if superseded() {
                return;
            }
            let options = DecoderOptions {
                hardware: false,
                ..DecoderOptions::default()
            };
            let Ok(mut decoder) = VideoDecoder::open(&file.path, options) else {
                return;
            };
            let from = (media_time - WARM_AROUND).max(Flicks::ZERO);
            let mut next = decoder.seek_unless(from, superseded).ok().flatten();
            while let Some(frame) = next {
                if superseded() || frame.pts > media_time + WARM_AROUND {
                    return;
                }
                lock_cache(&cache).insert(&file.path, Arc::new(file.fix(frame)));
                next = decoder.next_frame().ok().flatten();
            }
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "préchargement impossible");
    }
}

/// Ce que doit faire le décodeur après une tentative d'envoi.
enum Next {
    Continue,
    /// Nouvelle demande (seek) : repartir de sa position.
    NewRequest,
    Stop,
}

/// Décode `clip` en suivant les demandes du pool (position de départ, puis seeks), jusqu'à
/// `end` (fin de sa plage de lecture, poignée de transition comprise).
#[allow(clippy::too_many_arguments)]
fn decode_clip(
    clip: &Clip,
    end: Flicks,
    file: &VideoFile,
    options: DecoderOptions,
    gpu_frames: bool,
    tx: &SyncSender<(u64, ClipFrame)>,
    shared: &Shared,
    hw_accel: &Mutex<Option<String>>,
) {
    let mut decoder = match VideoDecoder::open(&file.path, options) {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!(error = %e, path = %file.path.display(), "ouverture du décodeur impossible");
            return;
        }
    };
    decoder.set_gpu_frames(gpu_frames);
    if let Ok(mut hw) = hw_accel.lock() {
        *hw = decoder.hw_accel().map(str::to_owned);
    }

    // `'requests:` nomme la boucle : `continue 'requests` repart d'une nouvelle demande
    // depuis une boucle imbriquée.
    'requests: loop {
        let request = shared.request();
        let superseded = || {
            shared.stop.load(Ordering::Relaxed) || shared.request().generation != request.generation
        };
        let outcome = if clip.props.reversed {
            send_backwards(
                clip,
                end,
                file,
                &mut decoder,
                tx,
                shared,
                request,
                &superseded,
            )
        } else {
            send_forwards(
                clip,
                end,
                file,
                &mut decoder,
                tx,
                shared,
                request,
                &superseded,
            )
        };
        match outcome {
            Next::Continue => {}
            Next::NewRequest => continue 'requests,
            Next::Stop => return,
        }
        // Fin du clip (ou seek abandonné) : on attend une nouvelle demande ou l'arrêt.
        loop {
            if shared.stop.load(Ordering::Relaxed) {
                return;
            }
            if shared.request().generation != request.generation {
                continue 'requests;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Lecture vers l'avant (vitesse comprise) à partir de la demande.
#[allow(clippy::too_many_arguments)]
fn send_forwards(
    clip: &Clip,
    end: Flicks,
    file: &VideoFile,
    decoder: &mut VideoDecoder,
    tx: &SyncSender<(u64, ClipFrame)>,
    shared: &Shared,
    request: Request,
    superseded: &dyn Fn() -> bool,
) -> Next {
    // Temps de timeline ↔ temps du média, selon la vitesse du clip (V4).
    let to_timeline = |pts: Flicks| {
        (clip.timeline_start + clip.local_at_source(pts - FRAME_TOLERANCE)).max(request.start)
    };
    let source_start = clip.source_time_at(request.start - clip.timeline_start) + FRAME_TOLERANCE;
    let mut next = match decoder.seek_forward_unless(source_start, FORWARD_SKIP, superseded) {
        Ok(frame) => frame,
        Err(e) => {
            tracing::warn!(error = %e, "seek impossible");
            return Next::Stop;
        }
    };
    // Envoie les frames de cette demande jusqu'à la fin du clip ou une nouvelle demande.
    while let Some(frame) = next {
        let time = to_timeline(frame.pts);
        if time >= end {
            break;
        }
        let frame = Arc::new(file.fix(frame));
        match send(
            tx,
            shared,
            request.generation,
            ClipFrame::Video { time, frame },
        ) {
            Next::Continue => {}
            other => return other,
        }
        next = match decoder.next_frame() {
            Ok(frame) => frame,
            Err(e) => {
                tracing::warn!(error = %e, "erreur de décodage, arrêt du clip");
                None
            }
        };
    }
    Next::Continue
}

/// Lecture inverse (E1) : morceaux de `REVERSE_CHUNK` décodés vers l'avant puis envoyés du
/// plus récent au plus ancien. Le décodeur n'est jamais relancé, seulement repositionné.
#[allow(clippy::too_many_arguments)]
fn send_backwards(
    clip: &Clip,
    end: Flicks,
    file: &VideoFile,
    decoder: &mut VideoDecoder,
    tx: &SyncSender<(u64, ClipFrame)>,
    shared: &Shared,
    request: Request,
    superseded: &dyn Fn() -> bool,
) -> Next {
    // Borne haute (exclue) de ce qui reste à montrer, en temps du média.
    let mut cursor =
        clip.source_time_at(request.start - clip.timeline_start) + FRAME_TOLERANCE + Flicks(1);
    while cursor > Flicks::ZERO {
        let from = (cursor - REVERSE_CHUNK).max(Flicks::ZERO);
        let frames = match decode_chunk(decoder, from, cursor, superseded) {
            Ok(frames) => frames,
            Err(e) => {
                tracing::warn!(error = %e, "lecture inverse impossible");
                return Next::Stop;
            }
        };
        if superseded() {
            return Next::NewRequest;
        }
        // Chaque frame s'affiche dès que le temps du média passe sous la frame suivante.
        let mut upper = cursor;
        for frame in frames.iter().rev() {
            let shown_from = upper - FRAME_TOLERANCE - Flicks(1);
            let time = (clip.timeline_start + clip.local_at_source(shown_from)).max(request.start);
            if time >= end {
                return Next::Continue;
            }
            upper = frame.pts;
            let frame = Arc::new(file.fix(frame.clone()));
            match send(
                tx,
                shared,
                request.generation,
                ClipFrame::Video { time, frame },
            ) {
                Next::Continue => {}
                other => return other,
            }
        }
        // Morceau suivant : juste avant la plus ancienne frame envoyée (toujours en reculant).
        cursor = match frames.first() {
            Some(first) if first.pts < cursor => first.pts,
            _ => from,
        };
    }
    Next::Continue
}

/// Frames du média entre `from` et `to` (exclu), dans l'ordre : la frame affichée à `from`
/// (qui peut commencer un peu avant), puis les suivantes. Partagé avec l'export.
pub fn decode_chunk(
    decoder: &mut VideoDecoder,
    from: Flicks,
    to: Flicks,
    superseded: &dyn Fn() -> bool,
) -> Result<Vec<VideoFrame>, editor_media::MediaError> {
    let mut frames = Vec::new();
    let mut next = decoder.seek_unless(from, superseded)?;
    while let Some(frame) = next {
        if frame.pts >= to || superseded() {
            break;
        }
        frames.push(frame);
        next = decoder.next_frame()?;
    }
    Ok(frames)
}

/// Envoie une frame au rendu. Si le canal est plein (le rendu n'en a pas encore besoin),
/// on attend en surveillant les nouvelles demandes et l'arrêt : un `send` bloquant
/// empêcherait de réagir à un seek.
fn send(
    tx: &SyncSender<(u64, ClipFrame)>,
    shared: &Shared,
    generation: u64,
    frame: ClipFrame,
) -> Next {
    let mut item = (generation, frame);
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            return Next::Stop;
        }
        if shared.request().generation != generation {
            return Next::NewRequest;
        }
        match tx.try_send(item) {
            Ok(()) => return Next::Continue,
            Err(TrySendError::Full(back)) => {
                item = back;
                thread::sleep(Duration::from_millis(2));
            }
            Err(TrySendError::Disconnected(_)) => return Next::Stop,
        }
    }
}

#[cfg(test)]
mod decoding_tests {
    use super::*;
    use editor_core::ids::MediaId;
    use editor_core::model::{Animatable, ClipProps, ClipSource};

    fn clip() -> Clip {
        Clip {
            id: ClipId::new("c"),
            source: ClipSource::Media {
                id: MediaId::new("m"),
            },
            link: None,
            timeline_start: Flicks::ZERO,
            source_in: Flicks::ZERO,
            duration: Flicks::from_seconds(4),
            enabled: true,
            audio_stream: 0,
            props: ClipProps::default(),
        }
    }

    #[test]
    fn moving_a_clip_in_the_viewer_keeps_its_decoder() {
        let mut moved = clip();
        moved.props.opacity = Animatable::Static(0.5);
        assert!(same_decoding(&clip(), &moved));
    }

    #[test]
    fn trimming_a_clip_restarts_its_decoder() {
        let mut trimmed = clip();
        trimmed.source_in = Flicks::from_seconds(1);
        assert!(!same_decoding(&clip(), &trimmed));
    }
}
