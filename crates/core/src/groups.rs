//! Groupes et autolayout (0.6-G, docs/milestones/0.6-autolayout.md).
//!
//! Un groupe est un CLIP (`ClipSource::Group`) sur une piste vidéo, sans pixels propres sauf son
//! fond. Ses enfants sont les clips dont `ClipProps.parent` est le groupe (la parenté de la 0.5,
//! sans nouveau lien) : le groupe leur donne un repère comme un nul. Avec un `layout`, il les
//! RANGE (ligne, colonne, retour à la ligne, écart, marges, alignement) : le calcul est dans
//! `autolayout.rs`, le seul, utilisé par le lecteur et l'export (`playback`).
//!
//! Ce module tient le modèle, les commandes et la fin de transaction (`normalize` : durée du
//! groupe, enfants d'un groupe supprimé).

use crate::animation::{Lerp, anim_values, keys_problem};
use crate::apply::{
    active_mut, clip, insert_clip, locate, range_is_free, take_clip, track_index, update_clip,
};
use crate::autolayout::{self, CommandMeasure};
use crate::error::CommandError;
use crate::ids::{ClipId, TrackId};
use crate::keyframes::AnimMut;
use crate::model::{
    Animatable, Clip, ClipProps, ClipSource, Easing, Project, PropPath, Sequence, TrackKind, Vec2,
};
use crate::parenting;
use crate::shapes::{ShapePaint, ShapeStroke, paint_problem};
use crate::time::Flicks;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Enfants d'un groupe, au plus (chaque image range tous les enfants de chaque groupe).
pub const MAX_CHILDREN: usize = 256;
/// Groupes imbriqués, au plus (un groupe dans un groupe dans…).
pub const MAX_GROUP_DEPTH: usize = 8;
/// Plus grande taille, marge, écart ou rayon d'un groupe, en pixels.
pub const MAX_LAYOUT_SIZE: f32 = 100_000.0;
/// Plus longue durée du replacement animé, en images.
pub const MAX_REFLOW_FRAMES: u32 = 600;

// ---------------------------------------------------------------------------------------
// Modèle
// ---------------------------------------------------------------------------------------

/// A group clip (0.6, see `AddGroup`; fields next to `type`): draws only its background. Its
/// children are the clips whose `parent` is the group; they move with it like with a null.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct GroupSource {
    /// Auto layout: the group places its children itself. `null` = plain group (children keep
    /// their own positions).
    #[serde(default)]
    pub layout: Option<AutoLayout>,
    /// Drawn behind the children, the size of the group box (needs a layout).
    #[serde(default)]
    pub background: Option<GroupBackground>,
    /// `content` (default): the group spans its children, updated after every change.
    /// `manual`: its own span (set when trimmed); children outside it are hidden.
    #[serde(default, skip_serializing_if = "GroupTiming::is_content")]
    pub timing: GroupTiming,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum GroupTiming {
    #[default]
    Content,
    Manual,
}

impl GroupTiming {
    pub fn is_content(&self) -> bool {
        *self == GroupTiming::Content
    }
}

/// How a group lays out its children (like Figma's auto layout). Sizes in sequence pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AutoLayout {
    pub direction: LayoutDirection,
    /// Wrap to a new line when the group width (row) or height (column) is fixed.
    #[serde(default)]
    pub wrap: bool,
    /// Space between children. Animatable: `layout_gap`.
    #[serde(default = "zero")]
    pub gap: Animatable<f32>,
    /// `true` = space spread evenly (fixed size only); `gap` is then ignored.
    #[serde(default)]
    pub auto_gap: bool,
    /// Space between wrapped lines.
    #[serde(default)]
    pub cross_gap: f32,
    #[serde(default)]
    pub padding: Padding,
    /// Along the direction: start, center, end.
    #[serde(default)]
    pub align_main: LayoutAlign,
    /// Across the direction.
    #[serde(default = "center")]
    pub align_cross: LayoutAlign,
    #[serde(default)]
    pub width: Sizing,
    #[serde(default)]
    pub height: Sizing,
    /// What a child that is not on screen does: `reserve` its place (default) or `collapse`.
    #[serde(default)]
    pub presence: Presence,
    /// Children slide to their new place when the set of children shown changes.
    #[serde(default)]
    pub reflow: Reflow,
    /// Stacking: `true` = the first child of the layout is drawn on top of the others;
    /// `false` (default) = the track order decides.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub first_on_top: bool,
    /// Clip the children to the group box (axis-aligned children; corners stay square).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clip: bool,
}

impl Default for AutoLayout {
    fn default() -> Self {
        AutoLayout {
            direction: LayoutDirection::Row,
            wrap: false,
            gap: zero(),
            auto_gap: false,
            cross_gap: 0.0,
            padding: Padding::default(),
            align_main: LayoutAlign::Start,
            align_cross: LayoutAlign::Center,
            width: Sizing::default(),
            height: Sizing::default(),
            presence: Presence::Reserve,
            reflow: Reflow::default(),
            first_on_top: false,
            clip: false,
        }
    }
}

