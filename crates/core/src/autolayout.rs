//! Calcul de l'autolayout (0.6-G, docs/milestones/0.6-autolayout.md §5). LE seul calcul de la
//! mise en page : le lecteur et l'export l'appellent par `playback::video_layers_measured`, les
//! commandes (grouper, dégrouper) par `slots_at`. L'UI ne le refait pas : elle reçoit les places
//! (IPC `layout_boxes`).
//!
//! Fonction pure : la place d'un enfant à l'instant t ne dépend que du projet, de t et des
//! mesures. Les tailles qui demandent des polices (texte) ou un fichier (média) viennent de
//! l'appelant (`LayoutMeasure`) ; formes et groupes se mesurent ici.
//!
//! Repère : pixels de séquence, origine au CENTRE du groupe, y vers le bas. La place d'un enfant
//! est un décalage ajouté à sa position (ses keyframes s'appliquent par-dessus), avant le repère
//! du groupe et de ses parents.

use crate::animation::ease;
use crate::graphics::TextSource;
use crate::groups::{
    AutoLayout, ClipSize, GroupSource, LayoutAlign, LayoutDirection, Presence, SizeMode, Sizing,
    group_of, item_of,
};
use crate::ids::{ClipId, MediaId};
use crate::model::{Animatable, Clip, ClipSource, Project, Sequence, TrackKind, Vec2};
use crate::time::Flicks;
use std::collections::{HashMap, HashSet};

/// Ce que l'appelant sait mesurer : le texte (polices) et la taille d'origine des médias.
pub trait LayoutMeasure {
    /// Taille d'un texte entièrement révélé, en pixels de séquence ; `None` = estimée ici.
    fn text_size(&mut self, clip: &Clip, text: &TextSource) -> Option<Vec2>;
    /// Taille d'origine d'un média en pixels ; `None` = plein cadre.
    fn media_size(&mut self, media: &MediaId) -> Option<(u32, u32)>;
    /// Ligne de base de la première ligne d'un texte, depuis le milieu du bloc mesuré par
    /// `text_size` (pixels de séquence à l'échelle 1, positive vers le bas) ; `None` = estimée.
    fn text_baseline(&mut self, _clip: &Clip, _text: &TextSource) -> Option<f32> {
        None
    }
}

/// Mesure sans polices ni fichiers : texte estimé, média plein cadre (tests du core).
pub struct Estimate;

impl LayoutMeasure for Estimate {
    fn text_size(&mut self, _clip: &Clip, _text: &TextSource) -> Option<Vec2> {
        None
    }
    fn media_size(&mut self, _media: &MediaId) -> Option<(u32, u32)> {
        None
    }
}

/// Mesure des commandes (grouper, dégrouper) : tailles des médias du projet, textes mesurés par
/// l'app et passés dans la commande (`text_sizes`), estimés sinon. Rien ne lit de police ici :
/// `apply` reste pur, le journal rejoue la même transaction avec les mêmes tailles.
pub struct CommandMeasure {
    media: HashMap<MediaId, (u32, u32)>,
    texts: HashMap<ClipId, Vec2>,
    baselines: HashMap<ClipId, f32>,
}

impl CommandMeasure {
    pub fn new(project: &Project, sizes: &[ClipSize]) -> CommandMeasure {
        CommandMeasure {
            media: project
                .media
                .iter()
                .filter_map(|m| {
                    let info = m.info.as_ref()?;
                    (info.width > 0 && info.height > 0)
                        .then(|| (m.id.clone(), (info.width, info.height)))
                })
                .collect(),
            texts: sizes
                .iter()
                .filter(|s| s.width.is_finite() && s.height.is_finite())
                .map(|s| {
                    (
                        s.clip.clone(),
                        Vec2 {
                            x: s.width.max(0.0),
                            y: s.height.max(0.0),
                        },
                    )
                })
                .collect(),
            baselines: sizes
                .iter()
                .filter_map(|s| Some((s.clip.clone(), s.baseline.filter(|b| b.is_finite())?)))
                .collect(),
        }
    }
}

