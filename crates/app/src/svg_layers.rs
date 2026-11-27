//! Images vectorielles (0.6-D) : un SVG est re-rastérisé à l'échelle où on le voit (net à tout
//! zoom), par le MÊME code au lecteur et à l'export (`graphics_layers`). Fichiers lus une fois,
//! images gardées par taille (un zoom qui revient en arrière ne redessine pas). Au lecteur, lecture
//! et rastérisation sur un fil à part (`in_background`) ; l'export attend la bonne taille.

use editor_media::{Svg, SvgRaster};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

/// Mémoire des images gardées, au plus (la dernière dessinée est toujours gardée).
const RASTER_BUDGET: usize = 256 * 1024 * 1024;
/// Plus petite échelle de rastérisation (un logo réduit à un timbre reste lisible).
const MIN_SCALE: f32 = 1.0 / 16.0;
/// Plus grande échelle (au-delà, le plafond de 8 192 px s'applique de toute façon).
const MAX_SCALE: f32 = 64.0;

/// Échelle de rastérisation d'un SVG affiché à l'échelle `scale` : arrondie au quart d'octave
/// SUPÉRIEUR (jamais moins net qu'à l'écran, au plus 19 % de pixels en trop). Un zoom animé ne
/// redessine qu'à chaque palier. Même règle au lecteur et à l'export : mêmes pixels.
pub fn svg_raster_scale(scale: f32) -> f32 {
    if !scale.is_finite() || scale <= 0.0 {
        return 1.0;
    }
    let s = scale.clamp(MIN_SCALE, MAX_SCALE);
    2f32.powf((s.log2() * 4.0 - 1e-4).ceil() / 4.0)
}

/// Pixels de séquence par pixel du média une fois « ajusté au cadre » (comme un média).
pub fn fit_scale(sequence: (u32, u32), media: (u32, u32)) -> f32 {
    let (mw, mh) = (media.0.max(1) as f32, media.1.max(1) as f32);
    (sequence.0 as f32 / mw).min(sequence.1 as f32 / mh)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct RasterKey {
    path: PathBuf,
    layer: Option<u32>,
    width: u32,
    height: u32,
}

/// Travail confié au fil des SVG (lecteur seulement).
enum Job {
    /// Lire et vérifier un fichier (la première lecture d'un SVG avec du texte charge les
    /// polices du système : plus d'une seconde).
    File(PathBuf),
    Raster(RasterKey, Arc<Svg>),
}

/// Réponse du fil des SVG.
enum Done {
    File(PathBuf, Option<Arc<Svg>>),
    Raster(RasterKey, Option<SvgRaster>),
    /// Image dépassée par une demande plus récente du même calque (zoom animé) : pas dessinée.
    Skipped(RasterKey),
}

/// Fil à part du lecteur : lit et rastérise sans jamais bloquer le fil du rendu.
struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
    files: HashSet<PathBuf>,
    rasters: HashSet<RasterKey>,
    /// Images que le fil n'a pas pu faire (pas redemandées à chaque image).
    failed: HashSet<RasterKey>,
}

impl Worker {
    fn start() -> Option<Worker> {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (outbox, done) = mpsc::channel::<Done>();
        std::thread::Builder::new()
            .name("svg".into())
            .spawn(move || work(&inbox, &outbox))
            .map_err(|e| tracing::warn!(error = %e, "fil des SVG impossible, rendu sur place"))
            .ok()?;
        Some(Worker {
            jobs,
            done,
            files: HashSet::new(),
            rasters: HashSet::new(),
            failed: HashSet::new(),
        })
    }
}

/// Boucle du fil des SVG : les demandes en attente sont prises d'un coup ; pour un même calque,
/// seule la dernière taille demandée est dessinée (un zoom animé ne fait pas la queue).
fn work(inbox: &Receiver<Job>, outbox: &Sender<Done>) {
    while let Ok(first) = inbox.recv() {
        let mut jobs: Vec<Job> = std::iter::once(first).chain(inbox.try_iter()).collect();
        let mut kept: Vec<Job> = Vec::with_capacity(jobs.len());
        // Du plus récent au plus ancien : une image d'un calque déjà vu plus tard est sautée.
        let mut seen: HashSet<(PathBuf, Option<u32>)> = HashSet::new();
        while let Some(job) = jobs.pop() {
            if let Job::Raster(key, _) = &job
                && !seen.insert((key.path.clone(), key.layer))
            {
                if outbox.send(Done::Skipped(key.clone())).is_err() {
                    return;
                }
                continue;
            }
            kept.push(job);
        }
        for job in kept.into_iter().rev() {
            let done = match job {
                Job::File(path) => {
                    let svg = read(&path);
                    Done::File(path, svg)
                }
                Job::Raster(key, svg) => {
                    let raster = draw(&svg, &key);
                    Done::Raster(key, raster)
                }
            };
            if outbox.send(done).is_err() {
                return;
            }
        }
    }
}