fn zero() -> Animatable<f32> {
    Animatable::Static(0.0)
}

fn center() -> LayoutAlign {
    LayoutAlign::Center
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum LayoutDirection {
    #[default]
    Row,
    Column,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum LayoutAlign {
    #[default]
    Start,
    Center,
    End,
    /// Across a row: text baselines lined up (other children: their bottom edge).
    Baseline,
}

/// Space inside the group edges, pixels. Animatable: `{layout_padding: {side: "top"}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Padding {
    pub top: Animatable<f32>,
    pub right: Animatable<f32>,
    pub bottom: Animatable<f32>,
    pub left: Animatable<f32>,
}

impl Default for Padding {
    fn default() -> Self {
        Padding {
            top: zero(),
            right: zero(),
            bottom: zero(),
            left: zero(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum PaddingSide {
    Top,
    Right,
    Bottom,
    Left,
}

/// Width or height rule: `fixed` (`value` px), `hug` (fit the content) or `fill` (take the
/// space left in the parent group). `min` / `max` bound the result.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Sizing {
    pub mode: SizeMode,
    #[serde(default)]
    pub value: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
}

impl Default for Sizing {
    fn default() -> Self {
        Sizing {
            mode: SizeMode::Hug,
            value: 0.0,
            min: None,
            max: None,
        }
    }
}

impl Sizing {
    /// Borne une taille par `min` et `max`.
    pub fn bounded(&self, v: f32) -> f32 {
        let v = self.min.map_or(v, |m| v.max(m));
        self.max.map_or(v, |m| v.min(m))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum SizeMode {
    Fixed,
    #[default]
    Hug,
    Fill,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    /// Every child keeps its place for the whole group: the layout never moves.
    #[default]
    Reserve,
    /// A child that is not on screen takes no room; the others close up.
    Collapse,
}

/// Slide of the children to their new place (collapse mode): `frames` long, `easing` curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Reflow {
    pub frames: u32,
    pub easing: Easing,
}

impl Default for Reflow {
    fn default() -> Self {
        Reflow {
            frames: 12,
            easing: Easing::EaseInOut,
        }
    }
}

/// Background of a group: a rounded rectangle the size of the group box (the shape paints).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct GroupBackground {
    #[serde(default)]
    pub fill: Option<ShapePaint>,
    #[serde(default)]
    pub stroke: Option<ShapeStroke>,
    /// Pixels. Animatable: `group_corner_radius`.
    #[serde(default = "zero")]
    pub corner_radius: Animatable<f32>,
}

/// A child of an auto layout group (0.6, `ClipProps.layout_item`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct LayoutItem {
    /// Place in the row or column (smallest first). See `ReorderLayoutItem`.
    #[serde(default)]
    pub order: u32,
    #[serde(default)]
    pub width: Sizing,
    #[serde(default)]
    pub height: Sizing,
    /// Ignores the layout: keeps its own position in the group.
    #[serde(default)]
    pub absolute: bool,
}

impl Default for LayoutItem {
    fn default() -> Self {
        LayoutItem {
            order: u32::MAX,
            width: Sizing::default(),
            height: Sizing::default(),
            absolute: false,
        }
    }
}

/// Measured size of a text clip, in sequence pixels (filled by the app).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ClipSize {
    pub clip: ClipId,
    pub width: f32,
    pub height: f32,
    /// First line baseline, from the middle of the measured block (pixels at scale 1, down).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<f32>,
}

// ---------------------------------------------------------------------------------------
// Commandes
// ---------------------------------------------------------------------------------------

/// Group clips (0.6) under a new group clip on `track` (free over their span). Nothing moves.
/// `layout` null = plain group; `guess` true = direction, order, gap from their places.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct AddGroup {
    /// New clip id, generated by the caller.
    pub id: ClipId,
    /// A video track, free over the span of the clips.
    pub track: TrackId,
    /// Video clips sharing the same parent (or none), in layout order.
    pub clips: Vec<ClipId>,
    pub layout: Option<AutoLayout>,
    /// Guess direction, order, gap and cross alignment from where the clips are.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guess: bool,
    /// Measured text sizes, filled by the app: leave empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_sizes: Vec<ClipSize>,
}

/// Turn the auto layout of a group on (layout), change it, or off (null).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetAutoLayout {
    pub group: ClipId,
    pub layout: Option<AutoLayout>,
}

/// Set (or remove: null) the background of a group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetGroupBackground {
    pub group: ClipId,
    pub background: Option<GroupBackground>,
}

/// Size rules of a child in its auto layout group (null = defaults: hug, in the layout).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetLayoutItem {
    pub clip: ClipId,
    pub item: Option<LayoutItem>,
}

/// Move a child of a group to place `index` (0 = first) of the layout order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ReorderLayoutItem {
    pub clip: ClipId,
    pub index: u32,
}