impl LayoutMeasure for CommandMeasure {
    fn text_size(&mut self, clip: &Clip, _text: &TextSource) -> Option<Vec2> {
        self.texts.get(&clip.id).copied()
    }
    fn text_baseline(&mut self, clip: &Clip, _text: &TextSource) -> Option<f32> {
        self.baselines.get(&clip.id).copied()
    }
    fn media_size(&mut self, media: &MediaId) -> Option<(u32, u32)> {
        self.media.get(media).copied()
    }
}

/// Estimation de la taille d'un texte sans police : 0,55 em par caractère, `line_height` par
/// ligne. Sert seulement quand l'app n'a pas mesuré (tests, projet ouvert sans polices).
pub fn estimate_text(text: &TextSource) -> Vec2 {
    let style = &text.style;
    let lines: Vec<&str> = text.text.split('\n').collect();
    let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32;
    let mut width = longest * (style.font_size * 0.55 + style.letter_spacing);
    if style.max_width > 0.0 {
        width = width.min(style.max_width);
    }
    Vec2 {
        x: width.max(0.0),
        y: lines.len() as f32 * style.font_size * style.line_height.max(0.1),
    }
}

/// Taille de base d'un clip à ranger, et le décalage du centre de sa boîte par rapport à son
/// origine (une étoile n'est pas centrée sur sa boîte).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    pub size: Vec2,
    pub center: Vec2,
}

/// La place d'un enfant : décalage de son origine par rapport au centre du groupe, et la taille
/// de sa case.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub clip: ClipId,
    pub offset: Vec2,
    pub size: Vec2,
}

/// La mise en page d'un groupe : taille de sa boîte et places de ses enfants rangés.
#[derive(Debug, Clone, PartialEq)]
struct Arrangement {
    size: Vec2,
    slots: Vec<Slot>,
}

/// Toutes les mises en page d'une séquence à un instant.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layouts {
    /// Décalage de chaque enfant rangé (ajouté à sa position).
    pub offsets: HashMap<ClipId, Vec2>,
    /// Taille de la boîte de chaque groupe (fond, overlay du viewer).
    pub sizes: HashMap<ClipId, Vec2>,
    /// Enfants hors de la durée de leur groupe (non montrés).
    pub hidden: HashSet<ClipId>,
    /// Taille de chaque enfant mesuré, avant son échelle (pixels de séquence) : rogner au groupe.
    pub raw: HashMap<ClipId, Vec2>,
    /// Groupes « premier au-dessus » : leurs enfants dans l'ordre de la mise en page.
    pub stacks: Vec<Vec<ClipId>>,
}

impl Layouts {
    pub fn offset(&self, id: &ClipId) -> Vec2 {
        self.offsets.get(id).copied().unwrap_or(Vec2::ZERO)
    }

    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty() && self.sizes.is_empty() && self.hidden.is_empty()
    }
}

// ---------------------------------------------------------------------------------------
// Entrées
// ---------------------------------------------------------------------------------------

/// Toutes les mises en page de la séquence à `time` (vide sans groupe : rien à calculer).
pub fn layouts_at(sequence: &Sequence, time: Flicks, measure: &mut dyn LayoutMeasure) -> Layouts {
    let groups: Vec<&Clip> = sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| t.clips.iter())
        .filter(|c| group_of(c).is_some())
        .collect();
    let mut out = Layouts::default();
    if groups.is_empty() {
        return out;
    }
    let mut ctx = Ctx::new(sequence, time, measure);
    let ranged: HashSet<&ClipId> = groups
        .iter()
        .filter(|g| group_of(g).is_some_and(|s| s.layout.is_some()))
        .map(|g| &g.id)
        .collect();
    for group in &groups {
        // Un groupe rangé par son parent est traité avec lui (sa case peut l'étirer).
        let in_parent_flow = group
            .props
            .parent
            .as_ref()
            .is_some_and(|p| ranged.contains(p) && !item_of(group).absolute);
        if !in_parent_flow {
            let fill_to = Vec2 {
                x: sequence.width as f32,
                y: sequence.height as f32,
            };
            process(&mut ctx, group, None, Some(fill_to), &mut out);
        }
    }
    // Enfants hors de la durée de leur groupe (groupe raccourci à la main) : non montrés.
    for group in &groups {
        if group.timeline_start <= time && time < group.end() {
            continue;
        }
        hide_descendants(&ctx, &group.id, &mut out.hidden, 0);
    }
    out.raw = std::mem::take(&mut ctx.raw);
    out
}

