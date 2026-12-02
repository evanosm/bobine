//! Visages d'un média (P1-4 des manques TikTok, 2026-11-30) : détectés en local par YuNet
//! (OpenCV Zoo, licence MIT, `models/yunet/`) sur des images réduites à 320 px, 5 par seconde.
//! Le modèle est exécuté par `tract` (Rust pur, sans bibliothèque native) DANS LE PROCESSUS
//! ENFANT que l'app lance pour chaque média (`bobine --detect-faces`) : un média hostile ou un
//! modèle qui plante ne ferme pas Bobine.
//!
//! - `Detector` : une image BGR → les visages (boîtes, yeux, coins de la bouche) ;
//! - `Scanner` : les images d'un média l'une après l'autre → `Faces` (gardé en cache par l'app,
//!   `<file_key>.faces.json`), avec le mouvement de la bouche de chaque visage d'une image à
//!   l'autre (indice de qui parle) ;
//! - `follow` : le visage à suivre à chaque image (le principal, ou celui qui parle), lu par
//!   `reframe` pour poser les keyframes du recadrage.
//!
//! Tout est en fractions de l'image (0 à 1, origine en haut à gauche) : indépendant de la
//! taille d'analyse.

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tract_onnx::prelude::*;

/// Monter ce numéro refait le cache de tous les médias (calcul changé).
pub const VERSION: u32 = 1;
/// Images analysées par seconde de média.
pub const RATE: f64 = 5.0;
/// Plus grand côté de l'image analysée (YuNet est entraîné pour des visages de 10 à 300 px).
pub const ANALYSIS_SIZE: u32 = 320;
/// Le modèle, embarqué dans l'app (230 Ko, licence MIT : voir `models/yunet/SOURCE.md`).
const MODEL: &[u8] = include_bytes!("../models/yunet/face_detection_yunet_2023mar.onnx");
/// Score minimal d'un visage (OpenCV prend 0,9 ; plus bas, un visage de profil reste suivi).
const MIN_SCORE: f32 = 0.6;
/// Deux boîtes qui se recouvrent plus que ça sont le même visage (suppression des doublons).
const NMS_IOU: f32 = 0.3;
/// Pas des trois sorties de YuNet, en pixels de l'image analysée.
const STRIDES: [usize; 3] = [8, 16, 32];

/// Un visage dans une image.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Face {
    /// Centre de la boîte, en fractions de la largeur et de la hauteur.
    pub x: f32,
    pub y: f32,
    /// Taille de la boîte, en fractions.
    pub w: f32,
    pub h: f32,
    /// Hauteur des yeux (moyenne des deux), en fraction de la hauteur.
    pub eyes: f32,
    /// Coins de la bouche `[x1, y1, x2, y2]`, en fractions.
    pub mouth: [f32; 4],
    /// Confiance du modèle (0 à 1).
    pub score: f32,
    /// Mouvement de la bouche depuis l'image précédente (écart moyen de luminance, 0 à 1,
    /// mouvement de la tête retiré) : un visage qui parle bouge la bouche.
    pub talk: f32,
}

/// Les visages d'un média, image par image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Faces {
    pub version: u32,
    /// Images analysées par seconde.
    pub rate: f64,
    /// Instant du média de la première image (flicks).
    pub start: i64,
    /// Une liste par image analysée (vide : aucun visage).
    pub frames: Vec<Vec<Face>>,
}

/// Les visages d'une plage d'un média (instants du média), donnés par l'hôte : `Err` = message pour Bob.
pub type FacesOf<'a> =
    dyn Fn(&str, (editor_core::Flicks, editor_core::Flicks)) -> Result<Faces, String> + 'a;

/// Taille de l'image d'analyse pour un média `width` × `height` : plus grand côté à
/// `ANALYSIS_SIZE`, proportions gardées, côtés pairs.
pub fn analysis_size(width: u32, height: u32) -> (u32, u32) {
    let (w, h) = (width.max(1) as f64, height.max(1) as f64);
    let k = ANALYSIS_SIZE as f64 / w.max(h);
    let even = |v: f64| ((v * k / 2.0).round() as u32 * 2).max(2);
    (even(w), even(h))
}