/// Remove a group, keeping its children. `keep_look` (default): they stay where they are seen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Ungroup {
    pub group: ClipId,
    #[serde(default = "yes")]
    pub keep_look: bool,
    /// Measured text sizes, filled by the app: leave empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_sizes: Vec<ClipSize>,
}

fn yes() -> bool {
    true
}

// ---------------------------------------------------------------------------------------
// Lecture
// ---------------------------------------------------------------------------------------

/// La source de groupe d'un clip, `None` pour un autre clip.
pub fn group_of(clip: &Clip) -> Option<&GroupSource> {
    match &clip.source {
        ClipSource::Group(group) => Some(group),
        _ => None,
    }
}

/// Le réglage d'enfant d'un clip (par défaut s'il n'en a pas).
pub fn item_of(clip: &Clip) -> LayoutItem {
    clip.props
        .layout_item
        .as_deref()
        .copied()
        .unwrap_or_default()
}

/// Les enfants directs d'un groupe dans une séquence (toutes pistes vidéo).
pub fn children_of<'a>(sequence: &'a Sequence, group: &ClipId) -> Vec<&'a Clip> {
    sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.props.parent.as_ref() == Some(group))
        .collect()
}

/// Enfants triés dans l'ordre de la mise en page : `order`, puis piste, début, id (stable).
pub fn sorted_children<'a>(sequence: &'a Sequence, group: &ClipId) -> Vec<&'a Clip> {
    let mut children: Vec<(usize, &Clip)> = sequence
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.kind == TrackKind::Video)
        .flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c)))
        .filter(|(_, c)| c.props.parent.as_ref() == Some(group))
        .collect();
    children.sort_by(|(ta, a), (tb, b)| {
        (item_of(a).order, ta, a.timeline_start, &a.id).cmp(&(
            item_of(b).order,
            tb,
            b.timeline_start,
            &b.id,
        ))
    });
    children.into_iter().map(|(_, c)| c).collect()
}

// ---------------------------------------------------------------------------------------
// Propriétés animables : écart, marges, rayon du fond
// ---------------------------------------------------------------------------------------

pub fn is_group_prop(prop: &PropPath) -> bool {
    matches!(
        prop,
        PropPath::LayoutGap | PropPath::LayoutPadding { .. } | PropPath::GroupCornerRadius
    )
}

pub(crate) fn anim_mut<'a>(group: &'a mut GroupSource, prop: &PropPath) -> Option<AnimMut<'a>> {
    match prop {
        PropPath::LayoutGap => Some(AnimMut::Number(&mut group.layout.as_mut()?.gap)),
        PropPath::LayoutPadding { side } => {
            let p = &mut group.layout.as_mut()?.padding;
            Some(AnimMut::Number(match side {
                PaddingSide::Top => &mut p.top,
                PaddingSide::Right => &mut p.right,
                PaddingSide::Bottom => &mut p.bottom,
                PaddingSide::Left => &mut p.left,
            }))
        }
        PropPath::GroupCornerRadius => Some(AnimMut::Number(
            &mut group.background.as_mut()?.corner_radius,
        )),
        _ => None,
    }
}

/// Les propriétés animables d'un groupe (Inspector, `ClearAnimation`).
pub fn animatable_props(group: &GroupSource) -> Vec<PropPath> {
    let mut props = Vec::new();
    if group.layout.is_some() {
        props.push(PropPath::LayoutGap);
        for side in [
            PaddingSide::Top,
            PaddingSide::Right,
            PaddingSide::Bottom,
            PaddingSide::Left,
        ] {
            props.push(PropPath::LayoutPadding { side });
        }
    }
    if group.background.is_some() {
        props.push(PropPath::GroupCornerRadius);
    }
    props
}

/// La propriété de groupe existe-t-elle sur ce clip ? Message pour l'agent sinon.
pub(crate) fn prop_problem(target: &Clip, prop: &PropPath) -> Option<String> {
    let Some(group) = group_of(target) else {
        return Some(format!("clip {} is not a group (AddGroup)", target.id));
    };
    let mut copy = group.clone();
    anim_mut(&mut copy, prop).is_none().then(|| {
        "the group has no layout (SetAutoLayout) or no background (SetGroupBackground)".to_owned()
    })
}

/// Bornes d'une valeur de groupe : de 0 à `MAX_LAYOUT_SIZE` pixels.
pub fn number_problem(v: f32) -> Option<String> {
    (!(v.is_finite() && (0.0..=MAX_LAYOUT_SIZE).contains(&v)))
        .then(|| format!("gap, padding and radius must be between 0 and {MAX_LAYOUT_SIZE}"))
}

/// Applique `f` à chaque animation du groupe (décaler, couper, vérifier).
fn each_anim(group: &mut GroupSource, f: &mut dyn FnMut(&mut Animatable<f32>)) {
    if let Some(layout) = group.layout.as_mut() {
        f(&mut layout.gap);
        let p = &mut layout.padding;
        for anim in [&mut p.top, &mut p.right, &mut p.bottom, &mut p.left] {
            f(anim);
        }
    }
    if let Some(background) = group.background.as_mut() {
        f(&mut background.corner_radius);
    }
}