/// Places des enfants d'UN groupe à `time` (commandes) : sa propre règle de taille, `fill` =
/// la séquence.
pub fn slots_at(
    sequence: &Sequence,
    group: &Clip,
    time: Flicks,
    measure: &mut dyn LayoutMeasure,
) -> Vec<Slot> {
    let Some(layout) = group_of(group).and_then(|g| g.layout.as_ref()) else {
        return Vec::new();
    };
    let mut ctx = Ctx::new(sequence, time, measure);
    let fill_to = Vec2 {
        x: sequence.width as f32,
        y: sequence.height as f32,
    };
    arranged(&mut ctx, group, layout, time, None, Some(fill_to), 0).slots
}

/// Taille de base d'un clip (échelle de repos comprise), à `time` de la séquence.
pub fn measure_clip(
    sequence: &Sequence,
    clip: &Clip,
    time: Flicks,
    measure: &mut dyn LayoutMeasure,
) -> Measured {
    let mut ctx = Ctx::new(sequence, time, measure);
    natural(&mut ctx, clip, time)
}

// ---------------------------------------------------------------------------------------
// Calcul
// ---------------------------------------------------------------------------------------

struct Ctx<'a, 'm> {
    seq: &'a Sequence,
    time: Flicks,
    measure: &'m mut dyn LayoutMeasure,
    /// Enfants de chaque groupe, dans l'ordre de la mise en page.
    children: HashMap<ClipId, Vec<&'a Clip>>,
    /// Tailles naturelles déjà calculées (clip, instant).
    natural: HashMap<(ClipId, Flicks), Measured>,
    /// Taille de chaque clip mesuré à l'instant demandé, AVANT son échelle (rogner au groupe).
    raw: HashMap<ClipId, Vec2>,
}

impl<'a, 'm> Ctx<'a, 'm> {
    fn new(seq: &'a Sequence, time: Flicks, measure: &'m mut dyn LayoutMeasure) -> Ctx<'a, 'm> {
        // Un seul passage sur les clips : (ordre, piste, début, id) comme `sorted_children`.
        let groups: HashSet<&ClipId> = seq
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .filter(|c| group_of(c).is_some())
            .map(|c| &c.id)
            .collect();
        let mut found: HashMap<ClipId, Vec<(usize, &'a Clip)>> = HashMap::new();
        for (index, track) in seq.tracks.iter().enumerate() {
            if track.kind != TrackKind::Video {
                continue;
            }
            for clip in track.clips.iter() {
                if let Some(parent) = &clip.props.parent
                    && groups.contains(parent)
                {
                    found.entry(parent.clone()).or_default().push((index, clip));
                }
            }
        }
        let children = found
            .into_iter()
            .map(|(group, mut list)| {
                list.sort_by(|(ta, a), (tb, b)| {
                    (item_of(a).order, ta, a.timeline_start, &a.id).cmp(&(
                        item_of(b).order,
                        tb,
                        b.timeline_start,
                        &b.id,
                    ))
                });
                (group, list.into_iter().map(|(_, c)| c).collect())
            })
            .collect();
        Ctx {
            seq,
            time,
            measure,
            children,
            natural: HashMap::new(),
            raw: HashMap::new(),
        }
    }

    fn children_of(&self, group: &ClipId) -> Vec<&'a Clip> {
        self.children.get(group).cloned().unwrap_or_default()
    }
}

fn hide_descendants(ctx: &Ctx, group: &ClipId, hidden: &mut HashSet<ClipId>, depth: usize) {
    if depth > crate::groups::MAX_GROUP_DEPTH {
        return;
    }
    for child in ctx.children_of(group) {
        hidden.insert(child.id.clone());
        if group_of(child).is_some() {
            hide_descendants(ctx, &child.id, hidden, depth + 1);
        }
    }
}

