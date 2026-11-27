//! Formes (0.6-0, lot B pour le dessin) : la source d'un clip forme (`ClipSource::Shape`),
//! sa géométrie (rectangle à coins, ellipse, polygone, étoile, tracé libre), son remplissage
//! (couleur, dégradé linéaire ou radial), son contour et son trim path (début, fin, décalage).
//!
//! Repris de `graphics/shapes.rs` du tag `avant-refresh` (V3), refait autour du tracé commun
//! (`path.rs`) : TOUTE géométrie s'évalue en un `BezierPath` (`shape_at`), que le rendu dessine,
//! rogne (trim) et remplit sans connaître le type de forme.
//!
//! Repère : pixels de séquence, origine au centre du clip (sa position), y vers le bas.
//! Propriétés animables (une seule grammaire, `SetKeyframe`) : `shape_size`, `corner_radius`,
//! `shape_radius`, `inner_radius`, `stroke_width`, `trim_start`, `trim_end`, `trim_offset` ;
//! le tracé libre (`shape_path`) par `SetShapePath`.

use crate::animation::{Lerp, anim_values, keys_problem};
use crate::apply::{GraphicPlacement, active_mut, add_graphic_clip, clip, update_clip, upsert_key};
use crate::command::EditMode;
use crate::error::CommandError;
use crate::graphics::parse_color;
use crate::ids::{ClipId, TrackId};
use crate::keyframes::AnimMut;
use crate::model::{Animatable, Clip, ClipSource, Easing, Project, PropPath, Vec2};
use crate::path::{
    BezierPath, BezierPoint, MAX_PATH_COORD, animated_path_problem, path_problem, same_shape,
};
use crate::time::Flicks;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Plus grande taille ou rayon d'une forme, en pixels.
pub const MAX_SHAPE_SIZE: f32 = 100_000.0;
/// Côtés d'un polygone, branches d'une étoile.
pub const MIN_CORNERS: u32 = 3;
pub const MAX_CORNERS: u32 = 64;
/// Épaisseur de contour maximale, en pixels.
pub const MAX_STROKE_WIDTH: f32 = 2_000.0;
/// Arrêts d'un dégradé.
pub const MAX_GRADIENT_STOPS: usize = 16;
/// Décalage du trim path, en tours (1 = tout le tracé).
pub const MAX_TRIM_OFFSET: f32 = 100.0;
/// Poignée d'un quart de cercle en Bézier cubique (4/3 · (√2 − 1)).
const KAPPA: f32 = 0.552_284_8;

// ---------------------------------------------------------------------------------------
// Modèle
// ---------------------------------------------------------------------------------------

/// A shape clip (0.6, see `AddShape`): a geometry, filled and/or stroked, drawn in sequence
/// pixels around the clip position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ShapeSource {
    pub geometry: ShapeGeometry,
    /// `null` = not filled.
    #[serde(default)]
    pub fill: Option<ShapePaint>,
    /// `null` = no outline.
    #[serde(default)]
    pub stroke: Option<ShapeStroke>,
    /// Part of the outline drawn (animate `trim_end` from 0 to 1 to "draw" the shape).
    #[serde(default, skip_serializing_if = "TrimPath::is_full")]
    pub trim: TrimPath,
}

/// What the shape looks like. Sizes and radii in sequence pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShapeGeometry {
    /// Rectangle centered on the clip, rounded corners (`corner_radius`, capped at half the
    /// smaller side). Animatable: `shape_size` ({x: width, y: height}), `corner_radius`.
    Rectangle {
        size: Animatable<Vec2>,
        #[serde(default = "zero")]
        corner_radius: Animatable<f32>,
    },
    /// Ellipse inscribed in `size`. Animatable: `shape_size`.
    Ellipse { size: Animatable<Vec2> },
    /// Regular polygon, first corner at the top. `sides`: 3 to 64. Animatable: `shape_radius`.
    Polygon { sides: u32, radius: Animatable<f32> },
    /// Star, first branch at the top. `points`: 3 to 64. Animatable: `shape_radius` (outer),
    /// `inner_radius`.
    Star {
        points: u32,
        radius: Animatable<f32>,
        inner_radius: Animatable<f32>,
    },
    /// Free Bézier path (pen tool, imported SVG). Change it with `SetShapePath`.
    Path { path: Animatable<BezierPath> },
}

