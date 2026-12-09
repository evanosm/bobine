//! Aperçu en direct des compositions HyperFrames (0.9, lot 2e). Tant que le rendu d'une composition
//! n'est pas en cache, ses images viennent d'un Chromium piloté par Bobine (`chrome.rs`) : la page
//! est placée à l'instant voulu, capturée en PNG (demi-résolution, alpha), décodée, puis montrée
//! par `GraphicLayers` comme un calque ordinaire (ordre, placement, mode de fusion, masques : le
//! même chemin que le rendu en cache, qui la remplace image par image dès qu'il est prêt).
//!
//! Une capture coûte ~50 ms par page (cadence de composition de Chromium, pas le calcul) : 4 pages
//! en parallèle donnent 40 à 80 i/s (banc du 2026-12-09). Pour que l'attente ne se voie pas :
//! - l'image à la tête de lecture passe d'abord ; une demande dépassée n'est jamais capturée ;
//! - autour de la tête, les images se calculent d'avance, une sur huit puis on comble (le rythme
//!   est juste tout de suite, le mouvement se lisse ensuite) ; en lecture, à partir d'un peu en
//!   avant de la tête (le temps d'une capture) ;
//! - la plus proche image prête (une demi-seconde au plus) reste montrée en attendant, jamais un
//!   trou ; après un changement de réglage, celle de l'ancien réglage, le temps du rechargement ;
//! - Chromium est lancé dès qu'une composition sans rendu est sur la timeline, ses pages chargées
//!   avant qu'on y arrive ; il se ferme une minute après la dernière.
//!
//! Mémoire bornée (`MAX_BYTES`) : les images les plus loin de la tête partent d'abord.

mod chrome;
mod serve;

use crate::timeline::Timeline;
use editor_core::ids::ClipId;
use editor_core::playback::{LayerContent, VideoLayer};
use editor_core::{Flicks, Rational};
use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::Type;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Pages capturées en parallèle (débit mesuré : 4 pages ≈ 43 i/s sur une bande à flous).
const MAX_PAGES: usize = 4;
/// Images gardées en mémoire, toutes compositions comprises.
const MAX_BYTES: usize = 512 * 1024 * 1024;
/// Plus grand côté d'une image capturée (1080 × 1920 → 540 × 960).
const LONG_SIDE: f64 = 960.0;
/// Écart maximal entre l'image voulue et celle montrée à sa place.
const NEAR_SECONDS: f64 = 0.5;
/// Images calculées d'avance après la tête de lecture, en lecture et à l'arrêt.
const AHEAD_PLAYING: f64 = 4.0;
const AHEAD_PAUSED: f64 = 6.0;
/// À l'arrêt, images gardées juste avant la tête (petit retour en arrière).
const BEHIND_PAUSED: f64 = 1.0;
/// En lecture, on capture à partir d'un peu en avant : l'image doit arriver avant la tête.
const LEAD_SECONDS: f64 = 0.15;
/// Pas de la première passe autour de la tête, puis divisés par deux.
const STEPS: [i64; 4] = [8, 4, 2, 1];
/// Chromium fermé après une minute sans composition à montrer.
const IDLE_CLOSE: Duration = Duration::from_secs(60);
/// Images d'un ancien réglage gardées au plus ce temps.
const STALE_FOR: Duration = Duration::from_secs(10);
/// Délais de chargement d'une page, un par essai (une page ordinaire est prête en 0,3 s).
const LOAD_TIMEOUTS: [Duration; 3] = [
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(20),
];
const NOT_READY: &str = "page jamais prête";
/// Lancements ratés de suite avant d'abandonner l'aperçu pour la session.
const MAX_LAUNCH_FAILURES: u32 = 3;

/// Une image capturée, RGBA prémultiplié.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Une composition (page et réglages) à montrer : la clé est le fichier de son rendu en cache.
struct Doc {
    page: PathBuf,
    values: String,
    fps: Rational,
    width: u32,
    height: u32,
    /// Dernière image de la composition.
    last: i64,
    frames: BTreeMap<i64, Arc<Frame>>,
    /// Images en cours de capture.
    busy: HashSet<i64>,
    /// Image à la tête de lecture (ou au début du clip quand il n'est pas à l'image).
    playhead: i64,
    shown: bool,
    /// Distance du clip à la tête de lecture, en secondes (0 à l'image) : ordre de préparation.
    distance: f64,
    clips: Vec<ClipId>,
    /// Page en échec (chargement, boucle sans fin) : plus essayée pendant la session.
    failed: bool,
    /// Pages qui lui reviennent.
    pages: usize,
}