/// Range un groupe et, de proche en proche, ses groupes enfants.
fn process(
    ctx: &mut Ctx,
    group: &Clip,
    forced: Option<Vec2>,
    fill_to: Option<Vec2>,
    out: &mut Layouts,
) {
    let Some(source) = group_of(group) else {
        return;
    };
    let time = ctx.time;
    let mut placed: HashSet<ClipId> = HashSet::new();
    match &source.layout {
        Some(layout) => {
            let arrangement = arranged(ctx, group, layout, time, forced, fill_to, 0);
            out.sizes.insert(group.id.clone(), arrangement.size);
            // Premier au-dessus : l'ordre de la mise en page décide de la superposition.
            if layout.first_on_top {
                out.stacks
                    .push(arrangement.slots.iter().map(|s| s.clip.clone()).collect());
            }
            for slot in &arrangement.slots {
                out.offsets.insert(slot.clip.clone(), slot.offset);
                placed.insert(slot.clip.clone());
                let Some(child) = ctx
                    .children_of(&group.id)
                    .into_iter()
                    .find(|c| c.id == slot.clip)
                else {
                    continue;
                };
                if group_of(child).is_some() {
                    // La case d'un groupe enfant est sa boîte (avant son échelle de repos).
                    let k = base_scale(child);
                    let size = Vec2 {
                        x: slot.size.x / k.x.max(1e-6),
                        y: slot.size.y / k.y.max(1e-6),
                    };
                    process(ctx, child, Some(size), None, out);
                }
            }
        }
        None => {
            let size = plain_box(ctx, group, time).size;
            out.sizes.insert(group.id.clone(), size);
        }
    }
    for child in ctx.children_of(&group.id) {
        if group_of(child).is_some() && !placed.contains(&child.id) {
            process(ctx, child, None, None, out);
        }
    }
}

/// Mise en page avec le replacement animé (mode Replier) : quand l'ensemble des enfants
/// présents change à un bord de clip, chacun glisse de son ancienne place à la nouvelle.
/// Déterministe : l'ancienne place est la mise en page juste avant ce bord.
fn arranged(
    ctx: &mut Ctx,
    group: &Clip,
    layout: &AutoLayout,
    at: Flicks,
    forced: Option<Vec2>,
    fill_to: Option<Vec2>,
    depth: usize,
) -> Arrangement {
    let now = place(ctx, group, layout, at, forced, fill_to);
    if layout.presence != Presence::Collapse || layout.reflow.frames == 0 || depth >= 4 {
        return now;
    }
    let duration = Flicks::from_frame(i64::from(layout.reflow.frames), ctx.seq.fps);
    let edge = ctx
        .children_of(&group.id)
        .into_iter()
        .filter(|c| c.enabled && !item_of(c).absolute)
        .flat_map(|c| [c.timeline_start, c.end()])
        .filter(|e| *e <= at && *e > group.timeline_start)
        .max();
    let Some(edge) = edge else {
        return now;
    };
    if at - edge >= duration || duration <= Flicks::ZERO {
        return now;
    }
    let progress = ease(
        layout.reflow.easing,
        (at - edge).0 as f32 / duration.0 as f32,
    );
    let before = arranged(
        ctx,
        group,
        layout,
        edge - Flicks(1),
        forced,
        fill_to,
        depth + 1,
    );
    let mix = |a: Vec2, b: Vec2| Vec2 {
        x: a.x + (b.x - a.x) * progress,
        y: a.y + (b.y - a.y) * progress,
    };
    Arrangement {
        size: mix(before.size, now.size),
        slots: now
            .slots
            .into_iter()
            .map(
                |slot| match before.slots.iter().find(|b| b.clip == slot.clip) {
                    Some(old) => Slot {
                        offset: mix(old.offset, slot.offset),
                        size: mix(old.size, slot.size),
                        clip: slot.clip,
                    },
                    None => slot,
                },
            )
            .collect(),
    }
}

/// Un enfant à ranger, sur les axes de la direction (principal, transversal).
struct Item {
    clip: ClipId,
    main: f32,
    cross: f32,
    main_rule: Sizing,
    cross_rule: Sizing,
    center: Vec2,
    /// Ligne de base depuis le haut de sa case (alignement `baseline`).
    baseline: f32,
}