/// YuNet prêt à tourner sur des images d'une taille donnée.
pub struct Detector {
    // `Arc` : `tract` partage le plan d'exécution entre ses états.
    plan: Arc<TypedRunnableModel>,
    width: usize,
    height: usize,
    /// Taille d'entrée du modèle : l'image complétée de noir jusqu'à un multiple de 32.
    pad_w: usize,
    pad_h: usize,
}

impl Detector {
    /// Prépare le modèle pour des images `width` × `height` (environ 60 ms).
    pub fn new(width: u32, height: u32) -> Result<Detector, String> {
        let (width, height) = (width.max(1) as usize, height.max(1) as usize);
        let (pad_w, pad_h) = (width.div_ceil(32) * 32, height.div_ceil(32) * 32);
        let plan = load(pad_w, pad_h).map_err(|e| format!("face model: {e}"))?;
        Ok(Detector {
            plan,
            width,
            height,
            pad_w,
            pad_h,
        })
    }

    /// Les visages d'une image BGR (3 octets par pixel, ligne après ligne), du plus sûr au moins
    /// sûr. `talk` reste à 0 (mesuré par `Scanner`).
    pub fn detect(&self, bgr: &[u8]) -> Result<Vec<Face>, String> {
        if bgr.len() != self.width * self.height * 3 {
            return Err("face model: image size does not match the detector".into());
        }
        // Entrée en plans B, G, R de 0 à 255 (comme `blobFromImage` d'OpenCV), complétée de noir.
        let (pw, ph) = (self.pad_w, self.pad_h);
        let mut input = vec![0f32; 3 * pw * ph];
        for y in 0..self.height {
            for x in 0..self.width {
                let at = (y * self.width + x) * 3;
                for c in 0..3 {
                    input[c * pw * ph + y * pw + x] = f32::from(bgr[at + c]);
                }
            }
        }
        let tensor = Tensor::from_shape(&[1, 3, ph, pw], &input).map_err(|e| e.to_string())?;
        let outputs = self
            .plan
            .run(tvec!(tensor.into()))
            .map_err(|e| format!("face model: {e}"))?;
        let mut slices = Vec::with_capacity(outputs.len());
        for output in &outputs {
            let values = output
                .try_as_plain_ram()
                .and_then(|view| view.as_slice::<f32>().map(<[f32]>::to_vec))
                .map_err(|e| e.to_string())?;
            slices.push(values);
        }
        let slices: Vec<&[f32]> = slices.iter().map(Vec::as_slice).collect();
        Ok(decode(&slices, pw, ph, self.width, self.height))
    }
}

/// Lit le modèle et fixe sa taille d'entrée. Le fichier ONNX porte les formes intermédiaires
/// d'une entrée de 640 px : on les oublie pour que `tract` les recalcule.
fn load(pad_w: usize, pad_h: usize) -> TractResult<Arc<TypedRunnableModel>> {
    let mut model = tract_onnx::onnx().model_for_read(&mut &MODEL[..])?;
    for node in 0..model.nodes().len() {
        for slot in 0..model.node(node).outputs.len() {
            let outlet = OutletId::new(node, slot);
            let datum_type = model.outlet_fact(outlet)?.datum_type;
            let fact = InferenceFact {
                datum_type,
                ..Default::default()
            };
            model.set_outlet_fact(outlet, fact)?;
        }
    }
    model
        .with_input_fact(0, f32::fact([1, 3, pad_h, pad_w]).into())?
        .into_optimized()?
        .into_runnable()
}

