//! Construction d'un gabarit réglé : chaque brique de la recette devient des commandes NATIVES
//! (clips, keyframes, effets), en réutilisant les constructeurs existants (`presets::build`,
//! `draw::build`, `sfx::build`, `track_null::build`). Les briques se suivent sur une copie du
//! projet (`work`) : une brique voit ce que les précédentes ont posé (le suivi lie les calques
//! posés avant lui).
//!
//! Deux sortes de commandes :
//! - `commands` (JSON) : tout ce qui se monte, validé à la fin par `validate_proposal` (la
//!   barrière « l'IA n'importe rien » s'y applique) ;
//! - `trusted` : les SEULS imports, construits ici pour un son de la banque (`sfx`) ou un
//!   fichier de la bibliothèque rendu par l'hôte (`AgentHost::library`), jamais un chemin écrit
//!   par le modèle.

use super::context::{Area, Context, Cue, Subject};
use super::fit;
use super::templates::{self, Template};
use super::{EffectRequest, say};
use crate::agent::AgentHost;
use crate::track::Region;
use editor_core::command::Command;
use editor_core::model::{
    Animatable, Clip, ClipSource, MediaInfo, MediaKind, Project, Sequence, TrackKind, Vec2,
};
use editor_core::shapes::{LineCap, LineJoin, ShapeGeometry, ShapePaint, ShapeSource, ShapeStroke};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Origin, Rational, Transaction, apply_transaction};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Préréglages d'entrée et de sortie permis dans un gabarit : courbes `ease_out` / `ease_in` et
/// linéaires seulement, aucun ressort ni rebond (pas de `pop_*`, `spin_*`, `bounce`, `wobble`).
pub const ENTRIES: [&str; 6] = [
    "fade_in",
    "slide_up_in",
    "slide_down_in",
    "slide_left_in",
    "slide_right_in",
    "zoom_in",
];
pub const EXITS: [&str; 6] = [
    "fade_out",
    "slide_up_out",
    "slide_down_out",
    "slide_left_out",
    "slide_right_out",
    "zoom_out",
];

/// Un gabarit choisi et réglé.
pub struct Plan<'a> {
    pub template: &'a Template,
    pub params: Map<String, Value>,
    pub cue: Cue,
    pub subject: Option<Subject>,
}

/// Ce que donne la construction.
pub struct Built {
    pub label: String,
    pub trusted: Vec<Command>,
    pub commands: Vec<Value>,
    /// Pour l'utilisateur, dans sa langue (suivi impossible, son absent…).
    pub notes: Vec<String>,
}

/// Les calques visés par une brique.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum On {
    /// Les clips sélectionnés qui se voient.
    #[default]
    Selection,
    /// Le clip sélectionné qui se voit sous le repère.
    CueClip,
    /// Les calques posés par les briques précédentes.
    Layers,
}

/// Une durée : des secondes, `cue` (jusqu'à la fin du repère), `read` (temps de lecture).
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum Span {
    Seconds(f64),
    Named(String),
}

impl Default for Span {
    fn default() -> Span {
        Span::Named("read".into())
    }
}

/// Le style d'un texte. Tailles en fractions : `size` du petit côté du cadre (plus gros en
/// vertical), `stroke_width` aussi, `max_width` de la largeur.
#[derive(Debug, Clone, Deserialize)]
struct Look {
    font: String,
    #[serde(default = "weight")]
    weight: u16,
    size: f64,
    color: String,
    #[serde(default)]
    uppercase: bool,
    #[serde(default)]
    stroke: Option<String>,
    #[serde(default)]
    stroke_width: f64,
    #[serde(default)]
    shadow: Option<String>,
    #[serde(default)]
    glow: Option<String>,
    #[serde(default = "max_width")]
    max_width: f64,
}

fn weight() -> u16 {
    700
}
fn max_width() -> f64 {
    0.8
}
fn padding() -> f64 {
    1.5
}

#[derive(Debug, Clone, Deserialize)]
struct Pulse {
    param: String,
    peak: f64,
    frames: u32,
}