fn align(free: f32, a: LayoutAlign) -> f32 {
    match a {
        LayoutAlign::Start => 0.0,
        LayoutAlign::Center => free / 2.0,
        LayoutAlign::End => free,
        // Ligne de base : placée à part (`place`) ; ailleurs, comme le début.
        LayoutAlign::Baseline => 0.0,
    }
}

/// Taille imposée par une règle : fixe, ou `fill` quand on sait quoi remplir.
fn imposed(rule: &Sizing, fill: Option<f32>) -> Option<f32> {
    match rule.mode {
        SizeMode::Fixed => Some(rule.bounded(rule.value)),
        SizeMode::Fill => fill.map(|v| rule.bounded(v)),
        SizeMode::Hug => None,
    }
}

/// La mise en page d'un groupe à `at`, sans animation.
fn place(
    ctx: &mut Ctx,
    group: &Clip,
    layout: &AutoLayout,
    at: Flicks,
    forced: Option<Vec2>,
    fill_to: Option<Vec2>,
) -> Arrangement {
    let local = (at - group.timeline_start).clamp(Flicks::ZERO, group.duration);
    let row = layout.direction == LayoutDirection::Row;
    // (principal, transversal) ↔ (x, y)
    let axes = |v: Vec2| if row { (v.x, v.y) } else { (v.y, v.x) };
    let back = |main: f32, cross: f32| {
        if row {
            Vec2 { x: main, y: cross }
        } else {
            Vec2 { x: cross, y: main }
        }
    };
    let pad = |a: &Animatable<f32>| a.value_at(local).max(0.0);
    let p = &layout.padding;
    let (top, right, bottom, left) = (pad(&p.top), pad(&p.right), pad(&p.bottom), pad(&p.left));
    let (main_pad0, main_pad1, cross_pad0, cross_pad1) = if row {
        (left, right, top, bottom)
    } else {
        (top, bottom, left, right)
    };
    let gap = layout.gap.value_at(local).max(0.0);
    let (main_rule, cross_rule) = if row {
        (layout.width, layout.height)
    } else {
        (layout.height, layout.width)
    };
    let (forced_main, forced_cross) = match forced {
        Some(f) => {
            let (m, c) = axes(f);
            (Some(m), Some(c))
        }
        None => (None, None),
    };
    let (fill_main, fill_cross) = match fill_to {
        Some(f) => {
            let (m, c) = axes(f);
            (Some(m), Some(c))
        }
        None => (None, None),
    };
    let group_main = forced_main.or_else(|| imposed(&main_rule, fill_main));
    let group_cross = forced_cross.or_else(|| imposed(&cross_rule, fill_cross));
    let inner_main = group_main.map(|v| (v - main_pad0 - main_pad1).max(0.0));

    // Enfants à ranger (présents, dans l'ordre).
    let mut items: Vec<Item> = Vec::new();
    for child in ctx.children_of(&group.id) {
        let item = item_of(child);
        if !child.enabled || item.absolute {
            continue;
        }
        if layout.presence == Presence::Collapse
            && !(child.timeline_start <= at && at < child.end())
        {
            continue;
        }
        let m = natural(ctx, child, at);
        let (main, cross) = axes(m.size);
        let (main_item, cross_item) = if row {
            (item.width, item.height)
        } else {
            (item.height, item.width)
        };
        let main = match main_item.mode {
            SizeMode::Fixed => main_item.bounded(main_item.value),
            // Remplir : la place restante, répartie plus bas ; dans un groupe « contenu » sur cet
            // axe, un enfant « remplir » prend son contenu (comme Figma).
            SizeMode::Fill if inner_main.is_some() => 0.0,
            _ => main_item.bounded(main),
        };
        let cross = match cross_item.mode {
            SizeMode::Fixed => cross_item.bounded(cross_item.value),
            _ => cross_item.bounded(cross),
        };
        items.push(Item {
            clip: child.id.clone(),
            main,
            cross,
            main_rule: main_item,
            cross_rule: cross_item,
            center: m.center,
            baseline: baseline_of(ctx, child, cross),
        });
    }

    // Lignes : une seule, sauf retour à la ligne dans une taille connue.
    let mut lines: Vec<Vec<usize>> = Vec::new();
    match (layout.wrap, inner_main) {
        (true, Some(room)) => {
            let step = if layout.auto_gap { 0.0 } else { gap };
            let mut used = 0.0;
            let mut line: Vec<usize> = Vec::new();
            for (i, item) in items.iter().enumerate() {
                let need = if line.is_empty() {
                    item.main
                } else {
                    used + step + item.main
                };
                if !line.is_empty() && need > room + 0.01 {
                    lines.push(std::mem::take(&mut line));
                    used = item.main;
                } else {
                    used = need;
                }
                line.push(i);
            }
            if !line.is_empty() {
                lines.push(line);
            }
        }
        _ => lines.push((0..items.len()).collect()),
    }

    // Écart et « remplir » de chaque ligne.
    let mut line_gaps: Vec<f32> = Vec::new();
    for line in &lines {
        let n = line.len();
        let fills: Vec<usize> = line
            .iter()
            .copied()
            .filter(|&i| items[i].main_rule.mode == SizeMode::Fill && inner_main.is_some())
            .collect();
        let fixed: f32 = line
            .iter()
            .filter(|i| !fills.contains(i))
            .map(|&i| items[i].main)
            .sum();
        let line_gap = match (layout.auto_gap, inner_main) {
            (true, Some(room)) if n > 1 && fills.is_empty() => {
                ((room - fixed) / (n - 1) as f32).max(0.0)
            }
            (true, _) => 0.0,
            (false, _) => gap,
        };
        if let Some(room) = inner_main
            && !fills.is_empty()
        {
            let share = ((room - fixed - line_gap * n.saturating_sub(1) as f32)
                / fills.len() as f32)
                .max(0.0);
            for &i in &fills {
                items[i].main = items[i].main_rule.bounded(share);
            }
        }
        line_gaps.push(line_gap);
    }
    let line_mains: Vec<f32> = lines
        .iter()
        .zip(&line_gaps)
        .map(|(line, g)| {
            line.iter().map(|&i| items[i].main).sum::<f32>()
                + g * line.len().saturating_sub(1) as f32
        })
        .collect();
    let line_baselines: Vec<f32> = lines
        .iter()
        .map(|line| line.iter().map(|&i| items[i].baseline).fold(0.0, f32::max))
        .collect();
    let mut line_crosses: Vec<f32> = lines
        .iter()
        .map(|line| line.iter().map(|&i| items[i].cross).fold(0.0, f32::max))
        .collect();

    // Taille du groupe.
    let content_main = line_mains.iter().copied().fold(0.0, f32::max);
    let cross_gap = layout.cross_gap.max(0.0);
    let content_cross =
        line_crosses.iter().sum::<f32>() + cross_gap * lines.len().saturating_sub(1) as f32;
    let size_main =
        group_main.unwrap_or_else(|| main_rule.bounded(content_main + main_pad0 + main_pad1));
    let size_cross =
        group_cross.unwrap_or_else(|| cross_rule.bounded(content_cross + cross_pad0 + cross_pad1));
    let inner_main = (size_main - main_pad0 - main_pad1).max(0.0);
    let inner_cross = (size_cross - cross_pad0 - cross_pad1).max(0.0);

    // Une seule ligne : elle prend toute la hauteur intérieure (alignement dans le groupe).
    let single = lines.len() == 1;
    if single && let Some(first) = line_crosses.first_mut() {
        *first = inner_cross;
    }
    let block: f32 =
        line_crosses.iter().sum::<f32>() + cross_gap * lines.len().saturating_sub(1) as f32;
    let mut cross_cursor = cross_pad0
        + if single {
            0.0
        } else {
            align(inner_cross - block, layout.align_cross)
        };

    let mut slots: Vec<Slot> = Vec::new();
    for (line_index, ((line, line_gap), (line_main, line_cross))) in lines
        .iter()
        .zip(&line_gaps)
        .zip(line_mains.iter().zip(&line_crosses))
        .enumerate()
    {
        let spread = layout.auto_gap && line.len() > 1;
        let mut main_cursor = main_pad0
            + if spread {
                0.0
            } else {
                align(inner_main - line_main, layout.align_main)
            };
        for &i in line {
            let item = &items[i];
            let cross = if item.cross_rule.mode == SizeMode::Fill {
                item.cross_rule.bounded(*line_cross)
            } else {
                item.cross
            };
            // Ligne de base (ligne seulement) : chaque enfant descend pour que la sienne tombe sur
            // la plus basse de la ligne.
            let cross_at = if layout.align_cross == LayoutAlign::Baseline && row {
                cross_cursor + line_baselines[line_index] - item.baseline
            } else {
                cross_cursor + align(line_cross - cross, layout.align_cross)
            };
            let center = back(
                main_cursor + item.main / 2.0 - size_main / 2.0,
                cross_at + cross / 2.0 - size_cross / 2.0,
            );
            slots.push(Slot {
                clip: item.clip.clone(),
                offset: Vec2 {
                    x: center.x - item.center.x,
                    y: center.y - item.center.y,
                },
                size: back(item.main, cross),
            });
            main_cursor += item.main + line_gap;
        }
        cross_cursor += line_cross + cross_gap;
    }
    Arrangement {
        size: back(size_main, size_cross),
        slots,
    }
}