/// Les 12 sorties de YuNet (score de classe, d'objet, boîte, 5 repères ; pour chaque pas) →
/// les visages, en fractions de l'image `width` × `height` (sans la marge noire).
fn decode(
    outputs: &[&[f32]],
    pad_w: usize,
    pad_h: usize,
    width: usize,
    height: usize,
) -> Vec<Face> {
    let mut found = Vec::new();
    if outputs.len() != 12 {
        return found;
    }
    let (fw, fh) = (width as f32, height as f32);
    for (i, stride) in STRIDES.iter().enumerate() {
        let (cols, rows) = (pad_w / stride, pad_h / stride);
        let (cls, obj, bbox, kps) = (outputs[i], outputs[i + 3], outputs[i + 6], outputs[i + 9]);
        if cls.len() < cols * rows || bbox.len() < cols * rows * 4 || kps.len() < cols * rows * 10 {
            continue;
        }
        let s = *stride as f32;
        for r in 0..rows {
            for c in 0..cols {
                let idx = r * cols + c;
                let score = (cls[idx].clamp(0.0, 1.0) * obj[idx].clamp(0.0, 1.0)).sqrt();
                if score < MIN_SCORE {
                    continue;
                }
                let b = &bbox[idx * 4..idx * 4 + 4];
                let cx = (c as f32 + b[0]) * s;
                let cy = (r as f32 + b[1]) * s;
                let w = b[2].exp() * s;
                let h = b[3].exp() * s;
                // Repères : œil droit, œil gauche, nez, coin droit, coin gauche de la bouche.
                let k = &kps[idx * 10..idx * 10 + 10];
                let point = |n: usize| ((k[2 * n] + c as f32) * s, (k[2 * n + 1] + r as f32) * s);
                let (e1, e2, m1, m2) = (point(0), point(1), point(3), point(4));
                found.push(Face {
                    x: cx / fw,
                    y: cy / fh,
                    w: w / fw,
                    h: h / fh,
                    eyes: (e1.1 + e2.1) / 2.0 / fh,
                    mouth: [m1.0 / fw, m1.1 / fh, m2.0 / fw, m2.1 / fh],
                    score,
                    talk: 0.0,
                });
            }
        }
    }
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Face> = Vec::new();
    for face in found {
        if kept.iter().all(|k| iou(k, &face) <= NMS_IOU) {
            kept.push(face);
        }
    }
    kept
}

/// Recouvrement de deux boîtes (intersection sur union).
fn iou(a: &Face, b: &Face) -> f32 {
    let left = (a.x - a.w / 2.0).max(b.x - b.w / 2.0);
    let right = (a.x + a.w / 2.0).min(b.x + b.w / 2.0);
    let top = (a.y - a.h / 2.0).max(b.y - b.h / 2.0);
    let bottom = (a.y + a.h / 2.0).min(b.y + b.h / 2.0);
    let inter = (right - left).max(0.0) * (bottom - top).max(0.0);
    let union = a.w * a.h + b.w * b.h - inter;
    if union <= 0.0 { 0.0 } else { inter / union }
}

/// Luminance d'une image BGR.
fn luma(bgr: &[u8]) -> Vec<u8> {
    // `as_chunks::<3>` : les pixels par paquets de 3 octets (le reste éventuel est ignoré).
    bgr.as_chunks::<3>()
        .0
        .iter()
        .map(|p| ((u32::from(p[0]) * 29 + u32::from(p[1]) * 150 + u32::from(p[2]) * 77) >> 8) as u8)
        .collect()
}

/// Écart moyen de luminance (0 à 1) entre deux images dans un rectangle en fractions.
fn mean_change(prev: &[u8], cur: &[u8], width: usize, height: usize, rect: [f32; 4]) -> f32 {
    let [x0, y0, x1, y1] = rect;
    let px = |v: f32, size: usize| ((v.clamp(0.0, 1.0) * size as f32) as usize).min(size);
    let (ax, bx) = (px(x0, width), px(x1, width));
    let (ay, by) = (px(y0, height), px(y1, height));
    let (mut sum, mut n) = (0u64, 0u64);
    for y in ay..by {
        for x in ax..bx {
            let at = y * width + x;
            if let (Some(a), Some(b)) = (prev.get(at), cur.get(at)) {
                sum += u64::from(a.abs_diff(*b));
                n += 1;
            }
        }
    }
    if n == 0 {
        0.0
    } else {
        sum as f32 / n as f32 / 255.0
    }
}

/// Mouvement de la bouche d'un visage entre deux images : changement de la zone de la bouche
/// (entre ses coins, un peu au-dessous) moins celui de tout le visage (la tête qui bouge).
fn mouth_talk(prev: &[u8], cur: &[u8], width: usize, height: usize, face: &Face) -> f32 {
    let [mx1, my1, mx2, my2] = face.mouth;
    let (left, right) = (mx1.min(mx2), mx1.max(mx2));
    let span = (right - left).max(face.w * 0.2);
    let middle = (my1 + my2) / 2.0;
    let mouth = [left, middle - span * 0.25, right, middle + span * 0.45];
    let whole = [
        face.x - face.w / 2.0,
        face.y - face.h / 2.0,
        face.x + face.w / 2.0,
        face.y + face.h / 2.0,
    ];
    let m = mean_change(prev, cur, width, height, mouth);
    let w = mean_change(prev, cur, width, height, whole);
    (m - w).max(0.0)
}