fn zero() -> Animatable<f32> {
    Animatable::Static(0.0)
}

/// A color or a gradient. Colors are "#RRGGBB" or "#RRGGBBAA"; gradient points are in
/// sequence pixels from the clip center.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ShapePaint {
    Solid {
        color: String,
    },
    LinearGradient {
        start: Vec2,
        end: Vec2,
        stops: Vec<GradientStop>,
    },
    RadialGradient {
        center: Vec2,
        radius: f32,
        stops: Vec<GradientStop>,
    },
}

/// A gradient color at `offset` (0 = start, 1 = end); 2 to 16 stops, offsets increasing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct GradientStop {
    pub offset: f32,
    pub color: String,
}

/// Outline of a shape. Animatable: `stroke_width`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ShapeStroke {
    pub paint: ShapePaint,
    /// Pixels, 0 to 2000.
    pub width: Animatable<f32>,
    #[serde(default)]
    pub join: LineJoin,
    #[serde(default)]
    pub cap: LineCap,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

/// Trim path: only the part of the outline from `start` to `end` (fractions of its length,
/// 0 to 1) is drawn, shifted by `offset` (turns, 1 = once around). Animatable: `trim_start`,
/// `trim_end`, `trim_offset`. Default: everything drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct TrimPath {
    pub start: Animatable<f32>,
    pub end: Animatable<f32>,
    pub offset: Animatable<f32>,
}

impl Default for TrimPath {
    fn default() -> TrimPath {
        TrimPath {
            start: Animatable::Static(0.0),
            end: Animatable::Static(1.0),
            offset: Animatable::Static(0.0),
        }
    }
}

impl TrimPath {
    pub fn is_full(&self) -> bool {
        *self == TrimPath::default()
    }
}

// ---------------------------------------------------------------------------------------
// Évaluation (ce que le rendu consomme)
// ---------------------------------------------------------------------------------------

/// Une forme à un instant : son tracé, son remplissage, son contour et la part dessinée.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeFrame {
    pub path: BezierPath,
    pub fill: Option<ShapePaint>,
    pub stroke: Option<StrokeFrame>,
    /// Fractions de la longueur, dans [0, 1], `start <= end`.
    pub trim_start: f32,
    pub trim_end: f32,
    /// Tours.
    pub trim_offset: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StrokeFrame {
    pub paint: ShapePaint,
    pub width: f32,
    pub join: LineJoin,
    pub cap: LineCap,
}

/// La forme évaluée à `local` (temps relatif au début du clip).
pub fn shape_at(shape: &ShapeSource, local: Flicks) -> ShapeFrame {
    let start = shape.trim.start.value_at(local).clamp(0.0, 1.0);
    let end = shape.trim.end.value_at(local).clamp(0.0, 1.0);
    ShapeFrame {
        path: geometry_path(&shape.geometry, local),
        fill: shape.fill.clone(),
        stroke: shape.stroke.as_ref().map(|s| StrokeFrame {
            paint: s.paint.clone(),
            width: s.width.value_at(local).max(0.0),
            join: s.join,
            cap: s.cap,
        }),
        trim_start: start.min(end),
        trim_end: end.max(start),
        trim_offset: shape.trim.offset.value_at(local),
    }
}

/// Le tracé d'une géométrie à `local`. Rectangle et ellipse partent du haut et tournent dans
/// le sens horaire (y vers le bas), comme polygone et étoile : un trim path démarre au même
/// endroit pour toutes les formes.
pub fn geometry_path(geometry: &ShapeGeometry, local: Flicks) -> BezierPath {
    match geometry {
        ShapeGeometry::Rectangle {
            size,
            corner_radius,
        } => rectangle(size.value_at(local), corner_radius.value_at(local)),
        ShapeGeometry::Ellipse { size } => ellipse(size.value_at(local)),
        ShapeGeometry::Polygon { sides, radius } => {
            let r = radius.value_at(local).max(0.0);
            regular(*sides, |_| r)
        }
        ShapeGeometry::Star {
            points,
            radius,
            inner_radius,
        } => {
            let (outer, inner) = (
                radius.value_at(local).max(0.0),
                inner_radius.value_at(local).max(0.0),
            );
            regular(points * 2, |i| if i % 2 == 0 { outer } else { inner })
        }
        ShapeGeometry::Path { path } => path.value_at(local),
    }
}