/// Échelle de repos d'un clip, par axe : la valeur fixe, ou la plus grande de ses keyframes (une
/// entrée 0 → 1 ou une emphase ne poussent pas les voisins à chaque image, et rien ne déborde).
pub fn base_scale(clip: &Clip) -> Vec2 {
    let t = &clip.props.transform;
    let s = match &t.scale {
        Animatable::Static(v) => v.abs(),
        Animatable::Keyframed(keys) => keys.iter().map(|k| k.value.abs()).fold(0.0, f32::max),
    };
    let xy = match &t.scale_xy {
        Animatable::Static(v) => Vec2 {
            x: v.x.abs(),
            y: v.y.abs(),
        },
        Animatable::Keyframed(keys) => Vec2 {
            x: keys.iter().map(|k| k.value.x.abs()).fold(0.0, f32::max),
            y: keys.iter().map(|k| k.value.y.abs()).fold(0.0, f32::max),
        },
    };
    Vec2 {
        x: s * xy.x,
        y: s * xy.y,
    }
}

/// Taille naturelle d'un clip à `at` (échelle de repos comprise).
fn natural(ctx: &mut Ctx, clip: &Clip, at: Flicks) -> Measured {
    let key = (clip.id.clone(), at);
    if let Some(found) = ctx.natural.get(&key) {
        return *found;
    }
    let local = (at - clip.timeline_start).clamp(Flicks::ZERO, clip.duration);
    let raw = match &clip.source {
        ClipSource::Text(text) => Measured {
            size: ctx
                .measure
                .text_size(clip, text)
                .unwrap_or_else(|| estimate_text(text)),
            center: Vec2::ZERO,
        },
        ClipSource::Media { id } => {
            let (w, h) = (ctx.seq.width as f32, ctx.seq.height as f32);
            let size = match ctx.measure.media_size(id) {
                Some((mw, mh)) if mw > 0 && mh > 0 => {
                    // Ajusté au cadre, comme le rendu (`render/layout.rs`).
                    let fit = (w / mw as f32).min(h / mh as f32);
                    Vec2 {
                        x: mw as f32 * fit,
                        y: mh as f32 * fit,
                    }
                }
                _ => Vec2 { x: w, y: h },
            };
            Measured {
                size,
                center: Vec2::ZERO,
            }
        }
        ClipSource::Shape(shape) => shape_box(&crate::shapes::shape_at(shape, local)),
        ClipSource::Group(group) => group_natural(ctx, clip, group, at),
        ClipSource::Null | ClipSource::Camera | ClipSource::Adjustment => Measured {
            size: Vec2::ZERO,
            center: Vec2::ZERO,
        },
    };
    if at == ctx.time {
        ctx.raw.insert(clip.id.clone(), raw.size);
    }
    let k = base_scale(clip);
    let measured = Measured {
        size: Vec2 {
            x: raw.size.x * k.x,
            y: raw.size.y * k.y,
        },
        center: Vec2 {
            x: raw.center.x * k.x,
            y: raw.center.y * k.y,
        },
    };
    ctx.natural.insert(key, measured);
    measured
}