impl Doc {
    fn frames_near(&self) -> i64 {
        (NEAR_SECONDS * self.fps.as_f64()).ceil() as i64
    }

    fn scale(&self) -> f64 {
        (LONG_SIDE / f64::from(self.width.max(self.height).max(1))).min(1.0)
    }

    fn frame_bytes(&self) -> usize {
        let scale = self.scale();
        let w = (f64::from(self.width) * scale).ceil() as usize;
        let h = (f64::from(self.height) * scale).ceil() as usize;
        (w * h * 4).max(1)
    }
}

/// Images d'une page dont le réglage vient de changer.
struct Stale {
    since: Instant,
    fps: Rational,
    frames: BTreeMap<i64, Arc<Frame>>,
}

#[derive(Default)]
struct Live {
    docs: HashMap<PathBuf, Doc>,
    stale: HashMap<PathBuf, Stale>,
    /// Clips dont le rendu est en cache (trait plein sur la timeline).
    rendered: Vec<ClipId>,
    playing: bool,
    bytes: usize,
    /// Composition chargée (ou en chargement) par chaque page, par numéro de page.
    loaded: Vec<Option<PathBuf>>,
    /// Change à chaque lancement et arrêt de Chromium : les pages d'avant s'arrêtent.
    epoch: u64,
    /// Chromium perdu : relancé par `run`.
    dead: bool,
    /// Changement de ce que montre la timeline (trait des images prêtes).
    version: u64,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static CHROME: OnceLock<Option<PathBuf>> = OnceLock::new();
/// Tour de chargement des pages (voir `capture_loop`).
static LOADING: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, Option<Live>> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

fn chrome() -> Option<&'static PathBuf> {
    CHROME.get_or_init(chrome::find).as_ref()
}

/// Ce que la timeline montre des compositions : images prêtes (secondes de la composition) et
/// rendus en cache, par clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct CompositionCache {
    pub clips: Vec<ClipCache>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ClipCache {
    pub clip: ClipId,
    /// Plages prêtes `[début, fin[` en secondes de la composition.
    pub ready: Vec<[f64; 2]>,
    pub rendered: bool,
}

/// Lance la boucle de l'aperçu. `wake` redemande une image au lecteur (image arrivée à la tête
/// de lecture, à l'arrêt) ; `listener` reçoit l'état des images prêtes (≤ 4 fois par seconde).
pub fn start(
    wake: Box<dyn Fn() + Send + Sync>,
    listener: Box<dyn Fn(CompositionCache) + Send + Sync>,
) {
    let _ = WAKE.set(wake);
    std::thread::spawn(move || run(&*listener));
}

/// Redemande une image au lecteur (aussi appelé quand un rendu en cache arrive).
pub fn wake() {
    if let Some(wake) = WAKE.get() {
        wake();
    }
}