fn point(x: f32, y: f32, in_handle: (f32, f32), out_handle: (f32, f32)) -> BezierPoint {
    BezierPoint {
        position: Vec2 { x, y },
        in_handle: Vec2 {
            x: in_handle.0,
            y: in_handle.1,
        },
        out_handle: Vec2 {
            x: out_handle.0,
            y: out_handle.1,
        },
    }
}

/// Le tracé d'un rectangle à coins arrondis centré sur l'origine (fond d'un groupe, 0.6-G).
pub fn rectangle_path(size: Vec2, corner_radius: f32) -> BezierPath {
    rectangle(size, corner_radius)
}

fn rectangle(size: Vec2, corner_radius: f32) -> BezierPath {
    let (w, h) = (size.x.max(0.0) / 2.0, size.y.max(0.0) / 2.0);
    let r = corner_radius.clamp(0.0, w.min(h));
    let k = r * KAPPA;
    // Huit points (deux par coin), même s'ils se confondent sans arrondi : un rayon animé de 0
    // vers 20 garde le même nombre de points.
    let points = vec![
        point(w - r, -h, (0.0, 0.0), (k, 0.0)),
        point(w, -h + r, (0.0, -k), (0.0, 0.0)),
        point(w, h - r, (0.0, 0.0), (0.0, k)),
        point(w - r, h, (k, 0.0), (0.0, 0.0)),
        point(-w + r, h, (0.0, 0.0), (-k, 0.0)),
        point(-w, h - r, (0.0, k), (0.0, 0.0)),
        point(-w, -h + r, (0.0, 0.0), (0.0, -k)),
        point(-w + r, -h, (-k, 0.0), (0.0, 0.0)),
    ];
    BezierPath {
        points,
        closed: true,
    }
}

fn ellipse(size: Vec2) -> BezierPath {
    let (rx, ry) = (size.x.max(0.0) / 2.0, size.y.max(0.0) / 2.0);
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    BezierPath {
        points: vec![
            point(0.0, -ry, (-kx, 0.0), (kx, 0.0)),
            point(rx, 0.0, (0.0, -ky), (0.0, ky)),
            point(0.0, ry, (kx, 0.0), (-kx, 0.0)),
            point(-rx, 0.0, (0.0, ky), (0.0, -ky)),
        ],
        closed: true,
    }
}

/// `count` coins réguliers, le premier en haut, sens horaire ; `radius(i)` = distance du coin i.
fn regular(count: u32, radius: impl Fn(u32) -> f32) -> BezierPath {
    let step = std::f32::consts::TAU / count as f32;
    let points = (0..count)
        .map(|i| {
            let angle = -std::f32::consts::FRAC_PI_2 + step * i as f32;
            let r = radius(i);
            BezierPoint::corner(r * angle.cos(), r * angle.sin())
        })
        .collect();
    BezierPath {
        points,
        closed: true,
    }
}

// ---------------------------------------------------------------------------------------
// Propriétés animables (`PropPath`)
// ---------------------------------------------------------------------------------------

/// Vrai pour une propriété de forme.
pub fn is_shape_prop(prop: &PropPath) -> bool {
    matches!(
        prop,
        PropPath::ShapeSize
            | PropPath::CornerRadius
            | PropPath::ShapeRadius
            | PropPath::InnerRadius
            | PropPath::ShapePath
            | PropPath::StrokeWidth
            | PropPath::TrimStart
            | PropPath::TrimEnd
            | PropPath::TrimOffset
    )
}