fn group_natural(ctx: &mut Ctx, clip: &Clip, group: &GroupSource, at: Flicks) -> Measured {
    match &group.layout {
        Some(layout) => Measured {
            size: arranged(ctx, clip, layout, at, None, None, 0).size,
            center: Vec2::ZERO,
        },
        None => plain_box(ctx, clip, at),
    }
}

/// Boîte d'un groupe sans mise en page : celle de ses enfants, à leur position propre.
fn plain_box(ctx: &mut Ctx, group: &Clip, at: Flicks) -> Measured {
    let (mut lo, mut hi) = (
        Vec2 {
            x: f32::INFINITY,
            y: f32::INFINITY,
        },
        Vec2 {
            x: f32::NEG_INFINITY,
            y: f32::NEG_INFINITY,
        },
    );
    for child in ctx.children_of(&group.id) {
        if !child.enabled {
            continue;
        }
        let m = natural(ctx, child, at);
        let local = (at - child.timeline_start).clamp(Flicks::ZERO, child.duration);
        let p = child.props.transform.position.value_at(local);
        let c = Vec2 {
            x: p.x + m.center.x,
            y: p.y + m.center.y,
        };
        lo.x = lo.x.min(c.x - m.size.x / 2.0);
        lo.y = lo.y.min(c.y - m.size.y / 2.0);
        hi.x = hi.x.max(c.x + m.size.x / 2.0);
        hi.y = hi.y.max(c.y + m.size.y / 2.0);
    }
    if lo.x > hi.x {
        return Measured {
            size: Vec2::ZERO,
            center: Vec2::ZERO,
        };
    }
    Measured {
        size: Vec2 {
            x: hi.x - lo.x,
            y: hi.y - lo.y,
        },
        center: Vec2 {
            x: (lo.x + hi.x) / 2.0,
            y: (lo.y + hi.y) / 2.0,
        },
    }
}

