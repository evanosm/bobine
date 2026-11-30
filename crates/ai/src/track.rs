//! Suivi d'une zone (2026-11-30, exception au gel) : à partir d'un cadre posé sur une image d'un
//! média, retrouver la même zone sur les images d'avant et d'après, SANS modèle d'IA.
//!
//! Méthode : correspondance de motif par corrélation croisée normalisée (NCC) sur des images en
//! niveaux de gris réduites (`ANALYSIS_SIZE`, `RATE` images par seconde) :
//! - le motif est la zone de départ ramenée à 32 px au plus de côté ;
//! - à chaque image, on cherche autour de la place prévue (dernière place + vitesse), à trois
//!   échelles (zone 3 % plus petite, égale, plus grande), d'abord tous les 2 pixels du motif puis
//!   au pixel, puis au demi-pixel près (sommet d'une parabole) ;
//! - le motif apprend lentement (10 % de la zone trouvée, 5 % du motif de départ pour ne pas
//!   dériver) quand la correspondance est bonne ;
//! - un score faible (NCC < 0,5) pendant une ou deux images (passage devant, flou de mouvement) :
//!   la zone continue sur sa lancée ; trois images de suite : le suivi a décroché, ces images
//!   sont retirées ;
//! - moins de la moitié de la zone dans l'image : elle est sortie du champ, le suivi s'arrête.
//!
//! Le suivi part de l'image donnée vers l'avant puis vers l'arrière. Tout est en fractions de
//! l'image (0 à 1, origine en haut à gauche), indépendant de la taille d'analyse. Les images
//! sont décodées par l'app dans un processus enfant (`bobine --track-region`) ; ce module est un
//! calcul pur, testé sur des vidéos synthétiques.

use editor_core::Flicks;
use editor_core::time::FLICKS_PER_SECOND;
use serde::{Deserialize, Serialize};

/// Monter ce numéro si le calcul change (le résultat n'est pas gardé en cache aujourd'hui).
pub const VERSION: u32 = 1;
/// Images analysées par seconde de média.
pub const RATE: f64 = 10.0;
/// Plus grand côté de l'image analysée.
pub const ANALYSIS_SIZE: u32 = 320;
/// Images analysées au plus (3 min à 10 i/s, ~100 Mo d'images à 320 px).
pub const MAX_FRAMES: usize = 1800;
/// Plus grand côté du motif, en pixels du motif.
const TEMPLATE_MAX: f64 = 32.0;
/// Plus petit côté d'une zone, en pixels de l'image analysée.
const MIN_BOX_PX: f64 = 6.0;
/// Écart d'échelle essayé à chaque image (zone 3 % plus petite ou plus grande).
const SCALE_STEP: f64 = 1.03;
/// Préférence pour l'échelle inchangée (une échelle voisine doit faire mieux de tant).
const SCALE_BIAS: f32 = 0.01;
/// Score en dessous duquel l'image ne compte pas comme trouvée.
pub const LOST: f32 = 0.5;
/// Images de suite sous `LOST` avant de dire que le suivi a décroché.
const LOST_FRAMES: usize = 3;
/// Score au-dessus duquel le motif apprend de la zone trouvée.
const LEARN_ABOVE: f32 = 0.75;
/// Part de la zone trouvée, puis du motif de départ, dans le motif mis à jour.
const LEARN: f32 = 0.10;
const ANCHOR: f32 = 0.05;
/// Part de la zone qui doit rester dans l'image.
const MIN_VISIBLE: f64 = 0.5;
/// Une zone perdue qui passait le bord (moins de 75 % dans l'image) est sortie du champ.
const LEAVING: f64 = 0.75;
/// Rayon de recherche autour de la place prévue, en pixels de l'image analysée.
const MIN_RADIUS_PX: f64 = 10.0;
const MAX_RADIUS_PX: f64 = 64.0;