/// Lecteur, à chaque image : les compositions de la timeline, celles à l'image (`layers`) d'abord.
pub fn publish(timeline: &Timeline, layers: &[VideoLayer], now: Flicks, playing: bool) {
    let mut wanted: HashMap<PathBuf, Doc> = HashMap::new();
    let mut rendered = Vec::new();
    for clip in timeline.sequence.tracks.iter().flat_map(|t| t.clips.iter()) {
        let Some(source) = clip
            .media()
            .and_then(|m| timeline.source(m))
            .filter(|s| s.composition && clip.enabled)
        else {
            continue;
        };
        let values = clip.props.composition_values.as_deref();
        let Some(file) = crate::compositions::cache_file(&source.path, values) else {
            continue;
        };
        if file.is_file() {
            rendered.push(clip.id.clone());
            continue;
        }
        let fps = source.info.fps;
        let at_playhead = layers.iter().find_map(|l| match &l.content {
            LayerContent::Media { source_time, .. } if l.clip == clip.id => Some(*source_time),
            _ => None,
        });
        let (time, distance) = match at_playhead {
            Some(time) => (time, 0.0),
            None => {
                let ahead = (clip.timeline_start - now).as_seconds_f64();
                let behind = (now - clip.end()).as_seconds_f64();
                // Un clip déjà passé compte plus loin qu'un clip à venir à la même distance.
                let distance = if ahead >= 0.0 { ahead } else { behind * 4.0 };
                (clip.source_time_at(Flicks::ZERO), distance.max(0.0))
            }
        };
        let playhead = crate::compositions::frame_at(time, fps);
        let doc = wanted.entry(file).or_insert_with(|| Doc {
            page: source.path.clone(),
            values: values.map_or("{}".to_owned(), |v| {
                serde_json::to_string(v).unwrap_or_else(|_| "{}".into())
            }),
            fps,
            width: source.info.width,
            height: source.info.height,
            last: Flicks(source.info.duration.0 - 1)
                .to_frame_floor(fps)
                .max(0),
            frames: BTreeMap::new(),
            busy: HashSet::new(),
            playhead,
            shown: false,
            distance: f64::MAX,
            clips: Vec::new(),
            failed: false,
            pages: 0,
        });
        let shown = at_playhead.is_some();
        if (shown && !doc.shown) || (!doc.shown && distance < doc.distance) {
            doc.playhead = playhead;
            doc.distance = distance;
        }
        doc.shown |= shown;
        doc.clips.push(clip.id.clone());
    }
    let mut guard = lock();
    let live = guard.get_or_insert_with(Live::default);
    if chrome().is_none() {
        wanted.clear();
    }
    let mut changed = live.rendered != rendered || live.playing != playing;
    live.rendered = rendered;
    live.playing = playing;
    // Compositions qui ne sont plus voulues : leurs images près de la tête servent encore le temps
    // que le nouveau réglage se charge.
    let gone: Vec<PathBuf> = live
        .docs
        .keys()
        .filter(|file| !wanted.contains_key(*file))
        .cloned()
        .collect();
    for file in gone {
        if let Some(doc) = live.docs.remove(&file) {
            let near = doc.frames_near();
            let frames: BTreeMap<i64, Arc<Frame>> = doc
                .frames
                .range(doc.playhead - near..=doc.playhead + near)
                .map(|(k, f)| (*k, f.clone()))
                .collect();
            live.stale.insert(
                doc.page.clone(),
                Stale {
                    since: Instant::now(),
                    fps: doc.fps,
                    frames,
                },
            );
            changed = true;
        }
    }
    for (file, fresh) in wanted {
        match live.docs.get_mut(&file) {
            Some(doc) => {
                changed |= doc.clips != fresh.clips;
                doc.playhead = fresh.playhead;
                doc.shown = fresh.shown;
                doc.distance = fresh.distance;
                doc.clips = fresh.clips;
            }
            None => {
                live.docs.insert(file, fresh);
                changed = true;
            }
        }
    }
    share_pages(live);
    if changed {
        live.version += 1;
    }
    CHANGED.notify_all();
}

/// Ordre de préparation : à l'image d'abord, puis du plus proche au plus loin.
fn priority(docs: &HashMap<PathBuf, Doc>) -> Vec<PathBuf> {
    let mut order: Vec<(&PathBuf, &Doc)> = docs.iter().filter(|(_, d)| !d.failed).collect();
    order.sort_by(|(fa, a), (fb, b)| {
        b.shown
            .cmp(&a.shown)
            .then(a.distance.total_cmp(&b.distance))
            .then(fa.cmp(fb))
    });
    order.into_iter().map(|(f, _)| f.clone()).collect()
}

/// Une page par composition dans l'ordre de préparation, puis le reste aux compositions à
/// l'image (ou à la plus proche s'il n'y en a pas).
fn share_pages(live: &mut Live) {
    let order = priority(&live.docs);
    for doc in live.docs.values_mut() {
        doc.pages = 0;
    }
    let mut left = MAX_PAGES;
    for file in &order {
        if left == 0 {
            break;
        }
        if let Some(doc) = live.docs.get_mut(file) {
            doc.pages = 1;
            left -= 1;
        }
    }
    let shown: Vec<&PathBuf> = order
        .iter()
        .filter(|f| live.docs.get(*f).is_some_and(|d| d.shown))
        .collect();
    let favoured: Vec<&PathBuf> = if shown.is_empty() {
        order.iter().take(1).collect()
    } else {
        shown
    };
    let mut i = 0;
    while left > 0 && !favoured.is_empty() {
        if let Some(doc) = live.docs.get_mut(favoured[i % favoured.len()]) {
            doc.pages += 1;
        }
        left -= 1;
        i += 1;
    }
}