/// Analyse d'un média image après image (dans l'ordre, une image tous les `1 / RATE` s).
pub struct Scanner {
    detector: Detector,
    previous: Option<Vec<u8>>,
    faces: Faces,
}

impl Scanner {
    /// `width` × `height` = taille des images BGR données à `push` (`analysis_size`) ;
    /// `start` = instant du média de la première (flicks).
    pub fn new(width: u32, height: u32, start: i64) -> Result<Scanner, String> {
        Ok(Scanner {
            detector: Detector::new(width, height)?,
            previous: None,
            faces: Faces {
                version: VERSION,
                rate: RATE,
                start,
                frames: Vec::new(),
            },
        })
    }

    /// Analyse l'image suivante.
    pub fn push(&mut self, bgr: &[u8]) -> Result<(), String> {
        let mut found = self.detector.detect(bgr)?;
        let gray = luma(bgr);
        if let Some(previous) = &self.previous {
            let (w, h) = (self.detector.width, self.detector.height);
            for face in &mut found {
                face.talk = mouth_talk(previous, &gray, w, h, face);
            }
        }
        self.previous = Some(gray);
        self.faces.frames.push(found);
        Ok(())
    }

    /// Une image qui n'a pas pu être lue : aucun visage, pas de mouvement mesuré après elle.
    pub fn skip(&mut self) {
        self.previous = None;
        self.faces.frames.push(Vec::new());
    }

    pub fn finish(self) -> Faces {
        self.faces
    }
}

// ---------------------------------------------------------------------------------------
// Qui suivre
// ---------------------------------------------------------------------------------------

/// Quel visage le recadrage suit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Follow {
    /// Celui qui parle s'il y a plusieurs personnes, sinon le principal.
    Auto,
    /// Le visage le plus présent et le plus grand, toujours.
    Main,
    /// Celui qui parle (bouche qui bouge), avec un plan de 2 s au moins.
    Speaker,
}

/// Le visage suivi à une image : sa personne (piste) et où il est.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Subject {
    /// Numéro de la personne (même numéro d'une image à l'autre).
    pub person: usize,
    pub face: Face,
}

/// Une personne vue au plus tant d'images plus tôt peut être reprise (sinon c'est une autre).
const TRACK_GAP: usize = 8;
/// Plan le plus court sur une personne avant de passer à une autre qui parle (images) : 1,6 s
/// (2 s retardait la bascule quand la parole change vite, banc du 2026-12-01).
const MIN_SHOT: usize = 8;
/// Une autre personne doit parler nettement plus (×1,5) pendant ce temps avant qu'on la suive.
const SWITCH_AFTER: usize = 3;
/// Fenêtre de lissage du mouvement de la bouche (images de part et d'autre) : environ 1 s.
const TALK_WINDOW: usize = 2;
/// Largeur de visage (fraction de l'image) en dessous de laquelle les lèvres ne suffisent plus.
const SMALL_FACE: f32 = 0.08;
/// Poids du mouvement de la tête d'un petit visage dans sa parole (plan large).
const HEAD_WEIGHT: f32 = 0.25;
/// Un visage au moins à 70 % de la largeur du plus grand de l'image est un interlocuteur, pas
/// un visage d'arrière-plan.
const PEER_FACE: f32 = 0.7;

/// Range chaque visage dans une personne : le visage d'une image est la suite du visage le
/// plus proche d'une image récente, s'il n'a pas bougé de plus que sa largeur. Sinon, celui d'une
/// personne vue plus tôt AU MÊME ENDROIT (2026-12-01) : un podcast filmé revient sans cesse aux
/// mêmes plans, et chaque retour faisait une personne de plus (onze en une minute de
/// `podcast-live.mp4`, des centaines en 45 min : aucune ne « comptait » et rien n'était suivi).
pub fn people(faces: &Faces) -> Vec<Vec<(usize, Face)>> {
    // Dernière image et dernier visage de chaque personne.
    let mut last: Vec<(usize, Face)> = Vec::new();
    let mut out = Vec::with_capacity(faces.frames.len());
    for (n, frame) in faces.frames.iter().enumerate() {
        let mut taken = vec![false; last.len()];
        let mut here = Vec::new();
        for face in frame {
            // La personne la plus proche (à moins d'une largeur de visage) parmi celles-là.
            let nearest = |recent: bool| {
                last.iter()
                    .enumerate()
                    .filter(|(p, (seen, _))| !taken[*p] && (!recent || n - seen <= TRACK_GAP))
                    .map(|(p, (_, f))| {
                        (
                            p,
                            ((f.x - face.x).powi(2) + (f.y - face.y).powi(2)).sqrt(),
                            f.w.max(face.w),
                        )
                    })
                    .filter(|(_, d, w)| d < w)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(p, _, _)| p)
            };
            let person = match nearest(true).or_else(|| nearest(false)) {
                Some(p) => p,
                None => {
                    last.push((n, *face));
                    taken.push(false);
                    last.len() - 1
                }
            };
            taken[person] = true;
            last[person] = (n, *face);
            here.push((person, *face));
        }
        out.push(here);
    }
    out
}