impl GroupSource {
    /// Même groupe, keyframes décalées de `delta` (début du clip rogné).
    pub fn shifted(&self, delta: Flicks) -> GroupSource {
        let mut out = self.clone();
        each_anim(&mut out, &mut |a| *a = a.shifted(delta));
        out
    }

    /// Les deux moitiés d'une coupe à `offset`.
    pub fn split_at(&self, offset: Flicks) -> (GroupSource, GroupSource) {
        fn half<T: Lerp>(a: &Animatable<T>, offset: Flicks, right: bool) -> Animatable<T> {
            let (l, r) = a.split_at(offset);
            if right { r } else { l }
        }
        let (mut left, mut right) = (self.clone(), self.clone());
        each_anim(&mut left, &mut |a| *a = half(a, offset, false));
        each_anim(&mut right, &mut |a| *a = half(a, offset, true));
        (left, right)
    }

    /// Premier easing invalide (invariant de fin de transaction).
    pub(crate) fn easing_problem(&self) -> Option<&'static str> {
        let mut found = None;
        let mut copy = self.clone();
        each_anim(&mut copy, &mut |a| found = found.or(keys_problem(a)));
        found
    }
}

// ---------------------------------------------------------------------------------------
// Validation (commandes et projet reçu)
// ---------------------------------------------------------------------------------------

fn sizing_problem(s: &Sizing) -> Option<String> {
    let ok = |v: f32| v.is_finite() && (0.0..=MAX_LAYOUT_SIZE).contains(&v);
    if !ok(s.value) || !s.min.is_none_or(ok) || !s.max.is_none_or(ok) {
        return Some(format!("sizes must be between 0 and {MAX_LAYOUT_SIZE}"));
    }
    if let (Some(min), Some(max)) = (s.min, s.max)
        && min > max
    {
        return Some("min must not exceed max".into());
    }
    None
}

fn numbers_problem(anim: &Animatable<f32>) -> Option<String> {
    keys_problem(anim).map(str::to_owned).or_else(|| {
        anim_values(anim)
            .into_iter()
            .find_map(|v| number_problem(*v))
    })
}

pub fn layout_problem(layout: &AutoLayout) -> Option<String> {
    let p = &layout.padding;
    numbers_problem(&layout.gap)
        .or_else(|| number_problem(layout.cross_gap))
        .or_else(|| {
            [&p.top, &p.right, &p.bottom, &p.left]
                .into_iter()
                .find_map(numbers_problem)
        })
        .or_else(|| sizing_problem(&layout.width))
        .or_else(|| sizing_problem(&layout.height))
        .or_else(|| {
            (layout.reflow.frames > MAX_REFLOW_FRAMES)
                .then(|| format!("reflow lasts at most {MAX_REFLOW_FRAMES} frames"))
        })
        .or_else(|| crate::animation::easing_problem(layout.reflow.easing).map(str::to_owned))
}

pub fn background_problem(background: &GroupBackground) -> Option<String> {
    background
        .fill
        .as_ref()
        .and_then(paint_problem)
        .or_else(|| {
            let stroke = background.stroke.as_ref()?;
            paint_problem(&stroke.paint).or_else(|| {
                anim_values(&stroke.width)
                    .into_iter()
                    .find_map(|w| crate::shapes::number_problem(&PropPath::StrokeWidth, *w))
            })
        })
        .or_else(|| numbers_problem(&background.corner_radius))
}

pub fn group_problem(group: &GroupSource) -> Option<String> {
    group
        .layout
        .as_ref()
        .and_then(layout_problem)
        .or_else(|| group.background.as_ref().and_then(background_problem))
        .map(|problem| format!("group: {problem}"))
}

pub fn item_problem(item: &LayoutItem) -> Option<String> {
    sizing_problem(&item.width).or_else(|| sizing_problem(&item.height))
}

/// Règles des groupes pour une séquence (invariants) : nombre d'enfants, profondeur, valeurs.
pub(crate) fn sequence_problem(sequence: &Sequence) -> Option<String> {
    for track in sequence.tracks.iter() {
        for clip in track.clips.iter() {
            if let Some(item) = &clip.props.layout_item
                && let Some(problem) = item_problem(item)
            {
                return Some(format!("clip {}: layout item: {problem}", clip.id));
            }
            let Some(group) = group_of(clip) else {
                continue;
            };
            if track.kind != TrackKind::Video {
                return Some(format!("group {} is not on a video track", clip.id));
            }
            if let Some(problem) = group_problem(group) {
                return Some(format!("clip {}: {problem}", clip.id));
            }
            if children_of(sequence, &clip.id).len() > MAX_CHILDREN {
                return Some(format!(
                    "group {} has more than {MAX_CHILDREN} children",
                    clip.id
                ));
            }
            if group_depth(sequence, clip) > MAX_GROUP_DEPTH {
                return Some(format!(
                    "group {} is nested more than {MAX_GROUP_DEPTH} levels deep",
                    clip.id
                ));
            }
        }
    }
    None
}