fn read(path: &Path) -> Option<Arc<Svg>> {
    match editor_media::read_svg(path) {
        Ok(svg) => Some(Arc::new(svg)),
        Err(e) => {
            tracing::warn!(error = %e, "SVG illisible");
            None
        }
    }
}

fn draw(svg: &Svg, key: &RasterKey) -> Option<SvgRaster> {
    match key.layer {
        None => svg.render(key.width, key.height),
        Some(index) => {
            let bounds = svg.layer_bounds(index)?;
            svg.render_layer(index, key.width as f32 / bounds[2])
        }
    }
}

/// Fichiers et images des SVG. Deux façons de servir une image :
/// - sur place (`default`, export et rendu de référence) : on attend la bonne taille, donc les
///   mêmes pixels à chaque export ;
/// - en arrière-plan (`in_background`, lecteur) : lecture et rastérisation sur un fil à part ;
///   en attendant, rien (fichier pas encore lu) ou l'image déjà envoyée au GPU (autre échelle).
#[derive(Default)]
pub struct SvgLayers {
    /// `None` : fichier refusé ou illisible (signalé une fois dans le journal).
    files: HashMap<PathBuf, Option<Arc<Svg>>>,
    rasters: HashMap<RasterKey, Arc<SvgRaster>>,
    order: VecDeque<RasterKey>,
    bytes: usize,
    worker: Option<Worker>,
}

impl SvgLayers {
    /// Pour le lecteur : rien ne bloque le fil du rendu.
    pub fn in_background() -> SvgLayers {
        SvgLayers {
            worker: Worker::start(),
            ..SvgLayers::default()
        }
    }