/// Image à montrer pour l'image `index` de la composition rendue dans `file` (page `page`) :
/// celle-là si elle est prête, sinon la plus proche (une demi-seconde au plus), d'abord avant.
/// Renvoie aussi son numéro.
pub fn frame(file: &Path, page: &Path, index: i64) -> Option<(Arc<Frame>, i64)> {
    let guard = lock();
    let live = guard.as_ref()?;
    if let Some(doc) = live.docs.get(file)
        && let Some(found) = nearest(&doc.frames, index, doc.frames_near())
    {
        return Some(found);
    }
    let stale = live.stale.get(page)?;
    let near = (NEAR_SECONDS * stale.fps.as_f64()).ceil() as i64;
    nearest(&stale.frames, index, near)
}

fn nearest(frames: &BTreeMap<i64, Arc<Frame>>, index: i64, near: i64) -> Option<(Arc<Frame>, i64)> {
    let before = frames.range(index - near..=index).next_back();
    let after = || frames.range(index..=index + near).next();
    before.or_else(after).map(|(k, frame)| (frame.clone(), *k))
}

/// Prochaine image à capturer pour `doc`, ou `None` si tout ce qui sert est prêt.
fn next_job(doc: &Doc, playing: bool, budget: usize) -> Option<i64> {
    let fps = doc.fps.as_f64();
    let p = doc.playhead.clamp(0, doc.last);
    let free = |f: i64| !doc.frames.contains_key(&f) && !doc.busy.contains(&f);
    if !playing && free(p) {
        return Some(p);
    }
    let seconds = if playing { AHEAD_PLAYING } else { AHEAD_PAUSED };
    let ahead = ((seconds * fps) as i64).min(budget as i64);
    let start = if playing {
        p + (LEAD_SECONDS * fps).ceil() as i64
    } else {
        p
    };
    let end = (p + ahead).min(doc.last);
    for step in STEPS {
        // Premier multiple du pas à partir de `start` : les passes suivantes complètent.
        let mut f = start + (step - start.rem_euclid(step)) % step;
        while f <= end {
            if free(f) {
                return Some(f);
            }
            f += step;
        }
    }
    if !playing {
        let behind = (BEHIND_PAUSED * fps) as i64;
        return (p.saturating_sub(behind).max(0)..p)
            .rev()
            .find(|f| free(*f));
    }
    None
}

/// Images que chaque composition préparée peut garder.
fn budget(live: &Live, doc: &Doc) -> usize {
    let active = live.docs.values().filter(|d| d.pages > 0).count().max(1);
    MAX_BYTES / active / doc.frame_bytes()
}

enum Task {
    Load {
        file: PathBuf,
        page: PathBuf,
        values: String,
        width: u32,
        height: u32,
    },
    Capture {
        file: PathBuf,
        index: i64,
        seconds: f64,
        width: u32,
        height: u32,
        scale: f64,
    },
    Wait,
}

/// Ce que la page `id` fait ensuite. Elle reste sur sa composition tant qu'elle y a du travail
/// et qu'elle n'y est pas en trop ; sinon elle va là où il manque une page.
fn choose(live: &mut Live, id: usize, loaded: Option<&PathBuf>) -> Task {
    let count = |live: &Live, file: &PathBuf| {
        live.loaded
            .iter()
            .filter(|l| l.as_ref() == Some(file))
            .count()
    };
    let job = |live: &Live, file: &PathBuf| {
        live.docs
            .get(file)
            .filter(|d| !d.failed)
            .and_then(|d| next_job(d, live.playing, budget(live, d)))
    };
    let capture = |live: &mut Live, file: &PathBuf, index: i64| {
        let doc = live.docs.get_mut(file)?;
        doc.busy.insert(index);
        Some(Task::Capture {
            file: file.clone(),
            index,
            seconds: Flicks::from_frame(index, doc.fps).as_seconds_f64(),
            width: doc.width,
            height: doc.height,
            scale: doc.scale(),
        })
    };
    let order = priority(&live.docs);
    let mine = loaded.filter(|f| live.docs.get(*f).is_some_and(|d| !d.failed));
    if let Some(file) = mine
        && count(live, file) <= live.docs.get(file).map_or(0, |d| d.pages)
        && let Some(index) = job(live, file)
        && let Some(task) = capture(live, file, index)
    {
        return task;
    }
    let short = order.iter().find(|f| {
        Some(*f) != mine
            && count(live, f) < live.docs.get(*f).map_or(0, |d| d.pages)
            && job(live, f).is_some()
    });
    if let Some(file) = short.cloned() {
        return load(live, id, &file);
    }
    if let Some(file) = mine
        && let Some(index) = job(live, file)
        && let Some(task) = capture(live, file, index)
    {
        return task;
    }
    // Sans travail ici : aider la première composition qui en a.
    let busy = order
        .iter()
        .find(|f| Some(*f) != mine && job(live, f).is_some());
    match busy.cloned() {
        Some(file) => load(live, id, &file),
        None => Task::Wait,
    }
}

