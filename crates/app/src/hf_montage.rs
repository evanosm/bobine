//! Montage HyperFrames du réalisateur (0.9, lot 4) : `montage.json` de court-viral traduit en UNE
//! transaction Bobine, annulable en une étape et modifiable ensuite comme un montage fait à la main.
//!
//! - rushes : clips natifs (coupes, volume, mouvement par clip en keyframes) ;
//! - pages HyperFrames : compositions (`compositions.rs`), une piste chacune, mode de fusion gardé ;
//! - détourage (vidéo `.webm` avec alpha) : enveloppé dans une petite page HyperFrames, rendue en
//!   ProRes 4444 comme les autres (le décodeur de Bobine ne lit pas l'alpha du VP9) ;
//! - groupe `#speakers` : un nul parent de tout ce qui suit la caméra ; `#plane` : la caméra ;
//! - calques `camera: false` : fixés à l'écran.
//!
//! - étalonnage (`grade`) : à l'identique dans la page du détourage (`data-color-grading`), en
//!   effets natifs approchés sur les rushes (Couleur, Vignette, Grain, Aberration chromatique).
//!
//! Pas encore traduits (notés dans `docs/milestones/0.9.md`) : le préréglage nommé de
//! l'étalonnage (`skin-soft`), les sons, les tweens d'autres propriétés que `scale`, `x`, `y`.

use editor_core::camera::{AddCamera, SetCameraLink};
use editor_core::clip_effects::EffectKind;
use editor_core::command::{
    AddClip, AddEffect, AddNull, AddTrack, SetBlendMode, SetClipProp, SetEffect, SetKeyframe,
    SetParent, SetSequenceSettings,
};
use editor_core::ids::{ClipId, EffectId, MediaId, TrackId};
use editor_core::model::{BlendMode, Easing, PropPath, PropValue, TrackKind, Vec2};
use editor_core::{Command, Flicks, Rational};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::HashMap;

#[derive(Debug, Deserialize)]
pub struct Montage {
    pub fps: u32,
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub tweens: Vec<Tween>,
    /// Point d'ancrage CSS par groupe (`video`, `speakers`, `plane`), ex. « 50% 40% ».
    #[serde(default)]
    pub origins: HashMap<String, String>,
    /// Courbes nommées du montage : « x1,y1,x2,y2 ».
    #[serde(default)]
    pub eases: HashMap<String, String>,
    /// Étalonnage HyperFrames des vidéos `graded` (`data-color-grading`).
    #[serde(default)]
    pub grade: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Layer {
    Video {
        id: String,
        src: String,
        at: f64,
        dur: f64,
        #[serde(rename = "mediaStart", default)]
        media_start: f64,
        /// Gain linéaire ; `null` (détourage) = sans son.
        #[serde(default)]
        volume: Option<f64>,
        #[serde(default)]
        camera: bool,
        #[serde(default)]
        graded: bool,
    },
    Hf {
        id: String,
        file: String,
        #[serde(default)]
        camera: bool,
        #[serde(default)]
        blend: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub struct Tween {
    pub target: String,
    pub method: String,
    #[serde(default)]
    pub from: Map<String, Value>,
    #[serde(default)]
    pub to: Map<String, Value>,
    pub at: f64,
}

impl Layer {
    /// Un calque vidéo de détourage (alpha) : sa source est enveloppée dans une page.
    pub fn is_cutout(&self) -> bool {
        matches!(self, Layer::Video { id, .. } if id.starts_with("cut"))
    }

    /// Fichier relatif au dossier du montage.
    pub fn file(&self) -> Option<&str> {
        match self {
            Layer::Video { src, .. } => Some(src),
            Layer::Hf { file, .. } => Some(file),
            Layer::Other => None,
        }
    }
}

/// Un média importé pour le montage (déjà sondé par l'appelant).
pub struct Source {
    pub media: MediaId,
    pub width: u32,
    pub height: u32,
    pub duration: Flicks,
    pub has_audio: bool,
}

/// Page HyperFrames qui ne montre que la vidéo de détourage `layer` (même cadrage que le banc :
/// `object-fit: cover`, `object-position` du groupe vidéo). `None` si l'id ou le chemin portent
/// des caractères qu'on ne glisse pas dans du HTML.
pub fn cutout_page(montage: &Montage, layer: &Layer) -> Option<String> {
    let Layer::Video {
        id,
        src,
        dur,
        graded,
        ..
    } = layer
    else {
        return None;
    };
    // Même étalonnage que le banc ; JSON réécrit par serde, apostrophes échappées pour l'attribut.
    let grading = match (graded, &montage.grade) {
        (true, Some(grade)) => format!(
            " data-color-grading='{}'",
            serde_json::to_string(grade)
                .ok()?
                .replace('&', "&amp;")
                .replace('\'', "&#39;")
        ),
        _ => String::new(),
    };
    let safe = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
    };
    if !safe(id) || !safe(src) {
        return None;
    }
    let position = montage
        .origins
        .get("video")
        .filter(|o| {
            o.chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '%' | ' ' | '.'))
        })
        .map_or("50% 50%", String::as_str);
    let (w, h) = (montage.width, montage.height);
    Some(format!(
        r#"<!doctype html>
<html><head><meta charset="UTF-8" />
<style>
* {{ margin: 0; padding: 0; }}
html, body {{ width: {w}px; height: {h}px; overflow: hidden; background: transparent; }}
#root {{ position: relative; width: 100%; height: 100%; overflow: hidden; }}
video {{ position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; object-position: {position}; }}
</style></head><body>
<div id="root" data-composition-id="{id}" data-start="0" data-duration="{dur:.3}" data-width="{w}" data-height="{h}">
<video id="{id}" class="clip" data-start="0" data-duration="{dur:.3}" data-track-index="0" muted playsinline{grading} src="{src}"></video>
</div></body></html>
"#
    ))
}