/// Une brique de recette, après remplacement des réglages.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "brick", rename_all = "snake_case")]
enum Brick {
    /// Zoom d'impact (effet `punch_in`) sur le clip du repère.
    PunchIn {
        amount: f32,
        frames: u32,
        release: u32,
    },
    /// Un préréglage d'`apply_preset` (caméra, `title.hook`…) calé sur le repère.
    Preset {
        preset: String,
        #[serde(default)]
        on: On,
        #[serde(default)]
        layout: Option<Value>,
    },
    /// Un effet natif de la pile (flash, lueur, couleur, glitch…).
    Effect {
        kind: String,
        #[serde(default)]
        preset: Option<String>,
        #[serde(default)]
        on: On,
        #[serde(default)]
        at_cue: bool,
        #[serde(default)]
        params: BTreeMap<String, f64>,
        #[serde(default)]
        options: BTreeMap<String, String>,
        #[serde(default)]
        pulse: Option<Pulse>,
    },
    Text {
        text: String,
        look: Look,
        #[serde(default)]
        place: String,
        #[serde(default)]
        duration: Span,
        #[serde(default)]
        enter: Option<String>,
        #[serde(default)]
        exit: Option<String>,
    },
    /// Un groupe de `presets/groups.json` (étiquette, bandeau) : ses lignes de texte, rangées.
    Group {
        preset: String,
        lines: Vec<String>,
        #[serde(default)]
        place: String,
        #[serde(default)]
        duration: Span,
        #[serde(default)]
        enter: Option<String>,
        #[serde(default)]
        exit: Option<String>,
        #[serde(default)]
        glow: Option<String>,
    },
    /// Un dessin SVG paramétré, converti en formes natives (`draw`).
    Draw {
        svg: String,
        #[serde(default)]
        place: String,
        width: f64,
        #[serde(default)]
        duration: Span,
        #[serde(default)]
        animate: Option<String>,
        #[serde(default)]
        count_up: bool,
    },
    /// Un contour (ellipse, rectangle) autour du sujet.
    Outline {
        geometry: String,
        color: String,
        width: f64,
        #[serde(default = "padding")]
        padding: f64,
        #[serde(default)]
        duration: Span,
        #[serde(default)]
        draw_in: bool,
        #[serde(default)]
        enter: Option<String>,
        #[serde(default)]
        exit: Option<String>,
    },
    /// Un bruitage de la banque, son coup sur le repère.
    Sound {
        sound: String,
        #[serde(default)]
        gain_db: f64,
    },
    /// Un élément de la bibliothèque de l'utilisateur (numéro `L<n>`).
    Library {
        item: usize,
        #[serde(default)]
        gain_db: f64,
        #[serde(default)]
        duration: Option<f64>,
        #[serde(default)]
        blend: Option<String>,
    },
    /// Les calques posés suivent le sujet (suivi par zone → nul → `SetParent`).
    Follow {},
    /// Une transition sur chaque coupe entre deux clips sélectionnés qui se suivent.
    Transition { kind: String, duration_s: f64 },
}

/// Les briques d'un gabarit avec ces réglages (sans les briques dont la condition `if` est
/// fausse). `Err` : recette mal écrite (le test de chaque gabarit le voit).
pub fn bricks(template: &Template, params: &Map<String, Value>) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for raw in &template.recipe {
        if let Some(key) = raw.get("if").and_then(Value::as_str)
            && !templates::truthy(params.get(key))
        {
            continue;
        }
        let mut brick = templates::substitute(raw, params);
        if let Value::Object(map) = &mut brick {
            map.remove("if");
        }
        serde_json::from_value::<Brick>(brick.clone())
            .map_err(|e| format!("template `{}`: {e} in {brick}", template.id))?;
        out.push(brick);
    }
    Ok(out)
}

struct Builder<'a> {
    host: &'a dyn AgentHost,
    ctx: &'a Context,
    plan: &'a Plan<'a>,
    lang: &'a str,
    prefix: String,
    label: String,
    work: Project,
    trusted: Vec<Command>,
    commands: Vec<Value>,
    /// Calques posés (clips du haut : un groupe, pas ses enfants).
    layers: Vec<String>,
    notes: Vec<String>,
    n: usize,
}

pub fn build(
    project: &Project,
    ctx: &Context,
    plan: &Plan,
    request: &EffectRequest,
    host: &dyn AgentHost,
) -> Result<Built, String> {
    let lang = request.language.as_str();
    let name = plan.template.name.get(lang);
    let label = if lang.starts_with("fr") {
        format!("Effet : {}", lower_first(name))
    } else {
        format!("Effect: {name}")
    };
    let mut b = Builder {
        host,
        ctx,
        plan,
        lang,
        prefix: format!("{}-fx", request.id_prefix),
        label,
        work: project.clone(),
        trusted: Vec::new(),
        commands: Vec::new(),
        layers: Vec::new(),
        notes: Vec::new(),
        n: 0,
    };
    for raw in bricks(plan.template, &plan.params)? {
        let brick: Brick = serde_json::from_value(raw).map_err(|e| e.to_string())?;
        let before = top_layers(&b.work);
        b.brick(brick)?;
        let after = top_layers(&b.work);
        b.layers
            .extend(after.into_iter().filter(|id| !before.contains(id)));
    }
    if b.commands.is_empty() {
        return Err("this template made nothing on this selection".into());
    }
    Ok(Built {
        label: b.label,
        trusted: b.trusted,
        commands: b.commands,
        notes: b.notes,
    })
}

/// « Zoom impact » → « zoom impact » (après « Effet : »).
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Les clips du haut qui se voient (sans parent, sur une piste vidéo, ni nul ni caméra).
fn top_layers(project: &Project) -> Vec<String> {
    let Some(sequence) = project.active() else {
        return Vec::new();
    };
    sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.props.parent.is_none())
        .filter(|c| !matches!(c.source, ClipSource::Null | ClipSource::Camera))
        .map(|c| c.id.0.clone())
        .collect()
}

fn secs(f: Flicks) -> f64 {
    f.0 as f64 / FLICKS_PER_SECOND as f64
}

fn flicks(s: f64) -> Flicks {
    Flicks((s * FLICKS_PER_SECOND as f64).round() as i64)
}