fn load(live: &mut Live, id: usize, file: &PathBuf) -> Task {
    let Some(doc) = live.docs.get(file) else {
        return Task::Wait;
    };
    let task = Task::Load {
        file: file.clone(),
        page: doc.page.clone(),
        values: doc.values.clone(),
        width: doc.width,
        height: doc.height,
    };
    if let Some(slot) = live.loaded.get_mut(id) {
        *slot = Some(file.clone());
    }
    task
}

/// Range l'image capturée, libère la mémoire au-delà de `MAX_BYTES` (les images les plus loin
/// de leur tête de lecture d'abord, anciens réglages avant tout) et réveille le lecteur si elle
/// sert tout de suite.
fn store(live: &mut Live, file: &Path, index: i64, frame: Frame) {
    let Some(doc) = live.docs.get_mut(file) else {
        return;
    };
    doc.busy.remove(&index);
    doc.frames.insert(index, Arc::new(frame));
    let useful_now =
        doc.shown && !live.playing && (index - doc.playhead).abs() <= doc.frames_near();
    live.stale.retain(|_, s| s.since.elapsed() < STALE_FOR);
    if total_bytes(live) > MAX_BYTES {
        live.stale.clear();
    }
    live.bytes = total_bytes(live);
    while live.bytes > MAX_BYTES {
        let farthest = live
            .docs
            .iter()
            .flat_map(|(file, doc)| {
                let lead = doc.distance * doc.fps.as_f64();
                let score = move |f: i64| {
                    let gap = if f >= doc.playhead {
                        f - doc.playhead
                    } else {
                        (doc.playhead - f) * 4
                    };
                    gap as f64 + lead
                };
                let first = doc.frames.keys().next().map(|f| (score(*f), file, *f));
                let last = doc.frames.keys().next_back().map(|f| (score(*f), file, *f));
                first.into_iter().chain(last)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, file, f)| (file.clone(), f));
        let Some((file, f)) = farthest else {
            break;
        };
        if let Some(gone) = live.docs.get_mut(&file).and_then(|d| d.frames.remove(&f)) {
            live.bytes -= gone.pixels.len();
        }
    }
    live.version += 1;
    if useful_now {
        wake();
    }
}

fn total_bytes(live: &Live) -> usize {
    live.docs
        .values()
        .flat_map(|d| d.frames.values())
        .chain(live.stale.values().flat_map(|s| s.frames.values()))
        .map(|f| f.pixels.len())
        .sum()
}

fn run(listener: &(dyn Fn(CompositionCache) + Send + Sync)) {
    let mut failures = 0;
    let mut sent = (u64::MAX, None::<CompositionCache>);
    loop {
        // Attendre une composition à montrer.
        let wanted = {
            let guard = lock();
            guard.as_ref().is_some_and(|l| !l.docs.is_empty())
        };
        report(listener, &mut sent);
        if !wanted || failures >= MAX_LAUNCH_FAILURES {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        if !crate::hf_vendor::ready() {
            crate::hf_vendor::fetch_missing(|| {});
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        let (Some(program), Ok(base)) = (chrome(), serve::start()) else {
            failures = MAX_LAUNCH_FAILURES;
            continue;
        };
        let browser = match chrome::Browser::launch(program) {
            Ok(browser) => browser,
            Err(e) => {
                tracing::warn!(error = %e, "aperçu des compositions : Chromium non lancé");
                failures += 1;
                continue;
            }
        };
        let epoch = {
            let mut guard = lock();
            let live = guard.get_or_insert_with(Live::default);
            live.epoch += 1;
            live.dead = false;
            live.loaded = vec![None; MAX_PAGES];
            live.epoch
        };
        let mut pages = 0;
        for id in 0..MAX_PAGES {
            match browser.new_page() {
                Ok(page) => {
                    pages += 1;
                    std::thread::spawn(move || capture_loop(id, epoch, page, base));
                }
                Err(e) => tracing::warn!(error = %e, "aperçu des compositions : page non ouverte"),
            }
        }
        if pages == 0 {
            failures += 1;
            continue;
        }
        tracing::info!(pages, "aperçu des compositions : Chromium lancé");
        let mut idle_since: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_millis(250));
            report(listener, &mut sent);
            let guard = lock();
            let Some(live) = guard.as_ref() else { break };
            if live.dead {
                failures += 1;
                tracing::warn!("aperçu des compositions : Chromium perdu, relancé");
                break;
            }
            if live.docs.is_empty() {
                let since = *idle_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= IDLE_CLOSE {
                    tracing::info!(
                        "aperçu des compositions : Chromium fermé (plus rien à montrer)"
                    );
                    break;
                }
            } else {
                idle_since = None;
                failures = 0;
            }
        }
        let mut guard = lock();
        if let Some(live) = guard.as_mut() {
            live.epoch += 1;
            live.loaded = vec![None; MAX_PAGES];
            for doc in live.docs.values_mut() {
                doc.busy.clear();
            }
        }
        CHANGED.notify_all();
        drop(guard);
        drop(browser);
    }
}