    /// Vrai si le fil des SVG a encore du travail demandé (le lecteur repasse bientôt).
    pub fn pending(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|w| !w.files.is_empty() || !w.rasters.is_empty())
    }

    /// Range ce que le fil des SVG a terminé.
    fn collect(&mut self) {
        let Some(worker) = &mut self.worker else {
            return;
        };
        let finished: Vec<Done> = worker.done.try_iter().collect();
        for done in finished {
            match done {
                Done::File(path, svg) => {
                    if let Some(worker) = &mut self.worker {
                        worker.files.remove(&path);
                    }
                    self.files.insert(path, svg);
                }
                Done::Raster(key, raster) => {
                    if let Some(worker) = &mut self.worker {
                        worker.rasters.remove(&key);
                        if raster.is_none() {
                            worker.failed.insert(key.clone());
                        }
                    }
                    if let Some(raster) = raster {
                        self.keep(key, Arc::new(raster));
                    }
                }
                Done::Skipped(key) => {
                    if let Some(worker) = &mut self.worker {
                        worker.rasters.remove(&key);
                    }
                }
            }
        }
    }

    /// En arrière-plan seulement : fait lire ces fichiers par le fil des SVG (à l'ouverture du
    /// projet, la base des polices du système se charge là, pas à la première image).
    pub fn preload<'a>(&mut self, paths: impl Iterator<Item = &'a Path>) {
        if self.worker.is_none() {
            return;
        }
        for path in paths {
            let _ = self.svg(path);
        }
    }

    /// Le SVG de `path`, lu une fois. En arrière-plan : `None` tant qu'il n'est pas lu.
    pub fn svg(&mut self, path: &Path) -> Option<Arc<Svg>> {
        self.collect();
        if let Some(found) = self.files.get(path) {
            return found.clone();
        }
        if let Some(worker) = &mut self.worker {
            if worker.files.insert(path.to_owned()) {
                let _ = worker.jobs.send(Job::File(path.to_owned()));
            }
            return None;
        }
        let svg = read(path);
        self.files.insert(path.to_owned(), svg.clone());
        svg
    }

    /// Image de `path` (tout le SVG, ou son calque `layer`) en `width × height` pixels. En
    /// arrière-plan : `None` tant qu'elle n'est pas prête (elle est alors demandée).
    pub fn raster(
        &mut self,
        path: &Path,
        layer: Option<u32>,
        width: u32,
        height: u32,
    ) -> Option<Arc<SvgRaster>> {
        let key = RasterKey {
            path: path.to_owned(),
            layer,
            width,
            height,
        };
        self.collect();
        if let Some(found) = self.rasters.get(&key) {
            return Some(found.clone());
        }
        let svg = self.svg(path)?;
        if let Some(worker) = &mut self.worker {
            if !worker.failed.contains(&key) && worker.rasters.insert(key.clone()) {
                let _ = worker.jobs.send(Job::Raster(key, svg));
            }
            return None;
        }
        let raster = Arc::new(draw(&svg, &key)?);
        self.keep(key, raster.clone());
        Some(raster)
    }

    /// Garde une image ; les plus anciennes sortent d'abord, la dernière reste, même seule
    /// au-dessus du budget.
    fn keep(&mut self, key: RasterKey, raster: Arc<SvgRaster>) {
        self.bytes += raster.pixels.len();
        if let Some(old) = self.rasters.insert(key.clone(), raster) {
            self.bytes -= old.pixels.len();
        } else {
            self.order.push_back(key);
        }
        while self.bytes > RASTER_BUDGET && self.order.len() > 1 {
            if let Some(old) = self.order.pop_front()
                && let Some(gone) = self.rasters.remove(&old)
            {
                self.bytes -= gone.pixels.len();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_raster_scale_rounds_up_to_a_quarter_octave() {
        assert_eq!(svg_raster_scale(1.0), 1.0);
        assert_eq!(svg_raster_scale(2.0), 2.0);
        // Un peu plus que 1 : le palier suivant (2^(1/4)), jamais moins net.
        let s = svg_raster_scale(1.01);
        assert!((s - 2f32.powf(0.25)).abs() < 1e-5, "{s}");
        assert!(svg_raster_scale(0.5) >= 0.5);
        assert_eq!(svg_raster_scale(f32::NAN), 1.0);
        assert_eq!(svg_raster_scale(1000.0), 64.0);
    }

    #[test]
    fn a_media_fits_the_frame_like_an_image() {
        assert_eq!(fit_scale((1920, 1080), (400, 200)), 4.8);
        assert_eq!(fit_scale((1080, 1920), (400, 200)), 2.7);
    }

    fn write_svg(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("bobine-svg-layers-{name}.svg"));
        std::fs::write(
            &path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#f00"/></svg>"##,
        )
        .unwrap();
        path
    }

    /// Attend que le fil des SVG ait fini (5 s au plus).
    fn settle(svgs: &mut SvgLayers) {
        let started = std::time::Instant::now();
        while svgs.pending() && started.elapsed() < std::time::Duration::from_secs(5) {
            svgs.collect();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn in_the_player_a_raster_is_drawn_in_the_background_without_blocking() {
        let path = write_svg("background");
        let mut svgs = SvgLayers::in_background();
        // Premier appel : rien de prêt (fichier pas encore lu), rien n'attend sur ce fil.
        assert!(svgs.raster(&path, None, 80, 40).is_none());
        assert!(svgs.pending());
        settle(&mut svgs);
        // Fichier lu : l'image est demandée, puis prête.
        assert!(svgs.raster(&path, None, 80, 40).is_none());
        settle(&mut svgs);
        let raster = svgs.raster(&path, None, 80, 40).unwrap();
        assert_eq!((raster.width, raster.height), (80, 40));
        assert!(!svgs.pending());
    }

    #[test]
    fn the_export_waits_for_the_exact_raster() {
        let path = write_svg("export");
        let mut svgs = SvgLayers::default();
        let raster = svgs.raster(&path, None, 80, 40).unwrap();
        assert_eq!((raster.width, raster.height), (80, 40));
        assert!(!svgs.pending());
    }

    #[test]
    fn only_the_latest_size_of_a_layer_is_drawn_when_requests_pile_up() {
        let (jobs, inbox) = mpsc::channel();
        let (outbox, done) = mpsc::channel();
        let svg = Arc::new(editor_media::read_svg(&write_svg("pile")).unwrap());
        for width in [40, 60, 80] {
            let key = RasterKey {
                path: PathBuf::from("a.svg"),
                layer: None,
                width,
                height: width / 2,
            };
            jobs.send(Job::Raster(key, svg.clone())).unwrap();
        }
        drop(jobs);
        work(&inbox, &outbox);
        let results: Vec<Done> = done.try_iter().collect();
        let drawn: Vec<u32> = results
            .iter()
            .filter_map(|d| match d {
                Done::Raster(key, Some(_)) => Some(key.width),
                _ => None,
            })
            .collect();
        let skipped = results
            .iter()
            .filter(|d| matches!(d, Done::Skipped(_)))
            .count();
        assert_eq!(drawn, vec![80]);
        assert_eq!(skipped, 2);
    }
}