/// Nombre de groupes dans la chaîne des parents d'un clip, lui compris.
fn group_depth(sequence: &Sequence, clip: &Clip) -> usize {
    let mut depth = usize::from(group_of(clip).is_some());
    let mut next = clip.props.parent.clone();
    for _ in 0..parenting::MAX_DEPTH {
        let Some(id) = next else { break };
        let Some(parent) = parenting::find_clip(sequence, &id) else {
            break;
        };
        depth += usize::from(group_of(parent).is_some());
        next = parent.props.parent.clone();
    }
    depth
}

fn checked(problem: Option<String>, field: &str) -> Result<(), CommandError> {
    match problem {
        Some(problem) => Err(CommandError::out_of_range(field, problem)),
        None => Ok(()),
    }
}

fn group_clip(seq: &Sequence, id: &ClipId) -> Result<GroupSource, CommandError> {
    match &clip(seq, id)?.source {
        ClipSource::Group(group) => Ok(group.as_ref().clone()),
        _ => Err(CommandError::WrongClipKind {
            clip: id.clone(),
            expected: "group".into(),
        }),
    }
}

fn put_group(seq: &mut Sequence, id: &ClipId, group: GroupSource) -> Result<(), CommandError> {
    update_clip(seq, id, |clip| {
        clip.source = ClipSource::Group(Box::new(group))
    })
}

// ---------------------------------------------------------------------------------------
// Grouper
// ---------------------------------------------------------------------------------------

/// Les enfants potentiels : pistes vidéo, ni caméra ni calque d'effets, même parent.
fn checked_children(seq: &Sequence, ids: &[ClipId]) -> Result<Vec<Clip>, CommandError> {
    if ids.is_empty() {
        return Err(CommandError::out_of_range("clips", "at least one clip"));
    }
    if ids.len() > MAX_CHILDREN {
        return Err(CommandError::out_of_range(
            "clips",
            format!("at most {MAX_CHILDREN} clips"),
        ));
    }
    let mut out: Vec<Clip> = Vec::new();
    for id in ids {
        if out.iter().any(|c| &c.id == id) {
            return Err(CommandError::out_of_range(
                "clips",
                format!("clip {id} is listed twice"),
            ));
        }
        let (t, _) = locate(seq, id)?;
        let found = clip(seq, id)?;
        if seq.tracks[t].kind != TrackKind::Video
            || matches!(found.source, ClipSource::Camera | ClipSource::Adjustment)
        {
            return Err(CommandError::WrongClipKind {
                clip: id.clone(),
                expected: "a clip on a video track (not a camera nor an effect layer)".into(),
            });
        }
        if let Some(first) = out.first()
            && first.props.parent != found.props.parent
        {
            return Err(CommandError::out_of_range(
                "clips",
                "the clips must share the same parent (or have none)",
            ));
        }
        out.push(found.clone());
    }
    Ok(out)
}

/// Une boîte d'enfant dans le repère de leur parent commun (au début du groupe).
#[derive(Debug, Clone, Copy)]
struct Placed {
    center: Vec2,
    size: Vec2,
}

impl Placed {
    fn min(&self, row: bool) -> f32 {
        if row {
            self.center.x - self.size.x / 2.0
        } else {
            self.center.y - self.size.y / 2.0
        }
    }

    fn max(&self, row: bool) -> f32 {
        if row {
            self.center.x + self.size.x / 2.0
        } else {
            self.center.y + self.size.y / 2.0
        }
    }
}

/// Devine la direction, l'ordre, l'écart et l'alignement transversal pour que la mise en page
/// retrouve les places actuelles (comme Figma au moment de grouper).
fn guess_layout(base: &AutoLayout, boxes: &[(ClipId, Placed)]) -> (AutoLayout, Vec<ClipId>) {
    let spread = |f: &dyn Fn(&Placed) -> f32| {
        let values: Vec<f32> = boxes.iter().map(|(_, b)| f(b)).collect();
        let lo = values.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        hi - lo
    };
    let row = spread(&|b| b.center.x) >= spread(&|b| b.center.y);
    let mut sorted: Vec<(ClipId, Placed)> = boxes.to_vec();
    sorted.sort_by(|(ia, a), (ib, b)| {
        let (ka, kb) = if row {
            (a.center.x, b.center.x)
        } else {
            (a.center.y, b.center.y)
        };
        ka.total_cmp(&kb).then_with(|| ia.cmp(ib))
    });
    let gaps: Vec<f32> = sorted
        .windows(2)
        .map(|w| w[1].1.min(row) - w[0].1.max(row))
        .collect();
    let gap = if gaps.is_empty() {
        0.0
    } else {
        (gaps.iter().sum::<f32>() / gaps.len() as f32)
            .round()
            .max(0.0)
    };
    // Alignement transversal : bords de début, centres ou bords de fin alignés (à 1 px près).
    let cross = |b: &Placed, k: f32| {
        let (c, s) = if row {
            (b.center.y, b.size.y)
        } else {
            (b.center.x, b.size.x)
        };
        c + k * s / 2.0
    };
    let aligned = |k: f32| spread(&|b| cross(b, k)) <= 1.0;
    let align_cross = if aligned(-1.0) && !aligned(0.0) {
        LayoutAlign::Start
    } else if aligned(1.0) && !aligned(0.0) {
        LayoutAlign::End
    } else {
        LayoutAlign::Center
    };
    let layout = AutoLayout {
        direction: if row {
            LayoutDirection::Row
        } else {
            LayoutDirection::Column
        },
        gap: Animatable::Static(gap),
        auto_gap: false,
        align_cross,
        ..base.clone()
    };
    (layout, sorted.into_iter().map(|(id, _)| id).collect())
}