/// L'animation d'une propriété de forme, `None` si la forme ne l'a pas (une ellipse n'a pas de
/// rayon de coin, une forme sans contour pas d'épaisseur).
pub(crate) fn anim_mut<'a>(shape: &'a mut ShapeSource, prop: &PropPath) -> Option<AnimMut<'a>> {
    match (prop, &mut shape.geometry) {
        (PropPath::ShapeSize, ShapeGeometry::Rectangle { size, .. })
        | (PropPath::ShapeSize, ShapeGeometry::Ellipse { size }) => Some(AnimMut::Vec2(size)),
        (PropPath::CornerRadius, ShapeGeometry::Rectangle { corner_radius, .. }) => {
            Some(AnimMut::Number(corner_radius))
        }
        (PropPath::ShapeRadius, ShapeGeometry::Polygon { radius, .. })
        | (PropPath::ShapeRadius, ShapeGeometry::Star { radius, .. }) => {
            Some(AnimMut::Number(radius))
        }
        (PropPath::InnerRadius, ShapeGeometry::Star { inner_radius, .. }) => {
            Some(AnimMut::Number(inner_radius))
        }
        (PropPath::ShapePath, ShapeGeometry::Path { path }) => Some(AnimMut::Path(path)),
        (PropPath::StrokeWidth, _) => shape
            .stroke
            .as_mut()
            .map(|stroke| AnimMut::Number(&mut stroke.width)),
        (PropPath::TrimStart, _) => Some(AnimMut::Number(&mut shape.trim.start)),
        (PropPath::TrimEnd, _) => Some(AnimMut::Number(&mut shape.trim.end)),
        (PropPath::TrimOffset, _) => Some(AnimMut::Number(&mut shape.trim.offset)),
        _ => None,
    }
}

/// Les propriétés animables d'une forme, pour `ClearAnimation` et l'Inspector.
pub fn animatable_props(shape: &ShapeSource) -> Vec<PropPath> {
    let mut props = match &shape.geometry {
        ShapeGeometry::Rectangle { .. } => vec![PropPath::ShapeSize, PropPath::CornerRadius],
        ShapeGeometry::Ellipse { .. } => vec![PropPath::ShapeSize],
        ShapeGeometry::Polygon { .. } => vec![PropPath::ShapeRadius],
        ShapeGeometry::Star { .. } => vec![PropPath::ShapeRadius, PropPath::InnerRadius],
        ShapeGeometry::Path { .. } => vec![PropPath::ShapePath],
    };
    if shape.stroke.is_some() {
        props.push(PropPath::StrokeWidth);
    }
    props.extend([PropPath::TrimStart, PropPath::TrimEnd, PropPath::TrimOffset]);
    props
}

/// La propriété de forme `prop` existe-t-elle sur ce clip ? Message pour l'agent sinon.
pub(crate) fn prop_problem(target: &Clip, prop: &PropPath) -> Option<String> {
    let ClipSource::Shape(shape) = &target.source else {
        return Some(format!("clip {} is not a shape (AddShape)", target.id));
    };
    let mut shape = shape.as_ref().clone();
    if anim_mut(&mut shape, prop).is_none() {
        return Some(format!(
            "this shape has no {} (stroke_width needs a stroke)",
            prop_name(prop)
        ));
    }
    None
}

fn prop_name(prop: &PropPath) -> String {
    serde_json::to_string(prop).unwrap_or_default()
}

/// Bornes d'une valeur numérique de forme.
pub fn number_problem(prop: &PropPath, v: f32) -> Option<String> {
    let (min, max) = match prop {
        PropPath::CornerRadius | PropPath::ShapeRadius | PropPath::InnerRadius => {
            (0.0, MAX_SHAPE_SIZE)
        }
        PropPath::StrokeWidth => (0.0, MAX_STROKE_WIDTH),
        PropPath::TrimStart | PropPath::TrimEnd => (0.0, 1.0),
        PropPath::TrimOffset => (-MAX_TRIM_OFFSET, MAX_TRIM_OFFSET),
        _ => return None,
    };
    (!(v.is_finite() && (min..=max).contains(&v)))
        .then(|| format!("{} must be between {min} and {max}", prop_name(prop)))
}

fn size_problem(v: &Vec2) -> Option<String> {
    let ok = |c: f32| c.is_finite() && (0.0..=MAX_SHAPE_SIZE).contains(&c);
    (!(ok(v.x) && ok(v.y))).then(|| format!("shape_size must be between 0 and {MAX_SHAPE_SIZE}"))
}