/// Ce qu'un tween anime dans Bobine.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    /// Un clip (rush ou détourage) : échelle autour de son ancre, position.
    Clip,
    /// Le nul du groupe : échelle autour d'un point, compensée en position.
    Null(Vec2),
    /// La caméra : zoom autour d'un point, compensé en position.
    Camera(Vec2),
}

/// Valeurs courantes d'une cible (GSAP part de la dernière valeur pour `to`).
#[derive(Debug, Clone, Copy)]
struct State {
    scale: f64,
    x: f64,
    y: f64,
}

/// Les commandes du montage, à poser dans la séquence active. `sources` : par fichier du
/// montage (pour un détourage, sa page enveloppe). `prefix` rend les ids uniques.
pub fn commands(
    montage: &Montage,
    sources: &HashMap<String, Source>,
    prefix: &str,
) -> Result<Vec<Command>, String> {
    let fps = Rational::new_unchecked(montage.fps.max(1), 1);
    let at =
        |seconds: f64| Flicks::from_frame((seconds * f64::from(montage.fps)).round() as i64, fps);
    let (w, h) = (montage.width as f32, montage.height as f32);
    let origin = |name: &str| origin_point(montage.origins.get(name).map(String::as_str), w, h);

    let mut out = vec![Command::SetSequenceSettings(SetSequenceSettings {
        width: Some(montage.width),
        height: Some(montage.height),
        fps: Some(fps),
        auto_settings: None,
        conform: None,
        micro_fades: None,
    })];
    // Pistes du bas vers le haut : chaque nouvelle piste passe au-dessus (index 0).
    let mut track_of_group: Option<(&str, TrackId)> = None;
    let mut tracks = 0;
    let mut new_track = |out: &mut Vec<Command>, name: &str| {
        tracks += 1;
        let id = TrackId::new(format!("{prefix}.t{tracks}"));
        out.push(Command::AddTrack(AddTrack {
            id: id.clone(),
            kind: TrackKind::Video,
            index: Some(0),
            name: Some(name.to_owned()),
        }));
        id
    };
    let mut clips: HashMap<String, (ClipId, Flicks, Flicks)> = HashMap::new();
    let mut speakers: Vec<ClipId> = Vec::new();
    let mut fixed: Vec<ClipId> = Vec::new();
    let mut graded: Vec<ClipId> = Vec::new();
    let video_anchor = origin("video");

    for layer in &montage.layers {
        let Some(file) = layer.file() else { continue };
        let source = sources
            .get(file)
            .ok_or_else(|| format!("média manquant : {file}"))?;
        let group = match layer {
            Layer::Video { .. } if layer.is_cutout() => "cutout",
            Layer::Video { .. } => "rush",
            _ => "hf",
        };
        let track = match &track_of_group {
            Some((g, t)) if *g == group && group != "hf" => t.clone(),
            _ => {
                let name = match layer {
                    Layer::Hf { id, .. } => id.as_str(),
                    _ => group,
                };
                let t = new_track(&mut out, name);
                track_of_group = Some((group, t.clone()));
                t
            }
        };
        let (id, camera) = match layer {
            Layer::Video { id, camera, .. } | Layer::Hf { id, camera, .. } => (id, *camera),
            Layer::Other => continue,
        };
        let clip = ClipId::new(format!("{prefix}.{id}"));
        let (start, duration, source_in) = match layer {
            Layer::Video {
                at: a,
                dur,
                media_start,
                ..
            } => {
                let source_in = if layer.is_cutout() { 0.0 } else { *media_start };
                (at(*a), at(*dur), at(source_in))
            }
            _ => (
                Flicks::ZERO,
                at(montage.duration).min(source.duration),
                Flicks::ZERO,
            ),
        };
        out.push(Command::AddClip(AddClip {
            id: clip.clone(),
            media: source.media.clone(),
            track,
            at: start,
            source_in: Some(source_in),
            duration: Some(duration),
            mode: None,
        }));
        if let Layer::Video { volume, .. } = layer
            && !layer.is_cutout()
        {
            // Le rush tourne autour du point d'ancrage CSS des vidéos (pixels de la source).
            let fit = (w / source.width.max(1) as f32).max(h / source.height.max(1) as f32);
            out.push(Command::SetClipProp(SetClipProp {
                clip: clip.clone(),
                prop: PropPath::Anchor,
                value: PropValue::Vec2(Vec2 {
                    x: video_anchor.x / fit,
                    y: video_anchor.y / fit,
                }),
            }));
            if let Some(volume) = *volume
                && source.has_audio
                && (volume - 1.0).abs() > 1e-3
                && volume > 0.0
            {
                out.push(Command::SetClipProp(SetClipProp {
                    clip: ClipId::new(format!("{}.a1", clip.0)),
                    prop: PropPath::VolumeDb,
                    value: PropValue::Number((20.0 * volume.log10()) as f32),
                }));
            }
        }
        if layer.is_cutout() {
            out.push(Command::SetClipProp(SetClipProp {
                clip: clip.clone(),
                prop: PropPath::Anchor,
                value: PropValue::Vec2(video_anchor),
            }));
        }
        if let Layer::Hf {
            blend: Some(blend), ..
        } = layer
        {
            let mode = match blend.as_str() {
                "screen" => Some(BlendMode::Screen),
                "multiply" => Some(BlendMode::Multiply),
                "plus-lighter" | "add" => Some(BlendMode::Add),
                _ => None,
            };
            if let Some(mode) = mode {
                out.push(Command::SetBlendMode(SetBlendMode {
                    clips: vec![clip.clone()],
                    mode,
                }));
            }
        }
        if let Layer::Video { graded: true, .. } = layer
            && !layer.is_cutout()
        {
            graded.push(clip.clone());
        }
        // `camera: true` suit `#speakers` puis `#plane` (build.ts de court-viral) : bandes comprises.
        if camera {
            speakers.push(clip.clone());
        }
        if !camera {
            fixed.push(clip.clone());
        }
        clips.insert(id.clone(), (clip, start, duration));
    }

    let whole = at(montage.duration);
    let targets_of = |name: &str| montage.tweens.iter().any(|t| t.target == name);
    let mut targets: HashMap<String, (ClipId, Flicks, Flicks, Target)> = clips
        .iter()
        .map(|(id, (clip, start, dur))| {
            (format!("#{id}"), (clip.clone(), *start, *dur, Target::Clip))
        })
        .collect();
    if targets_of("#speakers") && !speakers.is_empty() {
        let null = ClipId::new(format!("{prefix}.speakers"));
        let track = new_track(&mut out, "speakers");
        out.push(Command::AddNull(AddNull {
            id: null.clone(),
            track,
            at: Flicks::ZERO,
            duration: Some(whole),
        }));
        out.push(Command::SetParent(SetParent {
            clips: speakers,
            parent: null.clone(),
            at: None,
        }));
        targets.insert(
            "#speakers".into(),
            (null, Flicks::ZERO, whole, Target::Null(origin("speakers"))),
        );
    }
    if targets_of("#plane") {
        let camera = ClipId::new(format!("{prefix}.camera"));
        let track = new_track(&mut out, "camera");
        out.push(Command::AddCamera(AddCamera {
            id: camera.clone(),
            track,
            at: Flicks::ZERO,
            duration: Some(whole),
        }));
        targets.insert(
            "#plane".into(),
            (camera, Flicks::ZERO, whole, Target::Camera(origin("plane"))),
        );
    }
    out.extend(grade_effects(montage, &graded, prefix));
    if !fixed.is_empty() {
        out.push(Command::SetCameraLink(SetCameraLink {
            clips: fixed,
            screen_fixed: Some(true),
            depth: None,
        }));
    }

    let mut states: HashMap<String, State> = HashMap::new();
    for tween in &montage.tweens {
        let Some((clip, start, duration, target)) = targets.get(&tween.target) else {
            continue;
        };
        let target = match (target, tween_origin(tween, w, h)) {
            (Target::Null(_), Some(o)) => Target::Null(o),
            (Target::Camera(_), Some(o)) => Target::Camera(o),
            (t, _) => *t,
        };
        let state = states.entry(tween.target.clone()).or_insert(State {
            scale: 1.0,
            x: 0.0,
            y: 0.0,
        });
        let num = |map: &Map<String, Value>, key: &str| map.get(key).and_then(Value::as_f64);
        let (from_map, to_map) = match tween.method.as_str() {
            "fromTo" => (&tween.from, &tween.to),
            "to" | "set" => (&Map::new(), &tween.to),
            // `from` : de ces valeurs vers l'état courant.
            "from" => (&tween.from, &Map::new()),
            _ => continue,
        };
        let pick = |map: &Map<String, Value>, current: State| State {
            scale: num(map, "scale").unwrap_or(current.scale),
            x: num(map, "x").unwrap_or(current.x),
            y: num(map, "y").unwrap_or(current.y),
        };
        let a = pick(from_map, *state);
        let b = pick(to_map, *state);
        let timing = if tween.method == "from" {
            &tween.from
        } else {
            &tween.to
        };
        let length = if tween.method == "set" {
            0.0
        } else {
            num(timing, "duration").unwrap_or(0.5)
        };
        let easing = timing
            .get("ease")
            .and_then(Value::as_str)
            .map_or(gsap_ease("power1.out", &montage.eases), |e| {
                gsap_ease(e, &montage.eases)
            });
        let local = |seconds: f64| {
            let t = at(seconds) - *start;
            Flicks(t.0.clamp(0, duration.0))
        };
        let (t0, t1) = (local(tween.at), local(tween.at + length));
        let animates = |key: &str| {
            [from_map, to_map, timing]
                .iter()
                .any(|m| m.contains_key(key))
        };
        let mut key = |time: Flicks, prop: PropPath, value: PropValue, easing: Easing| {
            out.push(Command::SetKeyframe(SetKeyframe {
                clip: clip.clone(),
                prop,
                time,
                value,
                easing: Some(easing),
            }));
        };
        let moves = animates("x") || animates("y");
        let scales = animates("scale");
        for (time, s, easing) in [(t0, a, easing), (t1, b, Easing::Hold)] {
            let (scale, position) = match target {
                Target::Clip => (
                    s.scale,
                    Vec2 {
                        x: s.x as f32,
                        y: s.y as f32,
                    },
                ),
                // Échelle s autour de o puis translation t : o + s(p − o) + t.
                Target::Null(o) => {
                    let k = (1.0 - s.scale) as f32;
                    (
                        s.scale,
                        Vec2 {
                            x: k * o.x + s.x as f32,
                            y: k * o.y + s.y as f32,
                        },
                    )
                }
                // Caméra (écran = z(p − c)) : z = s et c = ((s − 1)o − t) / s.
                Target::Camera(o) => {
                    let z = s.scale.max(0.01) as f32;
                    let c = |o: f32, t: f64| ((z - 1.0) * o - t as f32) / z;
                    (
                        s.scale,
                        Vec2 {
                            x: c(o.x, s.x),
                            y: c(o.y, s.y),
                        },
                    )
                }
            };
            if scales {
                key(
                    time,
                    PropPath::Scale,
                    PropValue::Number(scale as f32),
                    easing,
                );
            }
            if moves || (scales && !matches!(target, Target::Clip)) {
                key(time, PropPath::Position, PropValue::Vec2(position), easing);
            }
        }
        *state = b;
    }
    Ok(out)
}