/// La voix, quand chaque personne a son micro (`speakers::Voice`) : le micro qui parle à chaque
/// image d'analyse du média. Règle d'association, la plus simple et sûre : les micros sont donnés
/// dans l'ordre des personnes de GAUCHE à DROITE de l'image, et il faut autant de micros que
/// de personnes qui comptent ; sinon la voix est ignorée et les lèvres décident (jamais de
/// devinette sur un visage mal associé).
#[derive(Debug, Clone, PartialEq)]
pub struct Voiced {
    pub mics: usize,
    pub speaking: Vec<Option<usize>>,
}

/// Le visage à suivre à chaque image (`None` : personne à l'image). `voiced` : la voix des micros,
/// qui prime sur les lèvres quand elle s'applique (`Voiced`).
pub fn follow(faces: &Faces, mode: Follow, voiced: Option<&Voiced>) -> Vec<Option<Subject>> {
    let frames = people(faces);
    let count = frames
        .iter()
        .flatten()
        .map(|(p, _)| p + 1)
        .max()
        .unwrap_or(0);
    // Place de chaque personne : nombre d'images × taille moyenne du visage.
    let mut weight = vec![0f32; count];
    for (p, face) in frames.iter().flatten() {
        weight[*p] += face.w * face.h;
    }
    let total: f32 = weight.iter().sum();
    let main = (0..count).max_by(|a, b| weight[*a].total_cmp(&weight[*b]));
    // Personnes qui comptent (plus de 15 % de la place) : un visage en arrière-plan ne prend
    // jamais l'image.
    let present: Vec<usize> = (0..count)
        .filter(|p| total > 0.0 && weight[*p] / total > 0.15)
        .collect();
    let speaker = match mode {
        Follow::Main => false,
        Follow::Speaker => true,
        Follow::Auto => present.len() > 1,
    };
    // Personnes de gauche à droite (x moyen du visage) : le micro i est la personne i.
    let mean_x = |p: usize| {
        let xs: Vec<f32> = frames
            .iter()
            .flatten()
            .filter(|(q, _)| *q == p)
            .map(|(_, f)| f.x)
            .collect();
        xs.iter().sum::<f32>() / xs.len().max(1) as f32
    };
    let mut left_to_right = present.clone();
    left_to_right.sort_by(|a, b| mean_x(*a).total_cmp(&mean_x(*b)));
    let voiced = voiced.filter(|v| v.mics == present.len() && present.len() >= 2);
    let at = |n: usize, p: usize| frames[n].iter().find(|(q, _)| *q == p).map(|(_, f)| *f);
    if !speaker {
        let picks = (0..frames.len())
            .map(|n| {
                let p = main?;
                at(n, p).map(|face| Subject { person: p, face })
            })
            .collect();
        return or_biggest(&frames, picks);
    }
    // Parole lissée de chaque personne à chaque image (moyenne sur ±TALK_WINDOW images).
    let talk = |n: usize, p: usize| {
        // Avec la voix : 1 pour la personne dont le micro parle, 0 pour les autres.
        if let Some(v) = voiced {
            let mic = v.speaking.get(n).copied().flatten();
            return f32::from(mic.and_then(|m| left_to_right.get(m)) == Some(&p));
        }
        let from = n.saturating_sub(TALK_WINDOW);
        let to = (n + TALK_WINDOW).min(frames.len() - 1);
        (from..=to)
            .filter_map(|m| at(m, p))
            .map(|f| f.talk)
            .sum::<f32>()
            / (to - from + 1) as f32
    };
    // Candidats de chaque image : les personnes qui comptent, et tout visage presque aussi grand
    // que le plus grand de l'image. Dans un plan large d'un podcast, l'invité peu montré ailleurs
    // parle aussi (sur `podcast-live.mp4`, il n'était jamais candidat et le cadre restait sur
    // l'autre).
    let candidates: Vec<Vec<usize>> = frames
        .iter()
        .map(|here| {
            let biggest = here.iter().map(|(_, f)| f.w).fold(0.0, f32::max);
            here.iter()
                .filter(|(p, f)| present.contains(p) || f.w >= biggest * PEER_FACE)
                .map(|(p, _)| *p)
                .collect()
        })
        .collect();
    let mut current: Option<usize> = None;
    let mut since = 0usize;
    let mut challenger: Option<(usize, usize)> = None;
    let mut out = Vec::with_capacity(frames.len());
    for (n, visible) in candidates.iter().enumerate() {
        let loudest = visible
            .iter()
            .copied()
            .max_by(|a, b| talk(n, *a).total_cmp(&talk(n, *b)));
        // Personne ne parle au micro : on garde le plan, on ne devine pas.
        let loudest = loudest.filter(|p| voiced.is_none() || talk(n, *p) > 0.0);
        match current {
            // Personne suivie qui a quitté l'image : on prend celle qui parle le plus.
            Some(p) if !visible.contains(&p) && !visible.is_empty() => {
                current = loudest;
                since = 0;
                challenger = None;
            }
            None => {
                current = loudest.or(main);
                since = 0;
            }
            Some(p) => {
                if let Some(other) = loudest.filter(|o| *o != p)
                    && talk(n, other) > talk(n, p) * 1.5 + 0.002
                {
                    let streak = match challenger {
                        Some((q, k)) if q == other => k + 1,
                        _ => 1,
                    };
                    challenger = Some((other, streak));
                    // Les tours de parole des micros sont déjà confirmés (maintien, plan minimum) : on
                    // les suit sans délai, la coupe tombe au début du tour.
                    if voiced.is_some() || (streak >= SWITCH_AFTER && since >= MIN_SHOT) {
                        current = Some(other);
                        since = 0;
                        challenger = None;
                        // La coupe tombe quand l'autre a PRIS la parole (début de sa série), pas
                        // quand on en est sûr : la bascule arrivait 0,6 s trop tard.
                        let from = (n + 1).saturating_sub(streak);
                        for (m, pick) in out.iter_mut().enumerate().skip(from) {
                            if let Some(face) = at(m, other) {
                                *pick = Some(Subject {
                                    person: other,
                                    face,
                                });
                            }
                        }
                    }
                } else {
                    challenger = None;
                }
            }
        }
        since += 1;
        out.push(current.and_then(|p| at(n, p).map(|face| Subject { person: p, face })));
    }
    if voiced.is_none() {
        wide_shots(&frames, &candidates, &mut out);
    }
    or_biggest(&frames, out)
}