/// Envoie l'état des images prêtes quand il a changé.
fn report(
    listener: &(dyn Fn(CompositionCache) + Send + Sync),
    sent: &mut (u64, Option<CompositionCache>),
) {
    let cache = {
        let guard = lock();
        let Some(live) = guard.as_ref() else { return };
        if live.version == sent.0 {
            return;
        }
        sent.0 = live.version;
        let mut clips: Vec<ClipCache> = live
            .rendered
            .iter()
            .map(|clip| ClipCache {
                clip: clip.clone(),
                ready: Vec::new(),
                rendered: true,
            })
            .collect();
        for doc in live.docs.values() {
            let ready = ranges(&doc.frames, doc.fps);
            for clip in &doc.clips {
                clips.push(ClipCache {
                    clip: clip.clone(),
                    ready: ready.clone(),
                    rendered: false,
                });
            }
        }
        clips.sort_by(|a, b| a.clip.0.cmp(&b.clip.0));
        CompositionCache { clips }
    };
    if sent.1.as_ref() != Some(&cache) {
        listener(cache.clone());
        sent.1 = Some(cache);
    }
}

/// Plages d'images prêtes, en secondes, `[début, fin[`.
fn ranges(frames: &BTreeMap<i64, Arc<Frame>>, fps: Rational) -> Vec<[f64; 2]> {
    let seconds = |f: i64| Flicks::from_frame(f, fps).as_seconds_f64();
    let mut out: Vec<[f64; 2]> = Vec::new();
    let mut run: Option<(i64, i64)> = None;
    for &f in frames.keys() {
        run = match run {
            Some((start, end)) if f == end + 1 => Some((start, f)),
            Some((start, end)) => {
                out.push([seconds(start), seconds(end + 1)]);
                Some((f, f))
            }
            None => Some((f, f)),
        };
    }
    if let Some((start, end)) = run {
        out.push([seconds(start), seconds(end + 1)]);
    }
    out
}

/// Fil d'une page : charge la composition qui lui revient, capture ses images.
fn capture_loop(id: usize, epoch: u64, mut page: chrome::Page, base: &'static str) {
    let mut loaded: Option<PathBuf> = None;
    let mut nonce = 0u64;
    loop {
        let task = {
            let mut guard = lock();
            loop {
                let Some(live) = guard.as_mut() else { return };
                if live.epoch != epoch {
                    return;
                }
                match choose(live, id, loaded.as_ref()) {
                    Task::Wait => {
                        guard = CHANGED
                            .wait_timeout(guard, Duration::from_millis(250))
                            .unwrap_or_else(|e| e.into_inner())
                            .0;
                    }
                    task => break task,
                }
            }
        };
        let outcome = match task {
            Task::Wait => continue,
            Task::Load {
                file,
                page: html,
                values,
                width,
                height,
            } => {
                let started = Instant::now();
                // Une page charge à la fois : la première est prête plus vite, les autres suivent.
                let _turn = LOADING.lock().unwrap_or_else(|e| e.into_inner());
                // Un Chromium neuf retient parfois une requête 20 s (vu sur une image de la page,
                // cause non trouvée) ; recharger la page la débloque : délais croissants.
                let mut result = Err(chrome::Fault::Page(NOT_READY.into()));
                for timeout in LOAD_TIMEOUTS {
                    nonce += 1;
                    let Some(url) = serve::page_url(base, &html, &values, nonce) else {
                        result = Err(chrome::Fault::Page("page sans nom".into()));
                        break;
                    };
                    result = open(&mut page, &url, nonce, width, height, timeout);
                    if !matches!(&result, Err(chrome::Fault::Page(e)) if e == NOT_READY) {
                        break;
                    }
                }
                drop(_turn);
                match &result {
                    Ok(()) => {
                        tracing::info!(page = %html.display(), ms = started.elapsed().as_millis() as u64, "aperçu des compositions : page chargée");
                        loaded = Some(file.clone());
                    }
                    Err(_) => loaded = None,
                }
                (file, None, result)
            }
            Task::Capture {
                file,
                index,
                seconds,
                width,
                height,
                scale,
            } => match capture(&mut page, seconds, width, height, scale) {
                Ok(frame) => {
                    let mut guard = lock();
                    if let Some(live) = guard.as_mut().filter(|l| l.epoch == epoch) {
                        store(live, &file, index, frame);
                    }
                    continue;
                }
                Err(e) => (file, Some(index), Err(e)),
            },
        };
        let (file, index, Err(fault)) = outcome else {
            continue;
        };
        let mut guard = lock();
        // Chromium arrêté exprès (fermé ou relancé) : l'échec de cette page n'en dit rien.
        let Some(live) = guard.as_mut().filter(|l| l.epoch == epoch) else {
            return;
        };
        if let Some(doc) = live.docs.get_mut(&file) {
            if let Some(index) = index {
                doc.busy.remove(&index);
            }
            // Une page qui répond mal, ou plus du tout (boucle sans fin), n'est plus essayée.
            if !matches!(fault, chrome::Fault::Link(_)) {
                doc.failed = true;
                tracing::warn!(page = %doc.page.display(), error = %fault, "aperçu des compositions : page en échec");
            }
        }
        if let Some(slot) = live.loaded.get_mut(id) {
            *slot = None;
        }
        if !matches!(fault, chrome::Fault::Page(_)) {
            live.dead = true;
            return;
        }
        loaded = None;
    }
}