/// Bornes d'une valeur `Vec2` de forme (seul `shape_size`).
pub fn vec2_problem(prop: &PropPath, v: Vec2) -> Option<String> {
    match prop {
        PropPath::ShapeSize => size_problem(&v),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------
// Validation d'une forme reçue (invariants)
// ---------------------------------------------------------------------------------------

fn numbers_problem(anim: &Animatable<f32>, prop: PropPath) -> Option<String> {
    if let Some(problem) = keys_problem(anim) {
        return Some(problem.to_owned());
    }
    anim_values(anim)
        .into_iter()
        .find_map(|v| number_problem(&prop, *v))
}

fn color_problem(color: &str) -> Option<String> {
    parse_color(color)
        .is_none()
        .then(|| format!("color \"{color}\" must be \"#RRGGBB\" or \"#RRGGBBAA\""))
}

fn point_ok(v: Vec2) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.x.abs() <= MAX_PATH_COORD && v.y.abs() <= MAX_PATH_COORD
}

pub fn paint_problem(paint: &ShapePaint) -> Option<String> {
    let stops = match paint {
        ShapePaint::Solid { color } => return color_problem(color),
        ShapePaint::LinearGradient { start, end, stops } => {
            if !point_ok(*start) || !point_ok(*end) {
                return Some("gradient points must be finite".into());
            }
            stops
        }
        ShapePaint::RadialGradient {
            center,
            radius,
            stops,
        } => {
            if !point_ok(*center)
                || !(radius.is_finite() && *radius > 0.0 && *radius <= MAX_SHAPE_SIZE)
            {
                return Some(format!(
                    "a radial gradient needs a finite center and a radius in (0, {MAX_SHAPE_SIZE}]"
                ));
            }
            stops
        }
    };
    if !(2..=MAX_GRADIENT_STOPS).contains(&stops.len()) {
        return Some(format!("a gradient needs 2 to {MAX_GRADIENT_STOPS} stops"));
    }
    if stops
        .iter()
        .any(|s| !(s.offset.is_finite() && (0.0..=1.0).contains(&s.offset)))
        || stops.windows(2).any(|pair| pair[0].offset > pair[1].offset)
    {
        return Some("gradient stop offsets must be in [0, 1], increasing".into());
    }
    stops.iter().find_map(|s| color_problem(&s.color))
}

/// Problème d'une forme reçue (projet, Bob, MCP, SVG), `None` si elle est saine.
pub fn shape_problem(shape: &ShapeSource) -> Option<String> {
    let geometry = match &shape.geometry {
        ShapeGeometry::Rectangle {
            size,
            corner_radius,
        } => keys_problem(size)
            .map(str::to_owned)
            .or_else(|| anim_values(size).into_iter().find_map(size_problem))
            .or_else(|| numbers_problem(corner_radius, PropPath::CornerRadius)),
        ShapeGeometry::Ellipse { size } => keys_problem(size)
            .map(str::to_owned)
            .or_else(|| anim_values(size).into_iter().find_map(size_problem)),
        ShapeGeometry::Polygon { sides: n, radius }
        | ShapeGeometry::Star {
            points: n, radius, ..
        } if !(MIN_CORNERS..=MAX_CORNERS).contains(n) => Some(format!(
            "a polygon or a star has {MIN_CORNERS} to {MAX_CORNERS} corners"
        ))
        .or_else(|| numbers_problem(radius, PropPath::ShapeRadius)),
        ShapeGeometry::Polygon { radius, .. } => numbers_problem(radius, PropPath::ShapeRadius),
        ShapeGeometry::Star {
            radius,
            inner_radius,
            ..
        } => numbers_problem(radius, PropPath::ShapeRadius)
            .or_else(|| numbers_problem(inner_radius, PropPath::InnerRadius)),
        ShapeGeometry::Path { path } => animated_path_problem(path),
    };
    geometry
        .or_else(|| shape.fill.as_ref().and_then(paint_problem))
        .or_else(|| {
            let stroke = shape.stroke.as_ref()?;
            paint_problem(&stroke.paint)
                .or_else(|| numbers_problem(&stroke.width, PropPath::StrokeWidth))
        })
        .or_else(|| numbers_problem(&shape.trim.start, PropPath::TrimStart))
        .or_else(|| numbers_problem(&shape.trim.end, PropPath::TrimEnd))
        .or_else(|| numbers_problem(&shape.trim.offset, PropPath::TrimOffset))
        .map(|problem| format!("shape: {problem}"))
}

// ---------------------------------------------------------------------------------------
// Keyframes du clip : décaler, couper
// ---------------------------------------------------------------------------------------

/// Applique les trois opérations à chaque animation de la forme (une seule par type de valeur).
// `&mut dyn FnMut` : une fonction passée en paramètre qu'on peut appeler plusieurs fois et qui
// peut modifier ce qu'elle capture, comme un callback en TS.
fn each_anim(
    shape: &mut ShapeSource,
    number: &mut dyn FnMut(&mut Animatable<f32>),
    vec2: &mut dyn FnMut(&mut Animatable<Vec2>),
    path: &mut dyn FnMut(&mut Animatable<BezierPath>),
) {
    match &mut shape.geometry {
        ShapeGeometry::Rectangle {
            size,
            corner_radius,
        } => {
            vec2(size);
            number(corner_radius);
        }
        ShapeGeometry::Ellipse { size } => vec2(size),
        ShapeGeometry::Polygon { radius, .. } => number(radius),
        ShapeGeometry::Star {
            radius,
            inner_radius,
            ..
        } => {
            number(radius);
            number(inner_radius);
        }
        ShapeGeometry::Path { path: p } => path(p),
    }
    if let Some(stroke) = shape.stroke.as_mut() {
        number(&mut stroke.width);
    }
    number(&mut shape.trim.start);
    number(&mut shape.trim.end);
    number(&mut shape.trim.offset);
}

impl ShapeSource {
    /// Même forme, keyframes décalées de `delta` (début du clip rogné).
    pub fn shifted(&self, delta: Flicks) -> ShapeSource {
        let mut out = self.clone();
        each_anim(
            &mut out,
            &mut |a| *a = a.shifted(delta),
            &mut |a| *a = a.shifted(delta),
            &mut |a| *a = a.shifted(delta),
        );
        out
    }

    /// Les deux moitiés d'une coupe à `offset` : même dessin de part et d'autre.
    pub fn split_at(&self, offset: Flicks) -> (ShapeSource, ShapeSource) {
        fn half<T: Lerp>(a: &Animatable<T>, offset: Flicks, right: bool) -> Animatable<T> {
            let (l, r) = a.split_at(offset);
            if right { r } else { l }
        }
        let (mut left, mut right) = (self.clone(), self.clone());
        for (side, is_right) in [(&mut left, false), (&mut right, true)] {
            each_anim(
                side,
                &mut |a| *a = half(a, offset, is_right),
                &mut |a| *a = half(a, offset, is_right),
                &mut |a| *a = half(a, offset, is_right),
            );
        }
        (left, right)
    }

    /// Premier easing invalide de ses keyframes (invariant de fin de transaction).
    pub(crate) fn easing_problem(&self) -> Option<&'static str> {
        // `Cell` : une case modifiable partagée par les trois fonctions (une seule à la fois
        // aurait le droit de l'emprunter en écriture sinon).
        let found = std::cell::Cell::new(None);
        let mut copy = self.clone();
        each_anim(
            &mut copy,
            &mut |a| found.set(found.get().or(keys_problem(a))),
            &mut |a| found.set(found.get().or(keys_problem(a))),
            &mut |a| found.set(found.get().or(keys_problem(a))),
        );
        found.get()
    }
}