impl Builder<'_> {
    fn seq(&self) -> Result<&Sequence, String> {
        self.work
            .active()
            .ok_or_else(|| "no active sequence".to_string())
    }

    fn fps(&self) -> Rational {
        self.work
            .active()
            .map_or(Rational::new_unchecked(25, 1), |s| s.fps)
    }

    fn next(&mut self, what: &str) -> String {
        self.n += 1;
        format!("{}-{what}{}", self.prefix, self.n)
    }

    fn cue_frame(&self) -> i64 {
        self.plan.cue.at.to_frame_floor(self.fps())
    }

    /// Applique des commandes JSON à la copie de travail et les garde.
    fn push(&mut self, commands: Vec<Value>) -> Result<(), String> {
        if commands.is_empty() {
            return Ok(());
        }
        let typed = commands
            .iter()
            .map(|c| serde_json::from_value::<Command>(c.clone()).map_err(|e| format!("{e}: {c}")))
            .collect::<Result<Vec<_>, _>>()?;
        self.apply(typed)?;
        self.commands.extend(commands);
        Ok(())
    }

    /// Un import sûr (son de la banque, fichier de la bibliothèque) : appliqué et gardé à part.
    fn push_trusted(&mut self, commands: Vec<Command>) -> Result<(), String> {
        self.apply(commands.clone())?;
        self.trusted.extend(commands);
        Ok(())
    }

    fn apply(&mut self, commands: Vec<Command>) -> Result<(), String> {
        let tx = Transaction {
            label: self.label.clone(),
            origin: Origin::Ai,
            commands,
        };
        self.work = apply_transaction(&self.work, &tx)
            .map_err(|e| format!("the effect was rejected: {e}"))?
            .project;
        Ok(())
    }

    fn clip(&self, id: &str) -> Result<Clip, String> {
        self.seq()?
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .find(|c| c.id.0 == id)
            .cloned()
            .ok_or_else(|| format!("no clip `{id}`"))
    }

    /// Le clip sélectionné qui se voit sous le repère (sinon le premier qui se voit).
    fn cue_clip(&self) -> Result<Clip, String> {
        let at = self.plan.cue.at;
        let visual: Vec<Clip> = self
            .ctx
            .visual
            .iter()
            .filter_map(|id| self.clip(&id.0).ok())
            .collect();
        visual
            .iter()
            .find(|c| c.timeline_start <= at && at < c.end())
            .or(visual.first())
            .cloned()
            .ok_or_else(|| {
                say(
                    self.lang,
                    "Cet effet se pose sur une image : sélectionne un clip vidéo.",
                    "This effect goes on a picture: select a video clip.",
                )
            })
    }

    fn targets(&self, on: On) -> Result<Vec<String>, String> {
        let ids = match on {
            On::Selection => self.ctx.visual.iter().map(|c| c.0.clone()).collect(),
            On::CueClip => vec![self.cue_clip()?.id.0],
            On::Layers => self.layers.clone(),
        };
        if ids.is_empty() {
            return Err(match on {
                On::Layers => "nothing was placed for this brick to act on".to_string(),
                _ => say(
                    self.lang,
                    "Cet effet se pose sur une image : sélectionne un clip vidéo.",
                    "This effect goes on a picture: select a video clip.",
                ),
            });
        }
        Ok(ids)
    }

    /// Début et durée d'un calque posé sur le repère : jamais au-delà de la fin de la sélection.
    fn timing(&self, span: &Span, text: &str) -> Result<(Flicks, Flicks), String> {
        let cue = &self.plan.cue;
        let words = text.split_whitespace().count() as f64;
        let read = (1.0 + 0.3 * words).clamp(1.5, 5.0);
        let seconds = match span {
            Span::Seconds(s) => *s,
            Span::Named(name) if name == "cue" => cue
                .end
                .map(|e| secs(e - cue.at))
                .filter(|s| *s > 0.0)
                .map_or(read, |s| s.max(0.8)),
            Span::Named(_) => read,
        };
        let end = (cue.at + flicks(seconds.clamp(0.1, 60.0))).min(self.ctx.end);
        let fps = self.fps();
        let start = cue.at;
        let frames = (end - start).to_frame_floor(fps);
        if frames < 2 {
            return Err(say(
                self.lang,
                "Le repère est tout au bout de la sélection : pas la place de poser l'effet.",
                "The cue is at the very end of the selection: no room for the effect.",
            ));
        }
        Ok((start, Flicks::from_frame(frames, fps)))
    }

    /// La boîte du sujet à l'écran à l'instant du repère : `[x, y, w, h]`, centre en pixels de
    /// séquence depuis le centre du cadre.
    fn subject_box(&self) -> Option<[f64; 4]> {
        let seq = self.seq().ok()?;
        let (sw, sh) = (f64::from(seq.width), f64::from(seq.height));
        match self.plan.subject.as_ref()? {
            Subject::Area { area, .. } => Some([
                (area.x - 0.5) * sw,
                (area.y - 0.5) * sh,
                area.w * sw,
                area.h * sh,
            ]),
            Subject::Person(p) => {
                let (clip, face, seen) = self.face_at_cue(p.person)?;
                crate::track_null::region_on_screen(
                    &self.work,
                    seq,
                    &clip,
                    clip.timeline_start + clip.local_at_source(seen),
                    face,
                )
            }
        }
    }

    /// Le visage de la personne `person` détecté le plus près du repère (fractions du média) et
    /// l'instant du MÉDIA de cette détection.
    fn face_at_cue(&self, person: usize) -> Option<(Clip, Region, Flicks)> {
        let (clip_id, _, found) = self.ctx.faces_of.as_ref()?;
        let clip = self.clip(&clip_id.0).ok()?;
        let at = self
            .plan
            .cue
            .at
            .max(clip.timeline_start)
            .min(clip.end() - Flicks(1));
        let media_t = clip.source_time_at(at - clip.timeline_start);
        let step = FLICKS_PER_SECOND as f64 / found.rate.max(0.1);
        let index = ((media_t.0 - found.start) as f64 / step).round() as i64;
        let frames = crate::faces::people(found);
        let face = frames
            .iter()
            .enumerate()
            .filter_map(|(n, here)| {
                here.iter()
                    .find(|(p, _)| *p == person)
                    .map(|(_, f)| ((n as i64 - index).abs(), n, *f))
            })
            .min_by_key(|(d, _, _)| *d);
        let (_, n, face) = face?;
        let seen = Flicks(found.start + (n as f64 * step).round() as i64);
        Some((
            clip,
            Region {
                x: f64::from(face.x),
                y: f64::from(face.y),
                w: f64::from(face.w),
                h: f64::from(face.h),
            },
            seen,
        ))
    }

    /// Où poser un calque (centre, pixels depuis le centre du cadre), dans la zone sûre.
    fn place(&self, place: &str) -> Result<(f64, f64), String> {
        let seq = self.seq()?;
        let (w, h) = (f64::from(seq.width), f64::from(seq.height));
        let portrait = h > w;
        let subject = self.subject_box();
        let (x, y) = match (place, subject) {
            ("upper", _) => (0.0, -0.28 * h),
            ("lower", _) => (0.0, 0.30 * h),
            ("near_subject", Some([sx, sy, _, sh])) => {
                let below = sy + sh * 0.5 + 0.09 * h;
                if below < 0.40 * h {
                    (sx, below)
                } else {
                    (sx, sy - sh * 0.5 - 0.09 * h)
                }
            }
            ("above_subject", Some([sx, sy, sw, sh])) => (sx + sw * 0.1, sy - sh * 0.5 - 0.1 * h),
            ("above_subject", None) => (0.0, -0.12 * h),
            ("on_subject", Some([sx, sy, _, _])) => (sx, sy),
            ("lower_left" | "near_subject", _) => {
                if portrait {
                    (-0.12 * w, 0.32 * h)
                } else {
                    (-0.28 * w, 0.33 * h)
                }
            }
            _ => (0.0, 0.0),
        };
        Ok((x.clamp(-0.38 * w, 0.38 * w), y.clamp(-0.42 * h, 0.42 * h)))
    }

    /// Les visages détectés à l'écran entre `from` et `to` (temps de la timeline), sur le clip
    /// où ils ont été mesurés.
    fn faces_on_screen(&self, from: Flicks, to: Flicks) -> Vec<fit::Rect> {
        let Some((clip_id, _, found)) = self.ctx.faces_of.as_ref() else {
            return Vec::new();
        };
        let (Ok(seq), Ok(clip)) = (self.seq(), self.clip(&clip_id.0)) else {
            return Vec::new();
        };
        let step = FLICKS_PER_SECOND as f64 / found.rate.max(0.1);
        let mut out = Vec::new();
        for (n, frame) in found.frames.iter().enumerate() {
            let media_t = Flicks(found.start + (n as f64 * step).round() as i64);
            let at = clip.timeline_start + clip.local_at_source(media_t);
            if at < from.max(clip.timeline_start) || at >= to.min(clip.end()) {
                continue;
            }
            for face in frame.iter().filter(|f| f.score >= MIN_FACE_SCORE) {
                let region = Region {
                    x: f64::from(face.x),
                    y: f64::from(face.y),
                    w: f64::from(face.w),
                    h: f64::from(face.h),
                };
                if let Some([x, y, w, h]) =
                    crate::track_null::region_on_screen(&self.work, seq, &clip, at, region)
                {
                    out.push(fit::Rect { x, y, w, h });
                }
            }
        }
        out
    }

    /// Écarte le calque `id` des visages vus pendant qu'il se voit et le garde dans la zone sûre
    /// (`fit`). Un calque lié (suivi) ou à la position animée ne bouge pas.
    fn refit(&mut self, id: &str) -> Result<(), String> {
        let clip = self.clip(id)?;
        if clip.props.parent.is_some() {
            return Ok(());
        }
        let seq = self.seq()?;
        let (Some(wanted), Some(size)) =
            (fit::fixed_position(&clip), fit::layer_size(seq, &clip, 0))
        else {
            return Ok(());
        };
        let frame = (f64::from(seq.width), f64::from(seq.height));
        let faces = self.faces_on_screen(clip.timeline_start, clip.end());
        let (x, y) = fit::clear_of_faces(frame, wanted, size, &faces);
        if (x - wanted.0).abs() < 0.5 && (y - wanted.1).abs() < 0.5 {
            return Ok(());
        }
        self.push(vec![
            json!({"type": "SetClipProp", "clip": id, "prop": "position",
                "value": {"x": x.round(), "y": y.round()}}),
        ])
    }

    /// Unité de taille des textes : le petit côté du cadre, plus gros en vertical (vu sur un
    /// téléphone), comme le titre d'accroche (`titles.rs`).
    fn unit(&self) -> Result<f64, String> {
        let seq = self.seq()?;
        let (w, h) = (f64::from(seq.width), f64::from(seq.height));
        Ok(if h > w { w * 1.4 } else { h })
    }

    /// Une piste neuve au nom de l'effet (vidéo : tout en haut) : son id et sa commande.
    fn new_track(&mut self, kind: &str) -> (String, Value) {
        let id = self.next("track");
        let index = if kind == "video" {
            json!(0)
        } else {
            Value::Null
        };
        let command = json!({"type": "AddTrack", "id": id, "kind": kind, "index": index,
            "name": self.label});
        (id, command)
    }

    /// Un préréglage d'`apply_preset` sur `clips`, à l'image `frame`.
    fn preset(&mut self, preset: &str, clips: &[String], frame: i64) -> Result<(), String> {
        let id = self.next("p");
        let input = json!({"label": self.label, "preset": preset, "clips": clips,
            "at_f": [frame]});
        let (_, commands, _) = crate::presets::build(
            &self.work,
            &input,
            &id,
            Flicks::from_frame(frame, self.fps()),
        )?;
        self.push(commands)
    }

    /// Entrée au début et sortie à la fin des calques `clips`.
    fn animate(
        &mut self,
        clips: &[String],
        enter: Option<&str>,
        exit: Option<&str>,
    ) -> Result<(), String> {
        let frame = self.cue_frame();
        if let Some(enter) = enter {
            if !ENTRIES.contains(&enter) && enter != "draw" {
                return Err(format!("entry `{enter}` is not allowed in a template"));
            }
            self.preset(enter, clips, frame)?;
        }
        if let Some(exit) = exit {
            if !EXITS.contains(&exit) {
                return Err(format!("exit `{exit}` is not allowed in a template"));
            }
            self.preset(exit, clips, frame)?;
        }
        Ok(())
    }

    fn brick(&mut self, brick: Brick) -> Result<(), String> {
        match brick {
            Brick::PunchIn {
                amount,
                frames,
                release,
            } => {
                let clip = self.cue_clip()?;
                let effect = self.next("punch");
                self.push(vec![json!({"type": "PunchIn", "clip": clip.id.0,
                    "at": (self.plan.cue.at - clip.timeline_start).0.max(0),
                    "amount": amount, "frames": frames, "release": release, "effect": effect})])
            }
            Brick::Preset { preset, on, layout } => {
                let clips = if preset.starts_with("title.") {
                    Vec::new()
                } else {
                    self.targets(on)?
                };
                let id = self.next("p");
                let mut input = json!({"label": self.label, "preset": preset, "clips": clips,
                    "at_f": [self.cue_frame()]});
                if let Some(layout) = layout {
                    input["layout"] = layout;
                }
                let before = top_layers(&self.work);
                let (_, commands, _) =
                    crate::presets::build(&self.work, &input, &id, self.plan.cue.at)?;
                self.push(commands)?;
                // Un titre tout fait (`title.hook`…) a sa place fixe : écartée des visages.
                for layer in top_layers(&self.work) {
                    if !before.contains(&layer) {
                        self.refit(&layer)?;
                    }
                }
                Ok(())
            }
            Brick::Effect {
                kind,
                preset,
                on,
                at_cue,
                params,
                options,
                pulse,
            } => self.effect(&kind, preset, on, at_cue, params, options, pulse),
            Brick::Text {
                text,
                look,
                place,
                duration,
                enter,
                exit,
            } => {
                let (at, length) = self.timing(&duration, &text)?;
                let (track, add_track) = self.new_track("video");
                let id = self.next("text");
                let style = self.text_style(&look)?;
                let (x, y) = self.place(&place)?;
                self.push(vec![
                    add_track,
                    json!({"type": "AddTextClip", "id": id, "track": track, "at": at.0,
                        "duration": length.0, "text": text, "style": style,
                        "position": {"x": x.round(), "y": y.round()}}),
                ])?;
                self.refit(&id)?;
                self.animate(&[id], enter.as_deref(), exit.as_deref())
            }
            Brick::Group {
                preset,
                lines,
                place,
                duration,
                enter,
                exit,
                glow,
            } => self.group(&preset, &lines, &place, &duration, enter, exit, glow),
            Brick::Draw {
                svg,
                place,
                width,
                duration,
                animate,
                count_up,
            } => {
                let (at, length) = self.timing(&duration, "")?;
                let seq = self.seq()?;
                let (w, h) = (f64::from(seq.width), f64::from(seq.height));
                let fps = seq.fps;
                let (x, y) = self.place(&place)?;
                let id = self.next("draw");
                let input = json!({"label": self.label, "svg": svg,
                    "at_f": at.to_frame_floor(fps), "duration_f": length.to_frame_floor(fps),
                    "place": {"x": 0.5 + x / w, "y": 0.5 + y / h, "width": width},
                    "count_up": count_up});
                let built = crate::draw::build(&self.work, &input, &id, at)?;
                self.push(built.commands)?;
                self.refit(&built.group)?;
                let Some(preset) = animate else {
                    return Ok(());
                };
                if !ENTRIES.contains(&preset.as_str()) && preset != "draw" {
                    return Err(format!("`{preset}` is not allowed in a template"));
                }
                let ask = json!({"preset": preset, "label": self.label, "clips": [built.group]});
                let (_, commands, _) =
                    crate::presets::build(&self.work, &ask, &format!("{id}-anim"), at)?;
                self.push(commands)
            }
            Brick::Outline {
                geometry,
                color,
                width,
                padding,
                duration,
                draw_in,
                enter,
                exit,
            } => {
                let Some([x, y, bw, bh]) = self.subject_box() else {
                    return Err(say(
                        self.lang,
                        "Cet effet entoure un sujet : nomme une personne ou une zone.",
                        "This effect outlines a subject: name a person or an area.",
                    ));
                };
                let (at, length) = self.timing(&duration, "")?;
                let unit = self.unit()?;
                let size = Vec2 {
                    x: (bw * padding).round() as f32,
                    y: (bh * padding).round() as f32,
                };
                let geometry = match geometry.as_str() {
                    "rectangle" => ShapeGeometry::Rectangle {
                        size: Animatable::Static(size),
                        corner_radius: Animatable::Static((size.x.min(size.y) * 0.12).round()),
                    },
                    _ => ShapeGeometry::Ellipse {
                        size: Animatable::Static(size),
                    },
                };
                let shape = ShapeSource {
                    geometry,
                    fill: None,
                    stroke: Some(ShapeStroke {
                        paint: ShapePaint::Solid { color },
                        width: Animatable::Static((width * unit).max(2.0).round() as f32),
                        join: LineJoin::Round,
                        cap: LineCap::Round,
                    }),
                    trim: Default::default(),
                };
                let (track, add_track) = self.new_track("video");
                let id = self.next("outline");
                self.push(vec![
                    add_track,
                    json!({"type": "AddShape", "id": id, "track": track, "at": at.0,
                        "duration": length.0, "shape": shape,
                        "position": {"x": x.round(), "y": y.round()}}),
                ])?;
                let enter = if draw_in {
                    Some("draw")
                } else {
                    enter.as_deref()
                };
                self.animate(&[id], enter, exit.as_deref())
            }
            Brick::Sound { sound, gain_db } => self.sound(&sound, gain_db),
            Brick::Library {
                item,
                gain_db,
                duration,
                blend,
            } => self.library(item, gain_db, duration, blend),
            Brick::Follow {} => self.follow(),
            Brick::Transition { kind, duration_s } => {
                let seq = self.seq()?;
                let mut pairs = Vec::new();
                for track in seq.tracks.iter().filter(|t| t.kind == TrackKind::Video) {
                    let mut chosen: Vec<&Clip> = track
                        .clips
                        .iter()
                        .filter(|c| self.ctx.visual.contains(&c.id))
                        .collect();
                    chosen.sort_by_key(|c| c.timeline_start);
                    for pair in chosen.windows(2) {
                        if pair[0].end() == pair[1].timeline_start {
                            pairs.push(pair[0].id.0.clone());
                        }
                    }
                }
                if pairs.is_empty() {
                    return Err(say(
                        self.lang,
                        "Une transition se pose entre deux clips qui se suivent : sélectionne-les tous les deux.",
                        "A transition goes between two clips that follow each other: select both.",
                    ));
                }
                let mut commands = Vec::new();
                for clip in pairs {
                    let id = self.next("tr");
                    commands.push(json!({"type": "AddTransition", "id": id, "clip": clip,
                        "kind": kind, "duration": flicks(duration_s).0}));
                }
                self.push(commands)
            }
        }
    }

    #[allow(clippy::too_many_arguments)] // les champs de la brique, lus une fois
    fn effect(
        &mut self,
        kind: &str,
        preset: Option<String>,
        on: On,
        at_cue: bool,
        params: BTreeMap<String, f64>,
        options: BTreeMap<String, String>,
        pulse: Option<Pulse>,
    ) -> Result<(), String> {
        let clips = self.targets(on)?;
        let effect = self.next("fx");
        let fps = self.fps();
        let mut commands = vec![
            json!({"type": "AddEffect", "clips": clips, "effect": effect,
            "kind": kind, "preset": preset, "index": null}),
        ];
        for id in &clips {
            let clip = self.clip(id)?;
            let rel = (self.plan.cue.at - clip.timeline_start).max(Flicks::ZERO);
            let mut values: Map<String, Value> =
                params.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
            // Le flash part de l'image du repère, pas du début du clip.
            if at_cue && kind == "flash" {
                values.insert("offset".into(), json!(rel.to_frame_floor(fps)));
            }
            if !values.is_empty() || !options.is_empty() {
                commands.push(json!({"type": "SetEffect", "clips": [id], "effect": effect,
                    "params": values, "options": options, "enabled": null, "seed": null}));
            }
            if let Some(pulse) = &pulse {
                let prop = json!({"effect": {"effect": effect, "param": pulse.param}});
                let one = Flicks::from_frame(1, fps);
                let peak_at = rel.min(clip.duration - one);
                let fall = (peak_at + Flicks::from_frame(i64::from(pulse.frames), fps))
                    .min(clip.duration - one);
                if peak_at > Flicks::ZERO {
                    commands.push(json!({"type": "SetKeyframe", "clip": id, "prop": prop,
                        "time": (peak_at - one).max(Flicks::ZERO).0, "value": 0,
                        "easing": {"type": "linear"}}));
                }
                commands.push(json!({"type": "SetKeyframe", "clip": id, "prop": prop,
                    "time": peak_at.0, "value": pulse.peak, "easing": {"type": "ease_out"}}));
                if fall > peak_at {
                    commands.push(json!({"type": "SetKeyframe", "clip": id, "prop": prop,
                        "time": fall.0, "value": 0, "easing": {"type": "linear"}}));
                }
            }
        }
        self.push(commands)
    }

    fn text_style(&self, look: &Look) -> Result<Value, String> {
        let unit = self.unit()?;
        let seq = self.seq()?;
        let size = (look.size * unit).round();
        let mut style = json!({
            "font_family": look.font, "font_weight": look.weight, "font_size": size,
            "fill": {"type": "solid", "color": look.color},
            "align": "center", "line_height": 1.05, "uppercase": look.uppercase,
            "max_width": (look.max_width * f64::from(seq.width)).round()
        });
        if let Some(color) = &look.stroke {
            style["stroke"] = json!({"enabled": true, "color": color,
                "width": (look.stroke_width * unit).max(1.0).round()});
        }
        if let Some(color) = &look.shadow {
            style["shadow"] = json!({"enabled": true, "color": color,
                "offset": {"x": 0, "y": (size * 0.04).round()}, "blur": (size * 0.12).round()});
        }
        if let Some(color) = &look.glow {
            style["glow"] =
                json!({"enabled": true, "color": color, "radius": (size * 0.35).round()});
        }
        Ok(style)
    }

    #[allow(clippy::too_many_arguments)] // les champs de la brique, lus une fois
    fn group(
        &mut self,
        preset: &str,
        lines: &[String],
        place: &str,
        duration: &Span,
        enter: Option<String>,
        exit: Option<String>,
        glow: Option<String>,
    ) -> Result<(), String> {
        let recipe =
            group_lines(preset).ok_or_else(|| format!("unknown group preset `{preset}`"))?;
        let seq = self.seq()?;
        // Tailles du préréglage pour un cadre de 1080 de haut, comme `group_build`.
        let k = f64::from(seq.height) / 1080.0;
        let all_text = lines.join(" ");
        let (at, length) = self.timing(duration, &all_text)?;
        let mut commands = Vec::new();
        let mut texts = Vec::new();
        for (line, style) in lines.iter().zip(recipe.iter()) {
            if line.trim().is_empty() {
                continue;
            }
            let (track, add_track) = self.new_track("video");
            let id = self.next("line");
            let mut text_style = json!({"font_size": (style.size * k).round(),
                "font_weight": style.weight,
                "fill": {"type": "solid", "color": style.color.as_deref().unwrap_or("#FFFFFF")},
                "align": "left"});
            if let Some(color) = &glow {
                text_style["glow"] = json!({"enabled": true, "color": color,
                    "radius": (style.size * k * 0.4).round()});
            }
            commands.push(add_track);
            commands.push(
                json!({"type": "AddTextClip", "id": id, "track": track, "at": at.0,
                "duration": length.0, "text": line.trim(), "style": text_style}),
            );
            texts.push(id);
        }
        if texts.is_empty() {
            return Err("the tag has no text".into());
        }
        self.push(commands)?;
        let id = self.next("g");
        let input = json!({"label": self.label, "preset": format!("group.{preset}"),
            "clips": texts});
        let (_, commands, _) = crate::presets::build(&self.work, &input, &id, at)?;
        self.push(commands)?;
        let group = format!("{id}-group");
        let (x, y) = self.place(place)?;
        self.push(vec![
            json!({"type": "SetClipProp", "clip": group, "prop": "position",
            "value": {"x": x.round(), "y": y.round()}}),
        ])?;
        self.refit(&group)?;
        self.animate(&[group], enter.as_deref(), exit.as_deref())
    }

    fn sound(&mut self, sound: &str, gain_db: f64) -> Result<(), String> {
        let id = self.next("snd");
        let input = json!({"sounds": [{"sound": sound, "at_f": [self.cue_frame()],
            "gain_db": gain_db}]});
        let host = self.host;
        let built = crate::sfx::build(&self.work, &input, &id, &|s| host.sound_file(s));
        let commands = match built {
            Ok((commands, _)) => commands,
            Err(e) => {
                // Le son accompagne l'effet : sans lui, l'effet reste.
                self.notes.push(say(
                    self.lang,
                    &format!("Bruitage non posé ({e})."),
                    &format!("Sound not placed ({e})."),
                ));
                return Ok(());
            }
        };
        let (imports, rest): (Vec<Command>, Vec<Command>) = commands
            .into_iter()
            .partition(|c| matches!(c, Command::ImportMedia(_) | Command::SetMediaInfo(_)));
        self.push_trusted(imports)?;
        let rest = rest
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        self.push(rest)
    }

    /// Un élément de la bibliothèque : importé SEULEMENT depuis la liste de l'hôte (le modèle cite
    /// un numéro, jamais un chemin), puis posé sur le repère.
    fn library(
        &mut self,
        item: usize,
        gain_db: f64,
        duration: Option<f64>,
        blend: Option<String>,
    ) -> Result<(), String> {
        let entry = item
            .checked_sub(1)
            .and_then(|i| self.ctx.library.get(i))
            .cloned()
            .ok_or_else(|| format!("there is no library item L{item}"))?;
        let path = std::path::Path::new(&entry.path);
        let fingerprint = editor_media::fingerprint(path).map_err(|e| {
            say(
                self.lang,
                &format!("« {} » n'a pas pu être lu ({e}).", entry.name),
                &format!("“{}” could not be read ({e}).", entry.name),
            )
        })?;
        let audio = entry.kind == "audio";
        let info = if audio {
            let length = entry.duration_s.unwrap_or(2.0).clamp(0.05, 600.0);
            MediaInfo {
                kind: MediaKind::Audio,
                duration: flicks(length),
                width: 0,
                height: 0,
                fps: Rational::new_unchecked(25, 1),
                audio_streams: 1,
            }
        } else {
            editor_media::probe(path)
                .map_err(|e| format!("“{}” could not be probed: {e}", entry.name))?
                .to_media_info()
        };
        let media = format!(
            "lib-{}",
            fingerprint
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect::<String>()
        );
        if !self.work.media.iter().any(|m| m.id.0 == media) {
            self.push_trusted(vec![
                Command::ImportMedia(editor_core::command::ImportMedia {
                    assets: vec![editor_core::command::ImportedAsset {
                        id: editor_core::ids::MediaId::new(media.clone()),
                        path: entry.path.clone(),
                        fingerprint,
                    }],
                }),
                Command::SetMediaInfo(editor_core::command::SetMediaInfo {
                    media: editor_core::ids::MediaId::new(media.clone()),
                    info: info.clone(),
                }),
            ])?;
        }
        let at = self.plan.cue.at;
        let mut length = if info.kind == MediaKind::Image {
            flicks(duration.unwrap_or(2.0))
        } else {
            info.duration
        };
        if let Some(d) = duration {
            length = length.min(flicks(d));
        }
        if !audio {
            // Une incrustation reste dans la sélection.
            length = length.min(self.ctx.end - at);
        }
        let frames = length.to_frame_floor(self.fps());
        if frames < 1 {
            return Err("no room for this item after the cue".into());
        }
        let length = Flicks::from_frame(frames, self.fps());
        let (track, add_track) = self.new_track(if audio { "audio" } else { "video" });
        let clip = self.next("lib");
        let mut commands = vec![
            add_track,
            json!({"type": "AddClip", "id": clip, "media": media, "track": track, "at": at.0,
                "duration": length.0}),
        ];
        if audio && gain_db != 0.0 {
            commands.push(
                json!({"type": "SetClipProp", "clip": clip, "prop": "volume_db",
                "value": gain_db}),
            );
        }
        if let Some(mode) = blend.filter(|_| !audio) {
            commands.push(json!({"type": "SetBlendMode", "clips": [clip], "mode": mode}));
        }
        self.push(commands)
    }

    /// Les calques posés suivent le sujet : sa zone est suivie par l'hôte, devient un nul animé,
    /// et les calques s'y lient. Sans suivi fiable : l'effet reste fixe et le message le dit.
    fn follow(&mut self) -> Result<(), String> {
        let Some(subject) = self.plan.subject.clone() else {
            return Ok(());
        };
        if self.layers.is_empty() {
            return Ok(());
        }
        match self.track(&subject) {
            Ok(parent) => {
                let layers = self.layers.clone();
                self.push(vec![
                    json!({"type": "SetParent", "clips": layers, "parent": parent,
                    "at": self.plan.cue.at.0}),
                ])
            }
            Err(e) => {
                self.notes.push(say(
                    self.lang,
                    &format!("Le suivi n'a pas tenu, l'effet reste fixe ({e})."),
                    &format!("Tracking did not hold, the effect stays fixed ({e})."),
                ));
                Ok(())
            }
        }
    }

    /// Suit le sujet et pose le nul : rend son id.
    fn track(&mut self, subject: &Subject) -> Result<String, String> {
        let at = self.plan.cue.at;
        let (clip, request) = match subject {
            Subject::Person(p) => {
                // Départ du suivi = la boîte du visage, un peu agrandie (cheveux, contour : de la
                // texture à suivre), à un instant où ce visage est DÉTECTÉ, jamais à côté.
                let (clip, face, seen) = self
                    .face_at_cue(p.person)
                    .ok_or("the person is not seen in the selection")?;
                let (from, to) = clip.material_range();
                let request = crate::track::Request {
                    at: seen.0,
                    region: grown(face, FACE_MARGIN),
                    from: from.0,
                    to: (to - Flicks(1)).max(from).0,
                };
                (clip, request)
            }
            Subject::Area { area, .. } => {
                let clip = self.cue_clip()?;
                let Area { x, y, w, h } = *area;
                let seq = self.seq()?;
                let request = crate::track_null::request(
                    &self.work,
                    seq,
                    &clip,
                    at.max(clip.timeline_start),
                    Region { x, y, w, h },
                )?;
                (clip, request)
            }
        };
        let media = clip.media().ok_or("only a video can be tracked")?.0.clone();
        let track = self.host.track_region(&media, &request)?;
        let id = self.next("track");
        let seq = self.seq()?;
        let (commands, summary) = crate::track_null::build(
            &self.work,
            seq,
            &clip,
            &track,
            at.max(clip.timeline_start),
            &id,
        )?;
        self.push(commands)?;
        Ok(summary.null)
    }
}