/// Boîte d'une forme : points et poignées de son tracé (exacte pour rectangle, ellipse,
/// polygone, étoile), plus l'épaisseur du contour.
fn shape_box(frame: &crate::shapes::ShapeFrame) -> Measured {
    let (mut lo, mut hi) = (
        Vec2 {
            x: f32::INFINITY,
            y: f32::INFINITY,
        },
        Vec2 {
            x: f32::NEG_INFINITY,
            y: f32::NEG_INFINITY,
        },
    );
    for point in &frame.path.points {
        let p = point.position;
        for q in [
            p,
            Vec2 {
                x: p.x + point.in_handle.x,
                y: p.y + point.in_handle.y,
            },
            Vec2 {
                x: p.x + point.out_handle.x,
                y: p.y + point.out_handle.y,
            },
        ] {
            lo.x = lo.x.min(q.x);
            lo.y = lo.y.min(q.y);
            hi.x = hi.x.max(q.x);
            hi.y = hi.y.max(q.y);
        }
    }
    if lo.x > hi.x {
        return Measured {
            size: Vec2::ZERO,
            center: Vec2::ZERO,
        };
    }
    let stroke = frame.stroke.as_ref().map_or(0.0, |s| s.width.max(0.0));
    Measured {
        size: Vec2 {
            x: hi.x - lo.x + stroke,
            y: hi.y - lo.y + stroke,
        },
        center: Vec2 {
            x: (lo.x + hi.x) / 2.0,
            y: (lo.y + hi.y) / 2.0,
        },
    }
}

/// Ligne de base d'un enfant depuis le haut de sa case, de hauteur `height` : pour un texte,
/// celle de sa première ligne mesurée sur la police par l'app (`text_baseline`), estimée à
/// 0,3 em sous le milieu sans mesure (tests du core) ; sinon le bord du bas.
fn baseline_of(ctx: &mut Ctx, clip: &Clip, height: f32) -> f32 {
    match &clip.source {
        ClipSource::Text(text) => {
            let below_middle = ctx
                .measure
                .text_baseline(clip, text)
                .unwrap_or(0.3 * text.style.font_size);
            height / 2.0 + below_middle * base_scale(clip).y
        }
        _ => height,
    }
}