/// Plans larges (deux candidats ou plus, tous petits) : la bouche y tient en quelques pixels et
/// les lèvres se trompent image par image (sur `podcast-live.mp4`, celui qui parlait en
/// gesticulant valait 0). UNE personne par plan, celle qui parle le plus sur tout le plan aux
/// lèvres ET aux mouvements de la tête (celui qui parle bouge, celui qui écoute reste immobile).
fn wide_shots(
    frames: &[Vec<(usize, Face)>],
    candidates: &[Vec<usize>],
    out: &mut [Option<Subject>],
) {
    let at = |n: usize, p: usize| frames[n].iter().find(|(q, _)| *q == p).map(|(_, f)| *f);
    let wide = |n: usize| {
        candidates[n].len() >= 2
            && candidates[n]
                .iter()
                .all(|p| at(n, *p).is_some_and(|f| f.w < SMALL_FACE))
    };
    let mut n = 0;
    while n < frames.len() {
        if !wide(n) {
            n += 1;
            continue;
        }
        let mut end = n + 1;
        while end < frames.len() && wide(end) {
            end += 1;
        }
        // Parole de chaque personne sur le plan : lèvres + mouvement de la tête (en largeurs de
        // visage d'une image d'analyse à la suivante).
        let score = |p: usize| {
            (n..end)
                .map(|m| {
                    let lips = at(m, p).map_or(0.0, |f| f.talk);
                    let head = m
                        .checked_sub(1)
                        .and_then(|k| Some((at(k, p)?, at(m, p)?)))
                        .map_or(0.0, |(a, b)| ((b.x - a.x).abs() + (b.y - a.y).abs()) / a.w);
                    lips + HEAD_WEIGHT * head
                })
                .sum::<f32>()
        };
        let mut people: Vec<usize> = candidates[n..end].iter().flatten().copied().collect();
        people.sort_unstable();
        people.dedup();
        let speaker = people
            .into_iter()
            .max_by(|a, b| score(*a).total_cmp(&score(*b)));
        if let Some(p) = speaker {
            for (m, pick) in out.iter_mut().enumerate().take(end).skip(n) {
                *pick = at(m, p).map(|face| Subject { person: p, face });
            }
        }
        n = end;
    }
}