/// Une image en niveaux de gris (0 à 255), rangée ligne par ligne.
#[derive(Debug, Clone, PartialEq)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Une zone : centre et taille, en fractions de la largeur et de la hauteur de l'image.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename = "TrackRegion")]
pub struct Region {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// La zone suivie sur une image analysée.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrackPoint {
    /// Centre, en fractions de l'image.
    pub x: f32,
    pub y: f32,
    /// Taille, en fractions de l'image.
    pub w: f32,
    pub h: f32,
    /// Confiance (NCC, -1 à 1 ; sous `LOST` : image passée sur la lancée).
    pub score: f32,
}

/// Pourquoi le suivi s'arrête d'un côté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename = "TrackEnd")]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// Bout de la plage analysée (le clip) atteint, zone encore suivie.
    Edge,
    /// La zone est sortie du champ.
    LeftFrame,
    /// La correspondance est tombée (zone cachée, trop floue ou trop changée).
    Lost,
}

/// Ce que l'app demande au processus enfant.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// Instant du média où la zone est donnée (flicks).
    pub at: i64,
    /// La zone à cet instant, en fractions de l'image du média.
    pub region: Region,
    /// Plage du média à analyser (flicks), `from` ≤ `at` ≤ `to`.
    pub from: i64,
    pub to: i64,
}

/// La zone suivie, image par image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub version: u32,
    /// Images analysées par seconde.
    pub rate: f64,
    /// Instant du média de la première image suivie (flicks).
    pub start: i64,
    /// Une zone par image analysée, sans trou.
    pub points: Vec<TrackPoint>,
    /// Pourquoi le suivi s'arrête avant `start`, et après la dernière image.
    pub before: End,
    pub after: End,
}

impl Track {
    /// Pas entre deux images analysées.
    pub fn step(&self) -> Flicks {
        Flicks((FLICKS_PER_SECOND as f64 / self.rate).round() as i64)
    }

    /// Instant du média de la n-ième image.
    pub fn time_of(&self, n: usize) -> Flicks {
        Flicks(self.start + self.step().0 * n as i64)
    }
}

/// Les instants à analyser pour une demande : grille au pas de `RATE` calée sur `at`, bornée à
/// `[from, to]` et à `MAX_FRAMES` images autour de `at`. Rend (premier instant, nombre
/// d'images, rang de `at`).
pub fn frame_times(request: &Request) -> (Flicks, usize, usize) {
    let step = (FLICKS_PER_SECOND as f64 / RATE).round() as i64;
    let at = request.at.clamp(request.from, request.to.max(request.from));
    let mut before = ((at - request.from) / step) as usize;
    let mut after = ((request.to.max(at) - at) / step) as usize;
    // Plus d'images que permis : autant de chaque côté, le reste à celui qui en a.
    let half = MAX_FRAMES / 2;
    if before + after + 1 > MAX_FRAMES {
        if before < half {
            after = MAX_FRAMES - 1 - before;
        } else if after < half {
            before = MAX_FRAMES - 1 - after;
        } else {
            before = half;
            after = MAX_FRAMES - 1 - half;
        }
    }
    (
        Flicks(at - before as i64 * step),
        before + after + 1,
        before,
    )
}

/// Taille de l'image d'analyse pour une image `width` × `height` : plus grand côté à
/// `ANALYSIS_SIZE` (jamais agrandie), proportions gardées.
pub fn analysis_size(width: u32, height: u32) -> (u32, u32) {
    let (w, h) = (width.max(1) as f64, height.max(1) as f64);
    let k = (ANALYSIS_SIZE as f64 / w.max(h)).min(1.0);
    (
        ((w * k).round() as u32).max(1),
        ((h * k).round() as u32).max(1),
    )
}