/// Étalonnage HyperFrames → effets natifs sur les rushes étalonnés. `adjust` a la même plage
/// que l'effet Couleur (−1 à 1) ; vignette et grain gardent leur dose. shortcut: taille du grain et
/// aberration chromatique convertis à l'œil, préréglage nommé (`preset`) ignoré ; à caler sur
/// des captures côte à côte du banc.
fn grade_effects(montage: &Montage, clips: &[ClipId], prefix: &str) -> Vec<Command> {
    let Some(grade) = montage.grade.as_ref().filter(|_| !clips.is_empty()) else {
        return Vec::new();
    };
    let section = |name: &str| grade.get(name).and_then(Value::as_object);
    let value = |name: &str, key: &str| section(name)?.get(key)?.as_f64();
    let mut out = Vec::new();
    let mut add = |kind: EffectKind, name: &str, params: Vec<(&str, f64)>| {
        let params: std::collections::BTreeMap<String, f32> = params
            .into_iter()
            .filter(|(_, v)| v.abs() > 1e-4)
            .map(|(k, v)| (k.to_owned(), v as f32))
            .collect();
        if params.is_empty() {
            return;
        }
        let effect = EffectId::new(format!("{prefix}.grade.{name}"));
        out.push(Command::AddEffect(AddEffect {
            clips: clips.to_vec(),
            effect: effect.clone(),
            kind,
            preset: None,
            index: None,
        }));
        out.push(Command::SetEffect(SetEffect {
            clips: clips.to_vec(),
            effect,
            params,
            options: Default::default(),
            enabled: None,
            seed: None,
        }));
    };
    let color: Vec<(&str, f64)> = [
        "exposure",
        "contrast",
        "saturation",
        "temperature",
        "tint",
        "highlights",
        "shadows",
        "vibrance",
    ]
    .into_iter()
    .filter_map(|k| Some((k, value("adjust", k)?.clamp(-1.0, 1.0))))
    .collect();
    add(EffectKind::Color, "color", color);
    if let Some(v) = value("details", "vignette") {
        add(
            EffectKind::Vignette,
            "vignette",
            vec![("amount", v.clamp(0.0, 1.0))],
        );
    }
    if let Some(v) = value("details", "grain") {
        let size = 1.0 + 3.0 * value("details", "grainSize").unwrap_or(0.17);
        add(
            EffectKind::Grain,
            "grain",
            vec![
                ("amount", v.clamp(0.0, 1.0)),
                ("size", size.clamp(0.5, 8.0)),
            ],
        );
    }
    if let Some(v) = value("effects", "chromaticAberration") {
        add(
            EffectKind::ChromaticAberration,
            "aberration",
            vec![("offset", (v * 40.0).clamp(0.0, 100.0))],
        );
    }
    out
}