// ---------------------------------------------------------------------------------------
// Commandes
// ---------------------------------------------------------------------------------------

/// Add a shape clip (0.6) on a video track: rectangle, ellipse, polygon, star or free path,
/// with a fill and/or an outline. Example, a red circle of 200 px: `{id: "s1", track: "v2",
/// at: 0, duration: null, shape: {geometry: {kind: "ellipse", size: {type: "static", value:
/// {x: 200, y: 200}}}, fill: {type: "solid", color: "#E5484D"}, stroke: null}, position: null,
/// mode: null}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AddShape {
    /// New clip id, generated by the caller.
    pub id: ClipId,
    /// A video track.
    pub track: TrackId,
    /// Timeline position (snapped to the nearest frame).
    pub at: Flicks,
    /// Default: the project still image duration (5 s).
    pub duration: Option<Flicks>,
    pub shape: ShapeSource,
    /// Offset of the shape center from the frame center, in sequence pixels.
    pub position: Option<Vec2>,
    /// Default `free`: fails if the range is not free.
    pub mode: Option<EditMode>,
}

/// Replace the shape of a shape clip (geometry, fill, outline, trim path), keyframes included
/// as sent. Animate its values with `SetKeyframe` (`shape_size`, `corner_radius`,
/// `shape_radius`, `inner_radius`, `stroke_width`, `trim_start`, `trim_end`, `trim_offset`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetShape {
    pub clip: ClipId,
    pub shape: ShapeSource,
}