/// Suit `region` (donnée sur `frames[at]`) vers l'avant puis vers l'arrière. Rend la zone sur
/// chaque image suivie : (rang de la première image, zones, fin avant, fin après).
pub fn follow(
    frames: &[Gray],
    at: usize,
    region: Region,
) -> Result<(usize, Vec<TrackPoint>, End, End), String> {
    let first = frames.get(at).ok_or("no picture at the given instant")?;
    let start = Tracker::new(first, region)?;
    let origin = start.point(1.0);
    let (after, after_end) = run(start.clone(), frames[at + 1..].iter());
    let (before, before_end) = run(start, frames[..at].iter().rev());
    let first_index = at - before.len();
    let points: Vec<TrackPoint> = before
        .into_iter()
        .rev()
        .chain(std::iter::once(origin))
        .chain(after)
        .collect();
    Ok((first_index, points, before_end, after_end))
}

/// Suit sur `frames` dans l'ordre donné, jusqu'à une fin.
fn run<'a>(mut tracker: Tracker, frames: impl Iterator<Item = &'a Gray>) -> (Vec<TrackPoint>, End) {
    let mut points = Vec::new();
    for frame in frames {
        match tracker.step(frame) {
            Step::Found(p) => points.push(p),
            Step::Left => return (points, End::LeftFrame),
            Step::Lost => {
                // Les images passées sur la lancée avant de décrocher ne comptent pas.
                let coasted = LOST_FRAMES - 1;
                points.truncate(points.len().saturating_sub(coasted));
                return (points, End::Lost);
            }
        }
    }
    (points, End::Edge)
}

enum Step {
    Found(TrackPoint),
    Left,
    Lost,
}

/// L'état du suivi d'un côté (avant ou arrière).
#[derive(Clone)]
struct Tracker {
    /// Taille du motif, en pixels du motif.
    tw: usize,
    th: usize,
    template: Vec<f32>,
    first: Vec<f32>,
    /// Zone courante, en pixels de l'image analysée (centre, taille).
    cx: f64,
    cy: f64,
    bw: f64,
    bh: f64,
    /// Déplacement par image, lissé.
    vx: f64,
    vy: f64,
    /// Taille de l'image analysée.
    width: f64,
    height: f64,
    /// Images de suite sous `LOST`.
    low: usize,
}

impl Tracker {
    fn new(frame: &Gray, region: Region) -> Result<Tracker, String> {
        let (width, height) = (frame.width as f64, frame.height as f64);
        if frame.pixels.len() != frame.width * frame.height || frame.width < 2 || frame.height < 2 {
            return Err("bad picture size".into());
        }
        let (bw, bh) = (region.w * width, region.h * height);
        if !(region.x.is_finite() && region.y.is_finite() && bw.is_finite() && bh.is_finite()) {
            return Err("the region is not a number".into());
        }
        if bw < MIN_BOX_PX || bh < MIN_BOX_PX {
            return Err(format!(
                "the region is too small to follow (at least {:.1} % of the picture on each side)",
                MIN_BOX_PX * 100.0 / width.max(height)
            ));
        }
        let k = (TEMPLATE_MAX / bw.max(bh)).min(1.0);
        let tw = ((bw * k).round() as usize).max(4);
        let th = ((bh * k).round() as usize).max(4);
        let mut tracker = Tracker {
            tw,
            th,
            template: Vec::new(),
            first: Vec::new(),
            cx: region.x * width,
            cy: region.y * height,
            bw,
            bh,
            vx: 0.0,
            vy: 0.0,
            width,
            height,
            low: 0,
        };
        if tracker.visible() < MIN_VISIBLE {
            return Err("the region is mostly outside the picture".into());
        }
        let patch = tracker.patch(frame, tracker.cx, tracker.cy, 1.0);
        let (mean, var) = stats(&patch);
        if var.sqrt() < 2.0 || mean.is_nan() {
            return Err("the region has no detail to follow (flat color)".into());
        }
        tracker.template = patch.clone();
        tracker.first = patch;
        Ok(tracker)
    }

    /// La zone courante, en fractions.
    fn point(&self, score: f32) -> TrackPoint {
        TrackPoint {
            x: (self.cx / self.width) as f32,
            y: (self.cy / self.height) as f32,
            w: (self.bw / self.width) as f32,
            h: (self.bh / self.height) as f32,
            score,
        }
    }