/// Une image où personne n'est suivi alors qu'un visage s'y voit (un autre plan de la même
/// personne, une personne qui ne « compte » pas sur toute la plage) suit le plus grand visage :
/// jamais de cadrage perdu quand quelqu'un est à l'image.
fn or_biggest(frames: &[Vec<(usize, Face)>], picks: Vec<Option<Subject>>) -> Vec<Option<Subject>> {
    picks
        .into_iter()
        .zip(frames)
        .map(|(pick, here)| {
            pick.or_else(|| {
                here.iter()
                    .max_by(|a, b| (a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h)))
                    .map(|(person, face)| Subject {
                        person: *person,
                        face: *face,
                    })
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(x: f32, talk: f32) -> Face {
        Face {
            x,
            y: 0.4,
            w: 0.15,
            h: 0.25,
            eyes: 0.35,
            mouth: [x - 0.03, 0.47, x + 0.03, 0.47],
            score: 0.9,
            talk,
        }
    }

    fn faces(frames: Vec<Vec<Face>>) -> Faces {
        Faces {
            version: VERSION,
            rate: RATE,
            start: 0,
            frames,
        }
    }

    #[test]
    fn the_analysis_image_keeps_the_media_proportions_at_320_pixels() {
        assert_eq!(analysis_size(1920, 1080), (320, 180));
        assert_eq!(analysis_size(1080, 1920), (180, 320));
        assert_eq!(analysis_size(640, 480), (320, 240));
    }

    #[test]
    fn a_person_back_at_the_same_place_after_another_shot_is_the_same_person() {
        // Plan A (0,3), plan B sur une autre personne (0,7) pendant 20 images, retour au plan A.
        let mut frames = vec![vec![face(0.3, 0.0)]; 10];
        frames.extend(vec![vec![face(0.7, 0.0)]; 20]);
        frames.extend(vec![vec![face(0.31, 0.0)]; 10]);
        let people = people(&faces(frames));
        assert_eq!(people[35][0].0, people[0][0].0);
    }

    #[test]
    fn a_visible_face_is_always_followed_even_when_its_person_does_not_count() {
        // Une personne principale, puis un plan court sur une autre (moins de 15 % de la place).
        let mut frames = vec![vec![face(0.3, 0.0)]; 40];
        frames.extend(vec![vec![face(0.7, 0.0)]; 3]);
        let picks = follow(&faces(frames), Follow::Main, None);
        assert!(picks.iter().all(Option::is_some));
        assert_eq!(picks[41].map(|s| s.face.x), Some(0.7));
    }

    #[test]
    fn a_face_that_moves_a_little_stays_the_same_person() {
        let list = faces(vec![
            vec![face(0.3, 0.0), face(0.7, 0.0)],
            vec![face(0.72, 0.0), face(0.32, 0.0)],
        ]);
        let people = people(&list);
        assert_eq!(people[1][0].0, 1);
        assert_eq!(people[1][1].0, 0);
    }

    #[test]
    fn alone_on_screen_the_main_face_is_followed() {
        let list = faces(vec![vec![face(0.3, 0.0)]; 10]);
        let picks = follow(&list, Follow::Auto, None);
        assert!(picks.iter().all(|s| s.is_some_and(|s| s.person == 0)));
    }

    #[test]
    fn the_speaker_is_followed_once_the_other_has_talked_long_enough() {
        // 0 parle pendant 4 s, puis 1 parle pendant 4 s.
        let mut frames = Vec::new();
        for n in 0..40 {
            let (a, b) = if n < 20 { (0.03, 0.0) } else { (0.0, 0.03) };
            frames.push(vec![face(0.3, a), face(0.7, b)]);
        }
        let picks = follow(&faces(frames), Follow::Auto, None);
        assert_eq!(picks[5].unwrap().person, 0);
        assert_eq!(picks[19].unwrap().person, 0);
        // Changement dès que la parole de 1 l'emporte (lissage d'une image), jamais avant : la
        // coupe est reportée au début de sa série, pas à la fin de la confirmation.
        assert_eq!(picks[20].unwrap().person, 0);
        assert_eq!(picks[21].unwrap().person, 1);
        assert_eq!(picks[30].unwrap().person, 1);
        assert_eq!(picks[39].unwrap().person, 1);
    }

    #[test]
    fn a_short_reply_does_not_take_the_shot() {
        // 1 dit un mot (2 images) au milieu de la parole de 0.
        let mut frames = Vec::new();
        for n in 0..40 {
            let (a, b) = if (20..22).contains(&n) {
                (0.0, 0.03)
            } else {
                (0.03, 0.0)
            };
            frames.push(vec![face(0.3, a), face(0.7, b)]);
        }
        let picks = follow(&faces(frames), Follow::Auto, None);
        assert!(picks.iter().all(|s| s.unwrap().person == 0));
    }

    #[test]
    fn the_voice_picks_the_person_on_the_side_of_the_mic_and_silence_keeps_the_shot() {
        // Micro 0 = gauche, micro 1 = droite ; les lèvres disent l'inverse, la voix prime.
        let frames: Vec<Vec<Face>> = (0..40)
            .map(|_| vec![face(0.3, 0.03), face(0.7, 0.0)])
            .collect();
        let speaking = (0..40)
            .map(|n| match n {
                0..10 => Some(0),
                10..30 => Some(1),
                _ => None,
            })
            .collect();
        let voiced = Voiced { mics: 2, speaking };
        let picks = follow(&faces(frames), Follow::Auto, Some(&voiced));
        let x = |n: usize| picks[n].unwrap().face.x;
        assert_eq!(x(5), 0.3);
        assert_eq!(x(10), 0.7);
        assert_eq!(x(35), 0.7);
    }

    #[test]
    fn a_voice_with_a_wrong_number_of_mics_is_ignored_for_the_lips() {
        let frames: Vec<Vec<Face>> = (0..40)
            .map(|_| vec![face(0.3, 0.0), face(0.7, 0.05)])
            .collect();
        let voiced = Voiced {
            mics: 3,
            speaking: vec![Some(0); 40],
        };
        let picks = follow(&faces(frames), Follow::Auto, Some(&voiced));
        assert_eq!(picks[39].unwrap().face.x, 0.7);
    }
    #[test]
    fn follow_main_ignores_who_talks() {
        let mut frames = Vec::new();
        for _ in 0..30 {
            let mut big = face(0.3, 0.0);
            big.w = 0.3;
            big.h = 0.4;
            frames.push(vec![big, face(0.7, 0.05)]);
        }
        let picks = follow(&faces(frames), Follow::Main, None);
        assert!(picks.iter().all(|s| s.unwrap().person == 0));
    }

    #[test]
    fn in_a_wide_shot_the_one_who_moves_while_talking_is_followed_for_the_whole_shot() {
        // Deux gros plans (chacun 40 % de la place), puis un plan large de petits visages : à
        // gauche il parle en bougeant la tête (lèvres à 0, trop petites), à droite il écoute.
        let small = |x: f32, talk: f32| Face {
            w: 0.05,
            h: 0.09,
            ..face(x, talk)
        };
        let mut frames = Vec::new();
        for _ in 0..20 {
            frames.push(vec![face(0.3, 0.1)]);
        }
        for _ in 0..20 {
            frames.push(vec![face(0.7, 0.1)]);
        }
        for n in 0..25 {
            let wobble = if n % 2 == 0 { 0.0 } else { 0.01 };
            frames.push(vec![small(0.2 + wobble, 0.0), small(0.8, 0.02)]);
        }
        let picks = follow(&faces(frames), Follow::Auto, None);
        let wide: Vec<f32> = picks[40..].iter().map(|s| s.unwrap().face.x).collect();
        assert!(wide.iter().all(|x| *x < 0.5), "{wide:?}");
    }
}