/// « 50% 40% » → décalage depuis le centre, en pixels de la séquence.
fn origin_point(css: Option<&str>, w: f32, h: f32) -> Vec2 {
    let mut parts = css
        .unwrap_or("50% 50%")
        .split_whitespace()
        .map(|p| p.trim_end_matches('%').parse::<f32>().unwrap_or(50.0) / 100.0);
    let fx = parts.next().unwrap_or(0.5);
    let fy = parts.next().unwrap_or(0.5);
    Vec2 {
        x: (fx - 0.5) * w,
        y: (fy - 0.5) * h,
    }
}

fn tween_origin(tween: &Tween, w: f32, h: f32) -> Option<Vec2> {
    let css = tween
        .to
        .get("transformOrigin")
        .or_else(|| tween.from.get("transformOrigin"))?
        .as_str()?;
    Some(origin_point(Some(css), w, h))
}

/// Courbe GSAP → courbe de Bobine (Bézier CSS équivalentes, `easings.net`). Une courbe inconnue
/// devient `power1.out`, celle de GSAP par défaut.
fn gsap_ease(name: &str, custom: &HashMap<String, String>) -> Easing {
    let bezier = |x1, y1, x2, y2| Easing::Bezier { x1, y1, x2, y2 };
    if let Some(points) = custom.get(name) {
        let v: Vec<f32> = points
            .split(',')
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        if let [x1, y1, x2, y2] = v[..] {
            return bezier(x1, y1, x2, y2);
        }
    }
    match name {
        "none" | "linear" | "power0" => Easing::Linear,
        "power1.in" | "quad.in" => bezier(0.11, 0.0, 0.5, 0.0),
        "power1.inOut" | "quad.inOut" => bezier(0.45, 0.0, 0.55, 1.0),
        "power2.in" | "cubic.in" => bezier(0.32, 0.0, 0.67, 0.0),
        "power2.out" | "cubic.out" => bezier(0.33, 1.0, 0.68, 1.0),
        "power2.inOut" | "cubic.inOut" => bezier(0.65, 0.0, 0.35, 1.0),
        "power3.in" | "quart.in" => bezier(0.5, 0.0, 0.75, 0.0),
        "power3.out" | "quart.out" => bezier(0.25, 1.0, 0.5, 1.0),
        "power3.inOut" | "quart.inOut" => bezier(0.76, 0.0, 0.24, 1.0),
        "power4.in" | "quint.in" => bezier(0.64, 0.0, 0.78, 0.0),
        "power4.out" | "quint.out" => bezier(0.22, 1.0, 0.36, 1.0),
        "power4.inOut" | "quint.inOut" => bezier(0.83, 0.0, 0.17, 1.0),
        "sine.in" => bezier(0.12, 0.0, 0.39, 0.0),
        "sine.out" => bezier(0.61, 1.0, 0.88, 1.0),
        "sine.inOut" => bezier(0.37, 0.0, 0.63, 1.0),
        "expo.in" => bezier(0.7, 0.0, 0.84, 0.0),
        "expo.out" => bezier(0.16, 1.0, 0.3, 1.0),
        "expo.inOut" => bezier(0.87, 0.0, 0.13, 1.0),
        "circ.in" => bezier(0.55, 0.0, 1.0, 0.45),
        "circ.out" => bezier(0.0, 0.55, 0.45, 1.0),
        "circ.inOut" => bezier(0.85, 0.0, 0.15, 1.0),
        _ => bezier(0.5, 1.0, 0.89, 1.0),
    }
}