    /// Part de la zone dans l'image.
    fn visible(&self) -> f64 {
        self.visible_at(self.cx, self.cy)
    }

    /// Part de la zone dans l'image si son centre était en (cx, cy).
    fn visible_at(&self, cx: f64, cy: f64) -> f64 {
        let overlap = |c: f64, size: f64, max: f64| {
            ((c + size / 2.0).min(max) - (c - size / 2.0).max(0.0)).max(0.0)
        };
        overlap(cx, self.bw, self.width) * overlap(cy, self.bh, self.height) / (self.bw * self.bh)
    }

    /// La zone de centre (cx, cy) et de taille `scale` × la zone courante, ramenée à la taille
    /// du motif (NaN hors de l'image).
    fn patch(&self, frame: &Gray, cx: f64, cy: f64, scale: f64) -> Vec<f32> {
        let (ux, uy) = (
            self.bw * scale / self.tw as f64,
            self.bh * scale / self.th as f64,
        );
        let mut out = Vec::with_capacity(self.tw * self.th);
        for j in 0..self.th {
            for i in 0..self.tw {
                let x = cx + (i as f64 + 0.5 - self.tw as f64 / 2.0) * ux - 0.5;
                let y = cy + (j as f64 + 0.5 - self.th as f64 / 2.0) * uy - 0.5;
                out.push(area(frame, x, y, ux, uy));
            }
        }
        out
    }

    fn step(&mut self, frame: &Gray) -> Step {
        let (px, py) = (self.cx + self.vx, self.cy + self.vy);
        // Sortie prévue : la correspondance sur une moitié de motif ne vaudrait plus rien (elle
        // irait se poser ailleurs).
        if self.visible_at(px, py) < MIN_VISIBLE {
            return Step::Left;
        }
        let radius = (0.5 * self.bw.max(self.bh)).clamp(MIN_RADIUS_PX, MAX_RADIUS_PX);
        let mut best: Option<(f32, f64, f64, f64)> = None;
        for scale in [1.0 / SCALE_STEP, 1.0, SCALE_STEP] {
            let (score, x, y) = self.search(frame, px, py, scale, radius);
            let biased = if scale == 1.0 {
                score
            } else {
                score - SCALE_BIAS
            };
            if best.is_none_or(|b| biased > b.0) {
                best = Some((biased, x, y, scale));
            }
        }
        let Some((biased, x, y, scale)) = best else {
            return Step::Lost;
        };
        let score = if scale == 1.0 {
            biased
        } else {
            biased + SCALE_BIAS
        };
        if score >= LOST {
            let (dx, dy) = (x - self.cx, y - self.cy);
            self.vx = 0.5 * self.vx + 0.5 * dx;
            self.vy = 0.5 * self.vy + 0.5 * dy;
            self.cx = x;
            self.cy = y;
            self.bw *= scale;
            self.bh *= scale;
            self.low = 0;
            if self.visible() < MIN_VISIBLE {
                return Step::Left;
            }
            if score >= LEARN_ABOVE {
                let seen = self.patch(frame, x, y, 1.0);
                for ((t, s), f) in self.template.iter_mut().zip(&seen).zip(&self.first) {
                    // Pixel hors de l'image : le motif garde sa valeur.
                    if !s.is_nan() {
                        *t = (1.0 - LEARN - ANCHOR) * *t + LEARN * s + ANCHOR * f;
                    }
                }
            }
            Step::Found(self.point(score))
        } else {
            self.low += 1;
            if self.low >= LOST_FRAMES {
                // Perdue en passant le bord : elle sortait du champ.
                return if self.visible_at(px, py) < LEAVING {
                    Step::Left
                } else {
                    Step::Lost
                };
            }
            // Sur la lancée : zone cachée un instant, ou trop floue.
            self.cx = px;
            self.cy = py;
            if self.visible() < MIN_VISIBLE {
                return Step::Left;
            }
            Step::Found(self.point(score))
        }
    }