/// Confiance minimale d'un visage pour qu'un texte l'évite.
const MIN_FACE_SCORE: f32 = 0.5;

/// Agrandissement de la boîte d'un visage pour en partir au suivi.
const FACE_MARGIN: f64 = 1.3;

/// `region` agrandie de `factor` autour de son centre, gardée dans l'image.
fn grown(region: Region, factor: f64) -> Region {
    let w = (region.w * factor).min(1.0);
    let h = (region.h * factor).min(1.0);
    Region {
        x: region.x.clamp(w / 2.0, 1.0 - w / 2.0),
        y: region.y.clamp(h / 2.0, 1.0 - h / 2.0),
        w,
        h,
    }
}

/// Une ligne de texte d'un groupe de `presets/groups.json` : taille et graisse pour 1080 p.
#[derive(Debug, Clone, Deserialize)]
struct GroupLine {
    size: f64,
    weight: u16,
    #[serde(default)]
    color: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct GroupLines {
    id: String,
    lines: Vec<GroupLine>,
}

/// Les lignes d'un groupe, lues dans le MÊME fichier que l'interface et `presets.rs`.
fn group_lines(id: &str) -> Option<Vec<GroupLine>> {
    static ALL: OnceLock<Vec<GroupLines>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let file: Value = serde_json::from_str(include_str!("../../../../presets/groups.json"))
            .unwrap_or_default();
        file.get("presets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| serde_json::from_value::<GroupLines>(p.clone()).ok())
            .collect()
    });
    all.iter().find(|g| g.id == id).map(|g| g.lines.clone())
}