pub(crate) fn add_group(project: &mut Project, c: &AddGroup) -> Result<(), CommandError> {
    if let Some(layout) = &c.layout {
        checked(layout_problem(layout), "layout")?;
    }
    let mut measure = CommandMeasure::new(project, &c.text_sizes);
    let seq = active_mut(project)?;
    let track = track_index(seq, &c.track)?;
    if seq.tracks[track].kind != TrackKind::Video {
        return Err(CommandError::WrongTrackKind {
            track: c.track.clone(),
        });
    }
    let children = checked_children(seq, &c.clips)?;
    let start = children
        .iter()
        .map(|k| k.timeline_start)
        .min()
        .unwrap_or_default();
    let end = children.iter().map(Clip::end).max().unwrap_or_default();
    if !range_is_free(&seq.tracks[track], start, end) {
        return Err(CommandError::out_of_range(
            "track",
            "the track is not free over the span of the clips",
        ));
    }
    // Boîtes des enfants au début du groupe, dans le repère de leur parent commun.
    let boxes: Vec<(ClipId, Placed)> = children
        .iter()
        .map(|child| {
            let local = rest_local(child);
            let m =
                autolayout::measure_clip(seq, child, child.timeline_start + local, &mut measure);
            let position = child.props.transform.position.value_at(local);
            let center = Vec2 {
                x: position.x + m.center.x,
                y: position.y + m.center.y,
            };
            (
                child.id.clone(),
                Placed {
                    center,
                    size: m.size,
                },
            )
        })
        .collect();
    let lo = |f: &dyn Fn(&Placed) -> f32| {
        boxes
            .iter()
            .map(|(_, b)| f(b))
            .fold(f32::INFINITY, f32::min)
    };
    let hi = |f: &dyn Fn(&Placed) -> f32| {
        boxes
            .iter()
            .map(|(_, b)| f(b))
            .fold(f32::NEG_INFINITY, f32::max)
    };
    let bbox_center = Vec2 {
        x: (lo(&|b| b.min(true)) + hi(&|b| b.max(true))) / 2.0,
        y: (lo(&|b| b.min(false)) + hi(&|b| b.max(false))) / 2.0,
    };
    let (layout, order) = match (&c.layout, c.guess) {
        (Some(base), true) => {
            let (layout, order) = guess_layout(base, &boxes);
            (Some(layout), order)
        }
        (layout, _) => (layout.clone(), c.clips.clone()),
    };
    let parent = children[0].props.parent.clone();
    let mut group_props = ClipProps::default();
    group_props.transform.position = Animatable::Static(bbox_center);
    group_props.parent = parent;
    let group = Clip {
        id: c.id.clone(),
        source: ClipSource::Group(Box::new(GroupSource {
            layout: layout.clone(),
            background: None,
            timing: GroupTiming::Content,
        })),
        link: None,
        timeline_start: start,
        source_in: Flicks::ZERO,
        duration: end - start,
        enabled: true,
        audio_stream: 0,
        props: group_props,
    };
    insert_clip(seq, track, group);
    // Rattacher les enfants : ordre de la mise en page, position relative au groupe.
    for (index, id) in order.iter().enumerate() {
        update_clip(seq, id, |clip| {
            clip.props.parent = Some(c.id.clone());
            if layout.is_some() {
                let mut item = clip
                    .props
                    .layout_item
                    .as_deref()
                    .copied()
                    .unwrap_or_default();
                item.order = index as u32;
                clip.props.layout_item = Some(Box::new(item));
            }
        })?;
    }
    // Positions relatives au groupe. Rangé : la mise en page donne la place (comme Figma, la
    // position fixe devient 0, une animation de position reste un décalage) ; la direction,
    // l'écart et l'alignement devinés font que rien ne bouge. Sans mise en page : chaque enfant
    // garde exactement son image.
    for child in &children {
        let shift = if layout.is_some() {
            let local = rest_local(child);
            child.props.transform.position.value_at(local)
        } else {
            bbox_center
        };
        update_clip(seq, &child.id, |clip| {
            clip.props.transform.position = clip.props.transform.position.mapped(|p| Vec2 {
                x: p.x - shift.x,
                y: p.y - shift.y,
            });
        })?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Régler
// ---------------------------------------------------------------------------------------

pub(crate) fn set_auto_layout(
    project: &mut Project,
    c: &SetAutoLayout,
) -> Result<(), CommandError> {
    if let Some(layout) = &c.layout {
        checked(layout_problem(layout), "layout")?;
    }
    let seq = active_mut(project)?;
    let mut group = group_clip(seq, &c.group)?;
    group.layout = c.layout.clone();
    put_group(seq, &c.group, group)
}

pub(crate) fn set_group_background(
    project: &mut Project,
    c: &SetGroupBackground,
) -> Result<(), CommandError> {
    if let Some(background) = &c.background {
        checked(background_problem(background), "background")?;
    }
    let seq = active_mut(project)?;
    let mut group = group_clip(seq, &c.group)?;
    group.background = c.background.clone();
    put_group(seq, &c.group, group)
}

/// Le groupe parent d'un clip, ou une erreur claire.
fn parent_group(seq: &Sequence, id: &ClipId) -> Result<ClipId, CommandError> {
    let child = clip(seq, id)?;
    match &child.props.parent {
        Some(parent) if group_of(clip(seq, parent)?).is_some() => Ok(parent.clone()),
        _ => Err(CommandError::out_of_range(
            "clip",
            format!("clip {id} is not in a group"),
        )),
    }
}

pub(crate) fn set_layout_item(
    project: &mut Project,
    c: &SetLayoutItem,
) -> Result<(), CommandError> {
    if let Some(item) = &c.item {
        checked(item_problem(item), "item")?;
    }
    let seq = active_mut(project)?;
    parent_group(seq, &c.clip)?;
    update_clip(seq, &c.clip, |clip| {
        // L'ordre reste celui du clip : il ne se règle que par `ReorderLayoutItem`.
        let order = item_of(clip).order;
        clip.props.layout_item = c.item.map(|item| Box::new(LayoutItem { order, ..item }));
    })
}

pub(crate) fn reorder_layout_item(
    project: &mut Project,
    c: &ReorderLayoutItem,
) -> Result<(), CommandError> {
    let seq = active_mut(project)?;
    let group = parent_group(seq, &c.clip)?;
    let mut ids: Vec<ClipId> = sorted_children(seq, &group)
        .into_iter()
        .map(|k| k.id.clone())
        .collect();
    ids.retain(|id| id != &c.clip);
    let index = (c.index as usize).min(ids.len());
    ids.insert(index, c.clip.clone());
    for (order, id) in ids.iter().enumerate() {
        update_clip(seq, id, |clip| {
            let item = LayoutItem {
                order: order as u32,
                ..item_of(clip)
            };
            clip.props.layout_item = Some(Box::new(item));
        })?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Dégrouper
// ---------------------------------------------------------------------------------------

/// Écrit dans la position de chaque enfant la place que lui donne la mise en page (au début de
/// sa présence dans le groupe) : l'enfant garde son image sans la mise en page.
fn bake_slots(
    seq: &mut Sequence,
    group: &Clip,
    measure: &mut CommandMeasure,
) -> Result<(), CommandError> {
    if group_of(group).and_then(|g| g.layout.as_ref()).is_none() {
        return Ok(());
    }
    let snapshot = seq.clone();
    for child in children_of(&snapshot, &group.id) {
        let at = rest_time(child, group);
        let slots = autolayout::slots_at(&snapshot, group, at, measure);
        let Some(slot) = slots.iter().find(|s| s.clip == child.id) else {
            continue;
        };
        let offset = slot.offset;
        update_clip(seq, &child.id, |clip| {
            clip.props.transform.position = clip.props.transform.position.mapped(|p| Vec2 {
                x: p.x + offset.x,
                y: p.y + offset.y,
            });
            clip.props.layout_item = None;
        })?;
    }
    Ok(())
}

pub(crate) fn ungroup(project: &mut Project, c: &Ungroup) -> Result<(), CommandError> {
    let mut measure = CommandMeasure::new(project, &c.text_sizes);
    let snapshot_project = project.clone();
    let seq = active_mut(project)?;
    group_clip(seq, &c.group)?;
    let group = clip(seq, &c.group)?.clone();
    if c.keep_look {
        bake_slots(seq, &group, &mut measure)?;
    }
    let before = seq.clone();
    for child in children_of(&before, &group.id) {
        let mut moved = child.clone();
        if c.keep_look {
            parenting::detach_one(&snapshot_project, &before, &mut moved, &group);
        }
        moved.props.parent = group.props.parent.clone();
        moved.props.layout_item = None;
        let id = moved.id.clone();
        update_clip(seq, &id, |clip| *clip = moved)?;
    }
    take_clip(seq, &group.id)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Fin de transaction
// ---------------------------------------------------------------------------------------

/// Fin de transaction :
/// - enfants d'un groupe RANGÉ qui a disparu : leur place est écrite dans leur position avant
///   que `parenting::normalize` ne les détache (ils gardent leur image) ;
/// - durée d'un groupe `content` : l'union de celles de ses enfants, si sa piste a la place.
pub(crate) fn normalize(before: &Project, after: &mut Project) {
    keep_orphans_in_place(before, after);
    fit_spans(after);
}

fn keep_orphans_in_place(before: &Project, after: &mut Project) {
    let mut lost: Vec<(usize, Clip)> = Vec::new();
    for (index, seq) in after.sequences.iter().enumerate() {
        for clip in seq.tracks.iter().flat_map(|t| t.clips.iter()) {
            if let Some(parent) = &clip.props.parent
                && parenting::find_clip(seq, parent).is_none()
            {
                lost.push((index, clip.clone()));
            }
        }
    }
    if lost.is_empty() {
        return;
    }
    let mut measure = CommandMeasure::new(before, &[]);
    for (index, child) in lost {
        let seq_id = after.sequences[index].id.clone();
        let Some(old) = before.sequences.iter().find(|s| s.id == seq_id) else {
            continue;
        };
        let Some(parent) = child.props.parent.as_ref() else {
            continue;
        };
        let Some(group) = parenting::find_clip(old, parent) else {
            continue;
        };
        if group_of(group).and_then(|g| g.layout.as_ref()).is_none() {
            continue;
        }
        let at = rest_time(&child, group);
        let slots = autolayout::slots_at(old, group, at, &mut measure);
        let Some(slot) = slots.iter().find(|s| s.clip == child.id) else {
            continue;
        };
        let offset = slot.offset;
        let _ = update_clip(&mut after.sequences[index], &child.id, |clip| {
            clip.props.transform.position = clip.props.transform.position.mapped(|p| Vec2 {
                x: p.x + offset.x,
                y: p.y + offset.y,
            });
            clip.props.layout_item = None;
        });
    }
}

fn fit_spans(after: &mut Project) {
    // Lecture seule d'abord (`iter_mut` sur un `imbl::Vector` copierait tout).
    let mut changes: Vec<(usize, ClipId, Flicks, Flicks)> = Vec::new();
    for (index, seq) in after.sequences.iter().enumerate() {
        for track in seq.tracks.iter() {
            for clip in track.clips.iter() {
                let Some(group) = group_of(clip) else {
                    continue;
                };
                if group.timing != GroupTiming::Content {
                    continue;
                }
                let children = children_of(seq, &clip.id);
                let (Some(start), Some(end)) = (
                    children.iter().map(|k| k.timeline_start).min(),
                    children.iter().map(|k| k.end()).max(),
                ) else {
                    continue;
                };
                if start == clip.timeline_start && end == clip.end() {
                    continue;
                }
                // Le groupe ne déborde jamais sur un voisin : sinon il garde sa durée.
                let free = track
                    .clips
                    .iter()
                    .filter(|other| other.id != clip.id)
                    .all(|other| other.end() <= start || other.timeline_start >= end);
                if free {
                    changes.push((index, clip.id.clone(), start, end));
                }
            }
        }
    }
    for (index, id, start, end) in changes {
        let seq = &mut after.sequences[index];
        let Ok((t, _)) = locate(seq, &id) else {
            continue;
        };
        let Ok(mut group) = take_clip(seq, &id) else {
            continue;
        };
        // Les keyframes du groupe restent à leur instant de la séquence.
        let delta = group.timeline_start - start;
        crate::apply::shift_keyframes(&mut group, delta);
        group.timeline_start = start;
        group.duration = end - start;
        insert_clip(seq, t, group);
    }
}

/// Les enfants d'un groupe et, de proche en proche, ceux de ses groupes enfants (vide pour un
/// autre clip). Déplacer un groupe les emmène.
pub(crate) fn descendants(seq: &Sequence, id: &ClipId) -> Vec<ClipId> {
    let mut out: Vec<ClipId> = Vec::new();
    let mut todo = vec![id.clone()];
    for _ in 0..=MAX_GROUP_DEPTH {
        let mut next = Vec::new();
        for group in &todo {
            let is_group = parenting::find_clip(seq, group).is_some_and(|c| group_of(c).is_some());
            if !is_group {
                continue;
            }
            for child in children_of(seq, group) {
                if !out.contains(&child.id) && &child.id != id {
                    out.push(child.id.clone());
                    next.push(child.id.clone());
                }
            }
        }
        if next.is_empty() {
            break;
        }
        todo = next;
    }
    out
}

/// Instant de repos d'un enfant (temps local) : le milieu du clip. Une entrée au début et une
/// sortie à la fin ne comptent pas quand on groupe ou dégroupe (sa position « posée »).
fn rest_local(child: &Clip) -> Flicks {
    Flicks(child.duration.0 / 2)
}

/// Instant de repos d'un enfant dans la séquence, borné à la durée du groupe.
fn rest_time(child: &Clip, group: &Clip) -> Flicks {
    (child.timeline_start + rest_local(child)).clamp(group.timeline_start, group.end() - Flicks(1))
}