    /// La meilleure place à une échelle : (score, centre x, centre y) en pixels de l'image.
    fn search(&self, frame: &Gray, px: f64, py: f64, scale: f64, radius: f64) -> (f32, f64, f64) {
        let (ux, uy) = (
            self.bw * scale / self.tw as f64,
            self.bh * scale / self.th as f64,
        );
        // Rayon en pixels du motif, au moins 2.
        let rx = ((radius / ux).ceil() as usize).max(2);
        let ry = ((radius / uy).ceil() as usize).max(2);
        let (gw, gh) = (self.tw + 2 * rx, self.th + 2 * ry);
        // Toute la zone de recherche, échantillonnée une fois au pas du motif.
        let mut grid = Vec::with_capacity(gw * gh);
        for v in 0..gh {
            for u in 0..gw {
                let x = px + (u as f64 - rx as f64 + 0.5 - self.tw as f64 / 2.0) * ux - 0.5;
                let y = py + (v as f64 - ry as f64 + 0.5 - self.th as f64 / 2.0) * uy - 0.5;
                grid.push(area(frame, x, y, ux, uy));
            }
        }
        let at = |ox: usize, oy: usize| ncc(&self.template, self.tw, self.th, &grid, gw, ox, oy);
        // Tous les 2 pixels du motif, puis au pixel autour du meilleur.
        let mut best = (f32::MIN, rx, ry);
        for oy in (0..=2 * ry).step_by(2) {
            for ox in (0..=2 * rx).step_by(2) {
                let s = at(ox, oy);
                if s > best.0 {
                    best = (s, ox, oy);
                }
            }
        }
        let (_, cx, cy) = best;
        for oy in cy.saturating_sub(1)..=(cy + 1).min(2 * ry) {
            for ox in cx.saturating_sub(1)..=(cx + 1).min(2 * rx) {
                let s = at(ox, oy);
                if s > best.0 {
                    best = (s, ox, oy);
                }
            }
        }
        let (score, ox, oy) = best;
        // Demi-pixel : sommet de la parabole passant par les voisins.
        let vertex = |minus: f32, plus: f32| -> f64 {
            let curve = minus - 2.0 * score + plus;
            if curve < 0.0 {
                f64::from(((minus - plus) / (2.0 * curve)).clamp(-0.5, 0.5))
            } else {
                0.0
            }
        };
        let dx = if ox > 0 && ox < 2 * rx {
            vertex(at(ox - 1, oy), at(ox + 1, oy))
        } else {
            0.0
        };
        let dy = if oy > 0 && oy < 2 * ry {
            vertex(at(ox, oy - 1), at(ox, oy + 1))
        } else {
            0.0
        };
        (
            score,
            px + (ox as f64 + dx - rx as f64) * ux,
            py + (oy as f64 + dy - ry as f64) * uy,
        )
    }
}

/// Valeur moyenne autour de (x, y) sur un pas d'échantillonnage (ux, uy) : quatre points quand
/// le pas dépasse un pixel, sinon un fin motif se replie (crénelage) et la correspondance baisse.
fn area(frame: &Gray, x: f64, y: f64, ux: f64, uy: f64) -> f32 {
    if ux <= 1.0 && uy <= 1.0 {
        return bilinear(frame, x, y);
    }
    let (dx, dy) = (ux.max(1.0) / 4.0, uy.max(1.0) / 4.0);
    let sum = bilinear(frame, x - dx, y - dy)
        + bilinear(frame, x + dx, y - dy)
        + bilinear(frame, x - dx, y + dy)
        + bilinear(frame, x + dx, y + dy);
    sum / 4.0
}