/// Set the free path of a `path` shape: constant when `time` is null, else a keyframe at
/// `time` (relative to the clip start). Every keyframe of a path keeps the same number of
/// points and the same closing. `easing`: as `SetKeyframe`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetShapePath {
    pub clip: ClipId,
    pub path: BezierPath,
    pub time: Option<Flicks>,
    pub easing: Option<Easing>,
}

fn checked(shape: &ShapeSource) -> Result<(), CommandError> {
    match shape_problem(shape) {
        Some(problem) => Err(CommandError::out_of_range("shape", problem)),
        None => Ok(()),
    }
}

fn shape_clip(project: &mut Project, id: &ClipId) -> Result<ShapeSource, CommandError> {
    let seq = active_mut(project)?;
    match &clip(seq, id)?.source {
        ClipSource::Shape(shape) => Ok(shape.as_ref().clone()),
        _ => Err(CommandError::WrongClipKind {
            clip: id.clone(),
            expected: "shape".into(),
        }),
    }
}

fn put_shape(project: &mut Project, id: &ClipId, shape: ShapeSource) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    update_clip(seq, id, |clip| {
        clip.source = ClipSource::Shape(Box::new(shape))
    })
}

pub(crate) fn add_shape(project: &mut Project, c: &AddShape) -> Result<(), CommandError> {
    checked(&c.shape)?;
    let place = GraphicPlacement {
        id: &c.id,
        track: &c.track,
        at: c.at,
        duration: c.duration,
        position: c.position,
        mode: c.mode.unwrap_or_default(),
    };
    add_graphic_clip(project, place, ClipSource::Shape(Box::new(c.shape.clone())))
}

pub(crate) fn set_shape(project: &mut Project, c: &SetShape) -> Result<(), CommandError> {
    checked(&c.shape)?;
    shape_clip(project, &c.clip)?;
    put_shape(project, &c.clip, c.shape.clone())
}