// ---------------------------------------------------------------------------------------
// IPC : importer le montage d'un dossier HyperFrames (dev, avant la vue « Nouveau court »)
// ---------------------------------------------------------------------------------------

/// Plafond de `montage.json` : un montage de plusieurs minutes pèse quelques centaines de Ko.
const MAX_MONTAGE_BYTES: u64 = 4 * 1024 * 1024;

/// Lit `montage.json` (choisi par l'utilisateur), importe ses médias et pose le montage dans la
/// séquence active en UNE étape d'annulation. Renvoie le nombre de commandes appliquées.
#[tauri::command]
#[specta::specta]
pub async fn import_hf_montage(path: String, app: tauri::AppHandle) -> Result<u32, String> {
    let prefix = format!("hf{}", editor_core::ids::new_id());
    let plan = tauri::async_runtime::spawn_blocking(move || prepare(&path, &prefix))
        .await
        .map_err(|e| e.to_string())??;
    let count = plan.len() as u32;
    let transaction = editor_core::Transaction {
        label: "history.importMontage".into(),
        origin: editor_core::Origin::User,
        commands: plan,
    };
    crate::project::apply(&app, &transaction).map_err(|e| e.to_string())?;
    Ok(count)
}

/// Lecture, enveloppes de détourage, sondes et commandes (hors du thread principal).
fn prepare(path: &str, prefix: &str) -> Result<Vec<Command>, String> {
    use editor_core::command::{ImportMedia, ImportedAsset, SetMediaInfo};
    use std::path::{Component, Path};

    let path = Path::new(path);
    let bytes = editor_core::persist::read_limited(path, MAX_MONTAGE_BYTES, &["json"])
        .map_err(|e| e.to_string())?;
    let montage: Montage = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let dir = path.parent().ok_or("montage sans dossier")?;

    let mut files: Vec<(String, std::path::PathBuf)> = Vec::new();
    for layer in &montage.layers {
        let Some(file) = layer.file() else { continue };
        // Un montage reçu est hostile : chemins relatifs, sans remontée.
        let rel = Path::new(file);
        if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(format!("chemin refusé : {file}"));
        }
        let probed = if layer.is_cutout() {
            let page = cutout_page(&montage, layer).ok_or("détourage refusé")?;
            let Layer::Video { id, .. } = layer else {
                continue;
            };
            let wrapper = dir.join(format!("bobine-{id}.html"));
            std::fs::write(&wrapper, page).map_err(|e| e.to_string())?;
            wrapper
        } else {
            dir.join(rel)
        };
        if !files.iter().any(|(f, _)| f == file) {
            files.push((file.to_owned(), probed));
        }
    }

    let mut out = Vec::new();
    let mut assets = Vec::new();
    let mut infos = Vec::new();
    let mut sources = HashMap::new();
    for (index, (file, probed)) in files.iter().enumerate() {
        let (info, facts) =
            crate::library::probe_for_import(probed).map_err(|e| format!("{file} : {e}"))?;
        let fingerprint = editor_media::fingerprint(probed).map_err(|e| e.to_string())?;
        let media = MediaId::new(format!("{prefix}.m{index}"));
        let info = info.to_media_info();
        assets.push(ImportedAsset {
            id: media.clone(),
            path: probed.display().to_string(),
            fingerprint,
        });
        infos.push(Command::SetMediaInfo(SetMediaInfo {
            media: media.clone(),
            info: info.clone(),
        }));
        infos.extend(facts.commands(&media));
        sources.insert(
            file.clone(),
            Source {
                media,
                width: info.width,
                height: info.height,
                duration: info.duration,
                has_audio: info.audio_streams > 0,
            },
        );
    }
    out.push(Command::ImportMedia(ImportMedia { assets }));
    out.extend(infos);
    out.extend(commands(&montage, &sources, prefix)?);
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use editor_core::command::{ImportMedia, ImportedAsset, SetMediaInfo};
    use editor_core::composition::{CompositionInfo, SetMediaComposition};
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::model::{MediaInfo, MediaKind, Project};
    use editor_core::{Editor, Origin, Transaction};

    const SAMPLE: &str = r##"{
      "fps": 30, "width": 1080, "height": 1920, "duration": 6,
      "origins": {"video": "50% 40%", "speakers": "50% 40%", "plane": "50% 50%"},
      "eases": {"brand": "0.22,1,0.36,1"},
      "grade": {"preset": "skin-soft", "intensity": 0.58, "adjust": {"contrast": 0.05, "shadows": 0.08}, "details": {"vignette": 0.14, "grain": 0.16, "grainSize": 0.3}, "effects": {"chromaticAberration": 0.05}},
      "layers": [
        {"kind": "video", "id": "v0", "src": "rush/a.mp4", "at": 0, "dur": 3, "mediaStart": 10, "volume": 0.5, "camera": true, "graded": true},
        {"kind": "video", "id": "v1", "src": "rush/a.mp4", "at": 3, "dur": 3, "mediaStart": 20, "camera": true},
        {"kind": "hf", "id": "behind", "file": "band-behind.html", "camera": true, "blend": "normal"},
        {"kind": "video", "id": "cut0", "src": "cutouts/a.webm", "at": 0, "dur": 3, "camera": true, "graded": true},
        {"kind": "hf", "id": "leaks", "file": "band-leaks.html", "camera": false, "blend": "screen"},
        {"kind": "sound", "id": "s0"}
      ],
      "tweens": [
        {"target": "#v0", "method": "fromTo", "from": {"scale": 1.5, "x": 12}, "to": {"scale": 1.4, "x": -12, "duration": 3, "ease": "none"}, "at": 0},
        {"target": "#cut0", "method": "fromTo", "from": {"scale": 1.5, "x": 12}, "to": {"scale": 1.4, "x": -12, "duration": 3, "ease": "none"}, "at": 0},
        {"target": "#speakers", "method": "fromTo", "from": {"scale": 1}, "to": {"scale": 1.1, "duration": 0.6, "ease": "sine.inOut"}, "at": 2},
        {"target": "#speakers", "method": "to", "to": {"scale": 1, "duration": 0.9, "ease": "brand"}, "at": 3},
        {"target": "#plane", "method": "fromTo", "from": {"scale": 1, "transformOrigin": "50% 40%"}, "to": {"scale": 1.07, "transformOrigin": "50% 40%", "duration": 0.6, "ease": "expo.out"}, "at": 0},
        {"target": "#inconnu", "method": "to", "to": {"opacity": 0}, "at": 1}
      ]
    }"##;

    fn source(media: &str, seconds: i64, audio: bool) -> Source {
        Source {
            media: MediaId::new(media),
            width: 1080,
            height: 1920,
            duration: Flicks::from_seconds(seconds),
            has_audio: audio,
        }
    }

    /// Projet où les fichiers du montage sont déjà importés (sans sonde ni disque).
    fn editor_with(sources: &HashMap<String, Source>) -> Editor {
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let mut commands = vec![Command::ImportMedia(ImportMedia {
            assets: sources
                .iter()
                .map(|(file, s)| ImportedAsset {
                    id: s.media.clone(),
                    path: format!("/m/{file}"),
                    fingerprint: format!("fp-{}", s.media.0),
                })
                .collect(),
        })];
        for (file, s) in sources {
            commands.push(Command::SetMediaInfo(SetMediaInfo {
                media: s.media.clone(),
                info: MediaInfo {
                    kind: MediaKind::Video,
                    duration: s.duration,
                    width: s.width,
                    height: s.height,
                    fps: Rational::new_unchecked(30, 1),
                    audio_streams: u32::from(s.has_audio),
                },
            }));
            if !file.starts_with("rush") {
                commands.push(Command::SetMediaComposition(SetMediaComposition {
                    media: s.media.clone(),
                    composition: CompositionInfo { variables: vec![] },
                }));
            }
        }
        editor.dispatch(&tx(commands)).unwrap();
        editor
    }

    fn tx(commands: Vec<Command>) -> Transaction {
        Transaction {
            label: "test".into(),
            origin: Origin::User,
            commands,
        }
    }

    #[test]
    fn a_montage_becomes_one_valid_transaction_with_native_rushes_and_compositions() {
        let montage: Montage = serde_json::from_str(SAMPLE).unwrap();
        let mut sources = HashMap::new();
        sources.insert("rush/a.mp4".to_owned(), source("rush", 60, true));
        sources.insert("band-behind.html".to_owned(), source("behind", 6, false));
        sources.insert("band-leaks.html".to_owned(), source("leaks", 6, false));
        sources.insert("cutouts/a.webm".to_owned(), source("cut", 3, false));
        let mut editor = editor_with(&sources);
        let commands = commands(&montage, &sources, "hf").unwrap();
        editor.dispatch(&tx(commands)).unwrap();

        let sequence = editor.project().sequences[0].clone();
        let clip = |id: &str| {
            sequence
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .find(|c| c.id.0 == id)
                .unwrap_or_else(|| panic!("{id} absent"))
                .clone()
        };
        let v1 = clip("hf.v1");
        assert_eq!(v1.timeline_start, Flicks::from_seconds(3));
        assert_eq!(v1.source_in, Flicks::from_seconds(20));
        assert_eq!(clip("hf.speakers").id.0, "hf.speakers");
        assert_eq!(clip("hf.v0").props.parent, Some(ClipId::new("hf.speakers")));
        assert_eq!(
            clip("hf.cut0").props.parent,
            Some(ClipId::new("hf.speakers"))
        );
        assert_eq!(clip("hf.leaks").props.blend_mode, BlendMode::Screen);
        assert!(clip("hf.leaks").props.camera.screen_fixed);
        assert!(!clip("hf.behind").props.camera.screen_fixed);
        // Étalonnage : effets natifs sur le rush étalonné, pas sur celui qui ne l'est pas.
        assert_eq!(clip("hf.v0").props.effects.len(), 4);
        assert!(clip("hf.v1").props.effects.is_empty());
        // Volume 0,5 → −6 dB sur l'audio lié.
        let a1 = clip("hf.v0.a1");
        assert!(
            format!("{:?}", a1.props).contains("-6.02"),
            "{:?}",
            a1.props.volume_db
        );

        // Pistes du bas vers le haut : rushes, bande derrière, détourage, lueurs, nul, caméra.
        let names: Vec<String> = sequence
            .tracks
            .iter()
            .filter(|t| t.id.0.starts_with("hf."))
            .map(|t| t.name.clone())
            .collect();
        assert_eq!(
            names,
            ["camera", "speakers", "leaks", "cutout", "behind", "rush"]
        );
    }

    #[test]
    fn gsap_and_custom_curves_become_bezier_easings() {
        let mut custom = HashMap::new();
        custom.insert("brand".to_owned(), "0.22,1,0.36,1".to_owned());
        assert_eq!(gsap_ease("none", &custom), Easing::Linear);
        assert_eq!(
            gsap_ease("brand", &custom),
            Easing::Bezier {
                x1: 0.22,
                y1: 1.0,
                x2: 0.36,
                y2: 1.0
            }
        );
        assert_eq!(
            gsap_ease("inconnue", &custom),
            gsap_ease("power1.out", &custom)
        );
    }

    #[test]
    fn a_cutout_page_refuses_html_in_its_path() {
        let montage: Montage = serde_json::from_str(SAMPLE).unwrap();
        let bad: Layer = serde_json::from_str(
            r#"{"kind": "video", "id": "cut1", "src": "a\"><script>x</script>.webm", "at": 0, "dur": 1}"#,
        )
        .unwrap();
        assert!(cutout_page(&montage, &bad).is_none());
        let page = cutout_page(&montage, &montage.layers[3]).unwrap();
        assert!(page.contains("cutouts/a.webm"));
        assert!(page.contains("data-color-grading='{"), "{page}");
    }
}