/// Valeur au point (x, y) en pixels (centres des pixels aux entiers), interpolée ; NaN hors de
/// l'image.
fn bilinear(frame: &Gray, x: f64, y: f64) -> f32 {
    let (w, h) = (frame.width, frame.height);
    if !(x >= 0.0 && y >= 0.0 && x <= (w - 1) as f64 && y <= (h - 1) as f64) {
        return f32::NAN;
    }
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let p = |x: usize, y: usize| f32::from(frame.pixels[y * w + x]);
    let top = p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx;
    let bottom = p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// Moyenne et variance des valeurs définies (NaN si aucune).
fn stats(values: &[f32]) -> (f32, f32) {
    let defined: Vec<f32> = values.iter().copied().filter(|v| !v.is_nan()).collect();
    if defined.is_empty() {
        return (f32::NAN, 0.0);
    }
    let n = defined.len() as f32;
    let mean = defined.iter().sum::<f32>() / n;
    let var = defined.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n;
    (mean, var)
}

/// Corrélation normalisée du motif avec la grille décalée de (ox, oy), sur les pixels définis
/// des deux côtés (-1 si moins de la moitié le sont, 0 sur une surface unie).
fn ncc(
    template: &[f32],
    tw: usize,
    th: usize,
    grid: &[f32],
    gw: usize,
    ox: usize,
    oy: usize,
) -> f32 {
    let (mut n, mut st, mut sg, mut stt, mut sgg, mut stg) = (0.0f32, 0.0, 0.0, 0.0, 0.0, 0.0);
    for j in 0..th {
        let row = (oy + j) * gw + ox;
        for i in 0..tw {
            let t = template[j * tw + i];
            let g = grid[row + i];
            if t.is_nan() || g.is_nan() {
                continue;
            }
            n += 1.0;
            st += t;
            sg += g;
            stt += t * t;
            sgg += g * g;
            stg += t * g;
        }
    }
    if n < (tw * th) as f32 / 2.0 {
        return -1.0;
    }
    let cov = stg - st * sg / n;
    let vt = stt - st * st / n;
    let vg = sgg - sg * sg / n;
    if vt <= 1e-3 || vg <= 1e-3 {
        return 0.0;
    }
    cov / (vt * vg).sqrt()
}

/// Zones lissées (moyenne glissante sur ±`radius` images, plus courte aux bouts) : le bruit de
/// mesure d'une image à l'autre disparaît, un vrai mouvement reste.
pub fn smoothed(points: &[TrackPoint], radius: usize) -> Vec<TrackPoint> {
    (0..points.len())
        .map(|n| {
            // Fenêtre symétrique : un bout ne tire pas la moyenne d'un seul côté.
            let r = radius.min(n).min(points.len() - 1 - n);
            let window = &points[n - r..=n + r];
            let count = window.len() as f32;
            let mean = |pick: fn(&TrackPoint) -> f32| window.iter().map(pick).sum::<f32>() / count;
            TrackPoint {
                x: mean(|p| p.x),
                y: mean(|p| p.y),
                w: mean(|p| p.w),
                h: mean(|p| p.h),
                score: points[n].score,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 192;
    const H: usize = 108;

    /// Bruit à graine fixe (0 à 255).
    fn noise(seed: u32) -> impl FnMut() -> u8 {
        let mut s = seed;
        move || {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 24) as u8
        }
    }

    /// Fond texturé doux (bruit moyenné en blocs de 6 px), le même sur toutes les images.
    fn background() -> Vec<u8> {
        let mut rand = noise(7);
        let blocks: Vec<u8> = (0..(W / 6 + 1) * (H / 6 + 1)).map(|_| rand()).collect();
        let mut out = Vec::with_capacity(W * H);
        for y in 0..H {
            for x in 0..W {
                let b = blocks[(y / 6) * (W / 6 + 1) + x / 6];
                out.push(60 + b / 4);
            }
        }
        out
    }

    /// Motif de 24 × 16 cases à fort contraste.
    fn pattern() -> Vec<u8> {
        let mut rand = noise(42);
        (0..24 * 16)
            .map(|_| if rand() > 127 { 230 } else { 10 })
            .collect()
    }

    /// Une image : le fond, et le motif centré en (cx, cy), de taille (24 × 16) × `scale` × 1,5 px.
    fn frame(bg: &[u8], pat: &[u8], object: Option<(f64, f64, f64)>) -> Gray {
        let mut pixels = bg.to_vec();
        if let Some((cx, cy, scale)) = object {
            let cell = 1.5 * scale;
            let (ow, oh) = (24.0 * cell, 16.0 * cell);
            for y in 0..H {
                for x in 0..W {
                    // 4 × 4 points par pixel, comme le capteur d'une caméra (pas de crénelage).
                    let (mut sum, mut inside) = (0.0, 0);
                    for sy in 0..4 {
                        for sx in 0..4 {
                            let u = (x as f64 + (sx as f64 + 0.5) / 4.0 - (cx - ow / 2.0)) / cell;
                            let v = (y as f64 + (sy as f64 + 0.5) / 4.0 - (cy - oh / 2.0)) / cell;
                            sum += if u >= 0.0 && v >= 0.0 && u < 24.0 && v < 16.0 {
                                inside += 1;
                                f64::from(pat[v as usize * 24 + u as usize])
                            } else {
                                f64::from(bg[y * W + x])
                            };
                        }
                    }
                    if inside > 0 {
                        pixels[y * W + x] = (sum / 16.0).round() as u8;
                    }
                }
            }
        }
        Gray {
            width: W,
            height: H,
            pixels,
        }
    }

    fn region(cx: f64, cy: f64, scale: f64) -> Region {
        Region {
            x: cx / W as f64,
            y: cy / H as f64,
            w: 36.0 * scale / W as f64,
            h: 24.0 * scale / H as f64,
        }
    }

    #[test]
    fn a_moving_pattern_is_followed_forward_and_backward_within_half_a_pixel() {
        let (bg, pat) = (background(), pattern());
        let place = |n: usize| (40.0 + 2.7 * n as f64, 50.0 + 0.9 * n as f64);
        let frames: Vec<Gray> = (0..40)
            .map(|n| {
                let (x, y) = place(n);
                frame(&bg, &pat, Some((x, y, 1.0)))
            })
            .collect();
        let (x, y) = place(20);
        let (first, points, before, after) = follow(&frames, 20, region(x, y, 1.0)).unwrap();
        assert_eq!((first, points.len()), (0, 40));
        assert_eq!((before, after), (End::Edge, End::Edge));
        for (n, p) in points.iter().enumerate() {
            let (x, y) = place(n);
            let (ex, ey) = (
                (f64::from(p.x) * W as f64 - x).abs(),
                (f64::from(p.y) * H as f64 - y).abs(),
            );
            assert!(ex < 0.5 && ey < 0.5, "image {n}: {ex:.2} {ey:.2}");
            // Le motif est rééchantillonné à chaque position : jamais tout à fait le même.
            assert!(p.score > 0.75, "image {n}: score {}", p.score);
        }
    }

    #[test]
    fn a_pattern_that_grows_keeps_its_size_within_five_percent() {
        let (bg, pat) = (background(), pattern());
        let scale = |n: usize| 1.0 + 0.012 * n as f64;
        let frames: Vec<Gray> = (0..30)
            .map(|n| frame(&bg, &pat, Some((96.0 + n as f64, 54.0, scale(n)))))
            .collect();
        let (_, points, _, after) = follow(&frames, 0, region(96.0, 54.0, 1.0)).unwrap();
        assert_eq!((points.len(), after), (30, End::Edge));
        let last = points[29];
        let grown = f64::from(last.w) * W as f64 / 36.0;
        assert!(
            (grown / scale(29) - 1.0).abs() < 0.05,
            "{grown:.3} instead of {:.3}",
            scale(29)
        );
        assert!((f64::from(last.x) * W as f64 - 125.0).abs() < 1.5);
    }

    #[test]
    fn a_pattern_leaving_the_picture_ends_the_track_at_the_edge() {
        let (bg, pat) = (background(), pattern());
        let frames: Vec<Gray> = (0..40)
            .map(|n| frame(&bg, &pat, Some((100.0 + 5.0 * n as f64, 54.0, 1.0))))
            .collect();
        let (_, points, before, after) = follow(&frames, 0, region(100.0, 54.0, 1.0)).unwrap();
        assert_eq!((before, after), (End::Edge, End::LeftFrame));
        // Moitié de la zone sortie quand le centre passe le bord droit (192 px) : x = 192 à
        // l'image 18,4 ; la dernière zone suivie est donc l'image 18.
        assert_eq!(points.len(), 19);
        let last = points.last().unwrap();
        assert!(
            (f64::from(last.x) * W as f64 - 190.0).abs() < 2.0,
            "{}",
            last.x
        );
    }

    #[test]
    fn a_pattern_that_vanishes_is_lost_where_it_vanished() {
        let (bg, pat) = (background(), pattern());
        let frames: Vec<Gray> = (0..30)
            .map(|n| {
                let object = (n < 18).then_some((60.0 + 2.0 * n as f64, 54.0, 1.0));
                frame(&bg, &pat, object)
            })
            .collect();
        let (first, points, before, after) = follow(&frames, 10, region(80.0, 54.0, 1.0)).unwrap();
        assert_eq!((first, before), (0, End::Edge));
        assert_eq!(after, End::Lost);
        // Images 0 à 17 : le motif ; les images passées sur la lancée sont retirées.
        assert_eq!(points.len(), 18);
    }

    #[test]
    fn a_brief_occlusion_is_crossed_on_momentum() {
        let (bg, pat) = (background(), pattern());
        let frames: Vec<Gray> = (0..30)
            .map(|n| {
                let object = (n != 12).then_some((50.0 + 3.0 * n as f64, 54.0, 1.0));
                frame(&bg, &pat, object)
            })
            .collect();
        let (_, points, _, after) = follow(&frames, 0, region(50.0, 54.0, 1.0)).unwrap();
        assert_eq!((points.len(), after), (30, End::Edge));
        assert!(points[12].score < LOST);
        assert!((f64::from(points[29].x) * W as f64 - 137.0).abs() < 1.0);
    }

    #[test]
    fn a_flat_or_tiny_region_is_refused() {
        let flat = Gray {
            width: W,
            height: H,
            pixels: vec![128; W * H],
        };
        let err = follow(&[flat], 0, region(96.0, 54.0, 1.0)).unwrap_err();
        assert!(err.contains("no detail"), "{err}");
        let (bg, pat) = (background(), pattern());
        let one = frame(&bg, &pat, Some((96.0, 54.0, 1.0)));
        let tiny = Region {
            x: 0.5,
            y: 0.5,
            w: 0.01,
            h: 0.01,
        };
        assert!(follow(&[one], 0, tiny).unwrap_err().contains("too small"));
    }

    #[test]
    fn the_analysed_instants_are_centered_on_the_given_one_and_capped() {
        let step = FLICKS_PER_SECOND / 10;
        let request = Request {
            at: 25 * step,
            region: region(1.0, 1.0, 1.0),
            from: 3 * step,
            to: 40 * step + 5,
        };
        assert_eq!(frame_times(&request), (Flicks(3 * step), 38, 22));
        let long = Request {
            at: 100 * step,
            from: 0,
            to: 10_000 * step,
            ..request
        };
        let (start, count, at) = frame_times(&long);
        assert_eq!((start, count, at), (Flicks(0), MAX_FRAMES, 100));
    }

    #[test]
    fn smoothing_removes_jitter_and_keeps_the_ends() {
        let points: Vec<TrackPoint> = (0..9)
            .map(|n| TrackPoint {
                x: 0.1 * n as f32 + if n % 2 == 0 { 0.01 } else { -0.01 },
                y: 0.5,
                w: 0.2,
                h: 0.2,
                score: 1.0,
            })
            .collect();
        let smooth = smoothed(&points, 2);
        assert_eq!(smooth[0], points[0]);
        assert!((smooth[4].x - 0.4).abs() < 0.005, "{}", smooth[4].x);
    }
}