/// Charge la page à la taille de la composition, fond transparent, et attend qu'elle soit prête.
fn open(
    page: &mut chrome::Page,
    url: &str,
    nonce: u64,
    width: u32,
    height: u32,
    timeout: Duration,
) -> Result<(), chrome::Fault> {
    page.call(
        "Emulation.setDeviceMetricsOverride",
        json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": false }),
    )?;
    page.call(
        "Emulation.setDefaultBackgroundColorOverride",
        json!({ "color": { "r": 0, "g": 0, "b": 0, "a": 0 } }),
    )?;
    let navigated = page.call("Page.navigate", json!({ "url": url }))?;
    if let Some(error) = navigated["errorText"].as_str() {
        return Err(chrome::Fault::Page(error.to_owned()));
    }
    // Tant que l'ancienne page est là (ou entre les deux), la réponse est fausse ou en erreur.
    let ready = format!(
        "(async () => location.search === '?n={nonce}' && window.__bobineReady ? await window.__bobineReady() : false)()"
    );
    let started = Instant::now();
    loop {
        match page.eval(&ready) {
            Ok(serde_json::Value::Bool(true)) => return Ok(()),
            Ok(_) | Err(chrome::Fault::Page(_)) => {}
            Err(fault) => return Err(fault),
        }
        if started.elapsed() > timeout {
            return Err(chrome::Fault::Page(NOT_READY.into()));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Place la page à `seconds` et la capture (PNG rapide, alpha) à l'échelle `scale`.
fn capture(
    page: &mut chrome::Page,
    seconds: f64,
    width: u32,
    height: u32,
    scale: f64,
) -> Result<Frame, chrome::Fault> {
    let placed = page.eval(&format!("window.__bobineSeek({seconds})"))?;
    if placed != serde_json::Value::Bool(true) {
        return Err(chrome::Fault::Page("page sans animation".into()));
    }
    let shot = page.call(
        "Page.captureScreenshot",
        json!({
            "format": "png",
            "optimizeForSpeed": true,
            "fromSurface": true,
            "clip": { "x": 0, "y": 0, "width": width, "height": height, "scale": scale },
        }),
    )?;
    let data = shot["data"]
        .as_str()
        .ok_or_else(|| chrome::Fault::Page("capture vide".into()))?;
    decode(data).map_err(chrome::Fault::Page)
}

/// PNG en base64 → RGBA prémultiplié.
fn decode(data: &str) -> Result<Frame, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| e.to_string())?;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buffer = vec![0; reader.output_buffer_size().ok_or("PNG trop grand")?];
    let info = reader.next_frame(&mut buffer).map_err(|e| e.to_string())?;
    buffer.truncate(info.buffer_size());
    let pixels = match info.color_type {
        png::ColorType::Rgba => premultiply(buffer),
        // `as_chunks` : tranches de 3 octets (un pixel), le reste incomplet est ignoré.
        png::ColorType::Rgb => buffer
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|[r, g, b]| [*r, *g, *b, 255])
            .collect(),
        other => return Err(format!("PNG {other:?} inattendu")),
    };
    Ok(Frame {
        width: info.width,
        height: info.height,
        pixels,
    })
}