#[cfg(test)]
mod real {
    #![allow(clippy::unwrap_used)] // code de test

    /// `BOBINE_HF_MONTAGE=<dossier>/montage.json` : sondes réelles, puis la transaction appliquée
    /// à un projet vide (invariants compris).
    #[test]
    #[ignore = "lit un vrai montage de court-viral"]
    fn a_real_montage_applies_to_an_empty_project() {
        use editor_core::ids::{ProjectId, SequenceId};
        let path = std::env::var("BOBINE_HF_MONTAGE").unwrap();
        let commands = super::prepare(&path, "hf").unwrap();
        let mut editor = editor_core::Editor::new(editor_core::model::Project::new(
            ProjectId::new("p"),
            SequenceId::new("s"),
        ));
        let count = commands.len();
        editor
            .dispatch(&editor_core::Transaction {
                label: "test".into(),
                origin: editor_core::Origin::User,
                commands,
            })
            .unwrap();
        let clips: usize = editor.project().sequences[0]
            .tracks
            .iter()
            .map(|t| t.clips.len())
            .sum();
        eprintln!("{count} commandes, {clips} clips");
    }

    /// Bout en bout (0.9, lot 4) : `BOBINE_HF_MONTAGE` traduit, compositions rendues par
    /// `BOBINE_HF_RENDER`, images composées par le chemin de l'export, écrites en RGBA brut dans
    /// `BOBINE_HF_FRAMES` (`<seconde>.rgba`) pour les comparer au rendu HyperFrames du banc.
    #[test]
    #[ignore = "lance HyperFrames et Chromium, GPU"]
    fn a_real_montage_exports_like_the_bench() {
        use editor_core::ids::{ProjectId, SequenceId};
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let path = std::env::var("BOBINE_HF_MONTAGE").unwrap();
        let out = std::path::PathBuf::from(std::env::var("BOBINE_HF_FRAMES").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        crate::compositions::set_cache_dir(out.join("cache"));
        let mut editor = editor_core::Editor::new(editor_core::model::Project::new(
            ProjectId::new("p"),
            SequenceId::new("s"),
        ));
        editor
            .dispatch(&editor_core::Transaction {
                label: "test".into(),
                origin: editor_core::Origin::User,
                commands: super::prepare(&path, "hf").unwrap(),
            })
            .unwrap();
        let timeline = crate::timeline::Timeline::from_project(
            editor.project(),
            &std::collections::HashMap::new(),
        )
        .unwrap();
        let started = std::time::Instant::now();
        crate::compositions::ensure_all(&timeline, &|| false, &mut |_| {}).unwrap();
        eprintln!(
            "compositions rendues en {:.0} s",
            started.elapsed().as_secs_f64()
        );

        let size = (timeline.sequence.width, timeline.sequence.height);
        let mut renderer = editor_render::OffscreenRenderer::new(size.0, size.1, false).unwrap();
        let mut frames = crate::export::ExportFrames::new(false);
        for second in [1, 5, 9, 12, 16, 22, 28] {
            let time = editor_core::Flicks::from_seconds(second);
            let draws = frames.draws(&timeline, time, &mut renderer).unwrap();
            let pixels = renderer.render(size, [1.0, 1.0], &draws).unwrap().to_vec();
            std::fs::write(out.join(format!("{second}.rgba")), pixels).unwrap();
        }
    }
}