pub(crate) fn set_shape_path(project: &mut Project, c: &SetShapePath) -> Result<(), CommandError> {
    if let Some(problem) = path_problem(&c.path) {
        return Err(CommandError::out_of_range("path", problem));
    }
    if let Some(problem) = c.easing.and_then(crate::animation::easing_problem) {
        return Err(CommandError::out_of_range("easing", problem));
    }
    let mut shape = shape_clip(project, &c.clip)?;
    let duration = clip(active_mut(project)?, &c.clip)?.duration;
    let ShapeGeometry::Path { path } = &mut shape.geometry else {
        return Err(CommandError::out_of_range(
            "clip",
            format!(
                "clip {} is not a free path shape (geometry kind \"path\")",
                c.clip
            ),
        ));
    };
    match c.time {
        None => *path = Animatable::Static(c.path.clone()),
        Some(time) => {
            if time < Flicks::ZERO || time > duration {
                return Err(CommandError::out_of_range(
                    "time",
                    "must be between 0 and the clip duration",
                ));
            }
            // Refus explicite : un tracé animé garde le nombre de points de ses autres keyframes.
            if let Animatable::Keyframed(keys) = &*path
                && let Some(other) = keys.iter().find(|k| k.time != time)
                && !same_shape(&other.value, &c.path)
            {
                return Err(CommandError::out_of_range(
                    "path",
                    format!(
                        "the other keyframes of this path have {} points (closed: {}); a \
                         keyframe must keep the same number of points and closing",
                        other.value.points.len(),
                        other.value.closed
                    ),
                ));
            }
            let default = crate::keyframes::default_easing(&PropPath::ShapePath);
            upsert_key(path, time, c.path.clone(), c.easing, default);
        }
    }
    put_shape(project, &c.clip, shape)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(w: f32, h: f32, r: f32) -> ShapeGeometry {
        ShapeGeometry::Rectangle {
            size: Animatable::Static(Vec2 { x: w, y: h }),
            corner_radius: Animatable::Static(r),
        }
    }

    fn shape(geometry: ShapeGeometry) -> ShapeSource {
        ShapeSource {
            geometry,
            fill: Some(ShapePaint::Solid {
                color: "#FFFFFF".into(),
            }),
            stroke: None,
            trim: TrimPath::default(),
        }
    }

    #[test]
    fn every_geometry_becomes_a_closed_path_starting_at_the_top() {
        for geometry in [
            rect(200.0, 100.0, 0.0),
            ShapeGeometry::Ellipse {
                size: Animatable::Static(Vec2 { x: 100.0, y: 100.0 }),
            },
            ShapeGeometry::Polygon {
                sides: 6,
                radius: Animatable::Static(50.0),
            },
            ShapeGeometry::Star {
                points: 5,
                radius: Animatable::Static(50.0),
                inner_radius: Animatable::Static(20.0),
            },
        ] {
            let path = geometry_path(&geometry, Flicks::ZERO);
            assert!(path.closed);
            assert!(path.points[0].position.y < 0.0, "{geometry:?}");
            assert!(path_problem(&path).is_none());
        }
    }

    #[test]
    fn a_star_has_two_points_per_branch() {
        let star = ShapeGeometry::Star {
            points: 5,
            radius: Animatable::Static(50.0),
            inner_radius: Animatable::Static(20.0),
        };
        assert_eq!(geometry_path(&star, Flicks::ZERO).points.len(), 10);
    }

    #[test]
    fn a_corner_radius_is_capped_at_half_the_smaller_side() {
        let path = geometry_path(&rect(100.0, 40.0, 500.0), Flicks::ZERO);
        // Rayon ramené à 20 : le premier point est à 50 − 20 du centre.
        assert_eq!(path.points[0].position.x, 30.0);
    }

    #[test]
    fn a_rectangle_keeps_eight_points_with_or_without_rounded_corners() {
        let sharp = geometry_path(&rect(100.0, 100.0, 0.0), Flicks::ZERO);
        let round = geometry_path(&rect(100.0, 100.0, 20.0), Flicks::ZERO);
        assert!(same_shape(&sharp, &round));
    }

    #[test]
    fn trim_values_are_clamped_and_ordered_for_the_renderer() {
        let mut s = shape(rect(10.0, 10.0, 0.0));
        s.trim.start = Animatable::Static(0.8);
        s.trim.end = Animatable::Static(0.2);
        let frame = shape_at(&s, Flicks::ZERO);
        assert_eq!((frame.trim_start, frame.trim_end), (0.2, 0.8));
    }

    #[test]
    fn invalid_shapes_are_refused() {
        let mut s = shape(ShapeGeometry::Polygon {
            sides: 2,
            radius: Animatable::Static(10.0),
        });
        assert!(shape_problem(&s).is_some());
        s.geometry = rect(f32::NAN, 10.0, 0.0);
        assert!(shape_problem(&s).is_some());
        s.geometry = rect(10.0, 10.0, 0.0);
        s.fill = Some(ShapePaint::Solid {
            color: "red".into(),
        });
        assert!(shape_problem(&s).is_some());
        s.fill = Some(ShapePaint::LinearGradient {
            start: Vec2::ZERO,
            end: Vec2 { x: 10.0, y: 0.0 },
            stops: vec![GradientStop {
                offset: 0.0,
                color: "#000000".into(),
            }],
        });
        assert!(shape_problem(&s).is_some(), "one stop is not a gradient");
        s.fill = None;
        s.trim.end = Animatable::Static(1.5);
        assert!(shape_problem(&s).is_some());
        s.trim.end = Animatable::Static(1.0);
        assert!(shape_problem(&s).is_none());
    }

    #[test]
    fn splitting_a_shape_keeps_its_drawing_on_both_sides() {
        let mut s = shape(rect(10.0, 10.0, 0.0));
        s.trim.end = Animatable::Keyframed(vec![
            crate::model::Keyframe {
                tangents: None,
                time: Flicks::ZERO,
                value: 0.0,
                easing: Easing::Linear,
            },
            crate::model::Keyframe {
                tangents: None,
                time: Flicks::from_seconds(2),
                value: 1.0,
                easing: Easing::Linear,
            },
        ]);
        let (left, right) = s.split_at(Flicks::from_seconds(1));
        assert_eq!(left.trim.end.value_at(Flicks::from_seconds(1)), 0.5);
        assert_eq!(right.trim.end.value_at(Flicks::ZERO), 0.5);
        assert_eq!(right.trim.end.value_at(Flicks::from_seconds(1)), 1.0);
    }
}