fn premultiply(mut pixels: Vec<u8>) -> Vec<u8> {
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        if a < 255 {
            for c in &mut p[..3] {
                *c = ((u16::from(*c) * a + 127) / 255) as u8;
            }
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(playhead: i64) -> Doc {
        Doc {
            page: PathBuf::from("/p/index.html"),
            values: "{}".into(),
            fps: Rational::new(30, 1).unwrap(),
            width: 1080,
            height: 1920,
            last: 299,
            frames: BTreeMap::new(),
            busy: HashSet::new(),
            playhead,
            shown: true,
            distance: 0.0,
            clips: Vec::new(),
            failed: false,
            pages: 1,
        }
    }

    fn frame() -> Arc<Frame> {
        Arc::new(Frame {
            width: 1,
            height: 1,
            pixels: vec![0; 4],
        })
    }

    #[test]
    fn paused_the_frame_at_the_playhead_comes_first_then_one_in_eight_ahead() {
        let mut d = doc(10);
        assert_eq!(next_job(&d, false, 1000), Some(10));
        d.frames.insert(10, frame());
        assert_eq!(next_job(&d, false, 1000), Some(16));
        d.busy.insert(16);
        assert_eq!(next_job(&d, false, 1000), Some(24));
    }

    #[test]
    fn playing_never_asks_for_a_frame_the_playhead_will_have_passed() {
        let d = doc(10);
        let first = next_job(&d, true, 1000).unwrap();
        assert!(first >= 10 + (LEAD_SECONDS * 30.0).ceil() as i64, "{first}");
    }

    #[test]
    fn once_every_frame_ahead_is_ready_paused_fills_just_behind_then_stops() {
        let mut d = doc(100);
        for f in 100..=280 {
            d.frames.insert(f, frame());
        }
        assert_eq!(next_job(&d, false, 1000), Some(99));
        for f in 70..100 {
            d.frames.insert(f, frame());
        }
        assert_eq!(next_job(&d, false, 1000), None);
    }

    #[test]
    fn the_memory_budget_shortens_the_window_ahead() {
        let mut d = doc(0);
        for f in 0..=10 {
            d.frames.insert(f, frame());
        }
        assert_eq!(next_job(&d, false, 10), None);
    }

    #[test]
    fn a_missing_frame_shows_the_nearest_one_before_it_within_half_a_second() {
        let mut frames = BTreeMap::new();
        frames.insert(8, frame());
        frames.insert(40, frame());
        assert_eq!(nearest(&frames, 12, 15).map(|f| f.1), Some(8));
        assert_eq!(nearest(&frames, 30, 15).map(|f| f.1), Some(40));
        assert_eq!(nearest(&frames, 60, 15).map(|f| f.1), None);
    }

    #[test]
    fn ready_frames_become_ranges_in_seconds() {
        let mut frames = BTreeMap::new();
        for f in [0, 1, 2, 8, 16, 17] {
            frames.insert(f, frame());
        }
        let r = ranges(&frames, Rational::new(30, 1).unwrap());
        assert_eq!(r.len(), 3);
        assert!((r[0][1] - 0.1).abs() < 1e-9 && (r[2][0] - 16.0 / 30.0).abs() < 1e-9);
    }

    #[test]
    fn shown_compositions_share_the_pages_and_each_one_gets_at_least_one() {
        let mut live = Live::default();
        let mut later = doc(0);
        later.shown = false;
        later.distance = 3.0;
        live.docs.insert(PathBuf::from("a"), doc(0));
        live.docs.insert(PathBuf::from("b"), doc(0));
        live.docs.insert(PathBuf::from("c"), later);
        share_pages(&mut live);
        let pages = |f: &str| live.docs[Path::new(f)].pages;
        assert_eq!((pages("a"), pages("b"), pages("c")), (2, 1, 1));
    }

    #[test]
    fn a_translucent_pixel_is_premultiplied() {
        assert_eq!(premultiply(vec![200, 100, 0, 128]), vec![100, 50, 0, 128]);
        assert_eq!(premultiply(vec![1, 2, 3, 255]), vec![1, 2, 3, 255]);
    }
}
