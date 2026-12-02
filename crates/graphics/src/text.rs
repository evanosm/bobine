//! Texte : mise en page (Parley) puis dessin vectoriel (Vello CPU).
//!
//! Le texte est découpé en UNITÉS (mots ou lettres) qu'on peut animer séparément : opacité,
//! échelle, décalage, couleur, pastille derrière l'unité. Le moteur ne connaît pas le temps :
//! l'appelant calcule l'apparence de chaque unité à l'instant voulu (révélation d'un clip
//! texte, animateur par lettre…) et le moteur dessine. Même entrée → mêmes pixels.
//!
//! 0.3 : des ANIMATEURS évalués (`AnimatorFrame`) changent chaque lettre selon sa part de
//! sélection (par lettre, mot ou ligne) ; le texte peut suivre un tracé. Dans ces deux cas, les
//! glyphes sont rangés lettre par lettre et chaque lettre a sa propre transformation.

use crate::Raster;
use crate::fonts::FontLibrary;
use crate::text_path::Polyline;
use editor_core::graphics::{
    BackgroundShape, Paint, RevealEffect, RevealUnit, ShadowStyle, StrokeStyle, TextAlign,
    TextStyle, parse_color, unit_progress,
};
use editor_core::text_animators::{
    AnimatorExtent, AnimatorFrame, AnimatorUnit, PathFrame, selection,
};
use parley::{
    Alignment, AlignmentOptions, FontFamily, FontFamilyName, FontStyle, FontWeight, GenericFamily,
    Layout, LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty,
};
use std::borrow::Cow;
use std::ops::Range;
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_cpu::kurbo::{Affine, Join, Point, Rect, RoundedRect, Shape, Stroke};
use vello_cpu::peniko::{FontData, Gradient};
use vello_cpu::{Glyph, Pixmap, RenderContext, RenderSettings, Resources};

/// Apparence d'une unité (mot ou lettre) à un instant donné.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitLook {
    /// 0 = invisible, 1 = opaque.
    pub opacity: f32,
    /// Échelle autour du centre de l'unité (1 = taille normale).
    pub scale: f32,
    /// Décalage en pixels de séquence (+y vers le bas).
    pub offset: [f32; 2],
}

impl UnitLook {
    /// Unité posée, sans effet.
    pub const SHOWN: UnitLook = UnitLook {
        opacity: 1.0,
        scale: 1.0,
        offset: [0.0, 0.0],
    };
}

/// Ce qu'on demande au moteur : un texte, son style, l'apparence de ses unités et l'échelle
/// de rastérisation (1 = un pixel par pixel de séquence).
pub struct TextRequest<'a> {
    pub text: &'a str,
    pub style: &'a TextStyle,
    /// Une entrée par unité (voir `unit_ranges`). Une unité absente de la liste est posée.
    pub looks: &'a [UnitLook],
    pub scale: f32,
    /// Animateurs évalués à cet instant (0.3), dans l'ordre.
    pub animators: &'a [AnimatorFrame],
    /// Jusqu'où les animateurs emmènent les lettres sur toute la durée du clip
    /// (`text_animators::extent`) : marge FIXE autour du texte.
    pub extent: AnimatorExtent,
    /// Tracé suivi par le texte (0.3), évalué à cet instant.
    pub path: Option<&'a PathFrame>,
}

/// Plages (en octets, dans le texte affiché, majuscules appliquées) des unités : chaque mot
/// (suite de caractères sans espace) ou chaque lettre (caractère qui n'est pas un espace).
pub fn unit_ranges(text: &str, unit: RevealUnit) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    match unit {
        RevealUnit::Letter => {
            // `char_indices` : chaque caractère avec sa position en octets (UTF-8).
            for (i, c) in text.char_indices() {
                if !c.is_whitespace() {
                    ranges.push(i..i + c.len_utf8());
                }
            }
        }
        RevealUnit::Word => {
            let mut start = None;
            for (i, c) in text.char_indices() {
                match (c.is_whitespace(), start) {
                    (false, None) => start = Some(i),
                    (true, Some(s)) => {
                        ranges.push(s..i);
                        start = None;
                    }
                    _ => {}
                }
            }
            if let Some(s) = start {
                ranges.push(s..text.len());
            }
        }
    }
    ranges
}

/// Texte tel qu'il est dessiné (majuscules appliquées).
pub fn displayed_text(text: &str, style: &TextStyle) -> String {
    if style.uppercase {
        text.to_uppercase()
    } else {
        text.to_owned()
    }
}

/// Apparence des unités d'un clip texte pour une révélation `reveal` (0 à 1) : la cascade,
/// la machine à écrire et leurs variantes (fondu, pop, glisse).
pub fn reveal_looks(
    reveal: f32,
    units: usize,
    effect: RevealEffect,
    font_size: f32,
) -> Vec<UnitLook> {
    unit_progress(reveal, units)
        .into_iter()
        .map(|p| effect_look(p, effect, font_size))
        .collect()
}

/// Apparence d'une unité à l'avancement `p` (0 = cachée, 1 = posée) d'un effet d'entrée.
pub fn effect_look(p: f32, effect: RevealEffect, font_size: f32) -> UnitLook {
    let p = p.clamp(0.0, 1.0);
    let mut look = UnitLook::SHOWN;
    match effect {
        RevealEffect::Appear => look.opacity = if p > 0.0 { 1.0 } else { 0.0 },
        RevealEffect::Fade => look.opacity = p,
        RevealEffect::Pop => {
            look.opacity = (p * 4.0).min(1.0);
            look.scale = pop_scale(p);
        }
        RevealEffect::Slide => {
            look.opacity = p;
            // Monte de 0,4 em, freinée en fin de course (ease-out cubique).
            let eased = 1.0 - (1.0 - p).powi(3);
            look.offset = [0.0, (1.0 - eased) * 0.4 * font_size];
        }
    }
    look
}

/// Échelle du « pop » : 80 % → 110 % (à 60 %) → 100 %.
pub fn pop_scale(p: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    if p < 0.6 {
        0.8 + 0.3 * (p / 0.6)
    } else {
        1.1 - 0.1 * ((p - 0.6) / 0.4)
    }
}

/// Glyphes d'une même police et d'une même unité (ou lettre), prêts à dessiner.
struct GlyphGroup {
    font: FontData,
    size: f32,
    /// Coordonnées de variation (graisse d'une police variable), en bits F2Dot14.
    coords: Vec<i16>,
    /// Unité de révélation (mot ou lettre, selon le style).
    unit: usize,
    /// Lettre (première lettre du groupe) : index dans `Prepared.letters`.
    letter: usize,
    glyphs: Vec<Glyph>,
}

/// Rectangle (pixels de rastérisation, avant la marge) d'une unité ou d'une ligne.
#[derive(Debug, Clone, Copy)]
struct Bounds {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl Bounds {
    const EMPTY: Bounds = Bounds {
        x0: f32::MAX,
        y0: f32::MAX,
        x1: f32::MIN,
        y1: f32::MIN,
    };

    fn add(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.x0 = self.x0.min(x0);
        self.y0 = self.y0.min(y0);
        self.x1 = self.x1.max(x1);
        self.y1 = self.y1.max(y1);
    }

    fn union(&mut self, other: &Bounds) {
        if !other.is_empty() {
            self.add(other.x0, other.y0, other.x1, other.y1);
        }
    }

    fn shifted(&self, dx: f32) -> Bounds {
        Bounds {
            x0: self.x0 + dx,
            x1: self.x1 + dx,
            ..*self
        }
    }

    fn is_empty(&self) -> bool {
        self.x1 < self.x0
    }

    fn center(&self) -> (f64, f64) {
        (
            f64::from(self.x0 + self.x1) / 2.0,
            f64::from(self.y0 + self.y1) / 2.0,
        )
    }
}

/// Une lettre mise en page : sa boîte, son mot, sa ligne, la ligne de base de sa ligne.
#[derive(Debug, Clone, Copy)]
struct Letter {
    bounds: Bounds,
    word: usize,
    line: usize,
}

/// Texte mis en page : glyphes rangés par unité (ou par lettre), tailles.
struct Prepared {
    groups: Vec<GlyphGroup>,
    units: Vec<Bounds>,
    letters: Vec<Letter>,
    words: usize,
    lines: Vec<Bounds>,
    /// Ligne de base de la première ligne (texte sur un tracé).
    first_baseline: f32,
    width: f32,
    height: f32,
}

/// État d'une lettre après les animateurs (pixels de rastérisation).
#[derive(Debug, Clone, Copy)]
struct LetterState {
    /// Transformation dans le repère du bloc de texte (décalage d'interlettrage compris).
    transform: Affine,
    opacity: f32,
    /// Écart type du flou, en pixels de rastérisation.
    blur: f32,
    /// Couleur mêlée au remplissage, et sa part (0 à 1).
    fill: Option<([u8; 4], f32)>,
    /// Décalage horizontal dû à l'interlettrage.
    shift: f32,
}

impl LetterState {
    const REST: LetterState = LetterState {
        transform: Affine::IDENTITY,
        opacity: 1.0,
        blur: 0.0,
        fill: None,
        shift: 0.0,
    };
}

/// Géométrie du calque : taille en pixels et passage du repère du texte aux pixels.
struct Canvas {
    width: u16,
    height: u16,
    /// Bloc de texte (droit) → pixels. Sur un tracé : origine du tracé (centre du clip) → pixels.
    origin: Affine,
}

/// Le moteur de dessin. Garde ses tampons d'une image à l'autre (pas de réallocation).
pub struct Renderer {
    pub fonts: FontLibrary,
    layout: LayoutContext<()>,
    pub(crate) context: Option<RenderContext>,
    pub(crate) resources: Resources,
}

impl Default for Renderer {
    fn default() -> Self {
        Renderer::new()
    }
}

impl Renderer {
    pub fn new() -> Renderer {
        Renderer {
            fonts: FontLibrary::new(),
            layout: LayoutContext::new(),
            context: None,
            resources: Resources::new(),
        }
    }

    /// Taille du texte posé (révélation complète, sans animateur ni tracé), en pixels de
    /// séquence : sert au test de position du viewer et aux poignées de transformation.
    pub fn measure_text(&mut self, text: &str, style: &TextStyle) -> (f32, f32) {
        self.measure_text_with(text, style, AnimatorExtent::default(), None)
    }

    /// Ligne de base de la PREMIÈRE ligne (ascendante de la police, Parley), depuis le milieu du
    /// bloc que mesure `measure_text`, en pixels à l'échelle 1, positive vers le bas. Sert à
    /// l'alignement « ligne de base » de l'autolayout (0.6-G).
    pub fn measure_baseline(&mut self, text: &str, style: &TextStyle) -> f32 {
        let shown = displayed_text(text, style);
        let prepared = self.prepare(&shown, style, 1.0, false);
        let canvas = canvas(&prepared, style, &AnimatorExtent::default(), None, 1.0);
        let top = canvas.origin.translation().y as f32;
        top + prepared.first_baseline - f32::from(canvas.height) / 2.0
    }

    /// Taille du calque d'un texte avec ses animateurs (marge fixe) et son tracé : c'est
    /// exactement la taille de l'image que dessine `render_text`.
    pub fn measure_text_with(
        &mut self,
        text: &str,
        style: &TextStyle,
        extent: AnimatorExtent,
        path: Option<&PathFrame>,
    ) -> (f32, f32) {
        let shown = displayed_text(text, style);
        let fine = extent != AnimatorExtent::default() || path.is_some();
        let prepared = self.prepare(&shown, style, 1.0, fine);
        let polyline = path.map(|p| Polyline::new(&p.points, p.closed, 1.0));
        let canvas = canvas(&prepared, style, &extent, polyline.as_ref(), 1.0);
        (f32::from(canvas.width), f32::from(canvas.height))
    }

    /// Dessine un texte. Le résultat est centré sur le centre du bloc de texte (ou sur
    /// l'origine du tracé) : la position du clip est celle de ce centre.
    pub fn render_text(&mut self, request: &TextRequest) -> Raster {
        let style = request.style;
        let scale = request.scale.max(0.01);
        let shown = displayed_text(request.text, style);
        let fine = !request.animators.is_empty()
            || request.path.is_some()
            || request.extent != AnimatorExtent::default();
        let prepared = self.prepare(&shown, style, scale, fine);
        let polyline = request
            .path
            .map(|p| Polyline::new(&p.points, p.closed, scale));
        let canvas = canvas(&prepared, style, &request.extent, polyline.as_ref(), scale);
        let (width, height, origin) = (canvas.width, canvas.height, canvas.origin);
        let look = |unit: usize| request.looks.get(unit).copied().unwrap_or(UnitLook::SHOWN);

        // Animateurs (0.3) : état de chaque lettre ; puis placement sur le tracé.
        let states = if fine {
            animate(&prepared, request.animators, style.align, scale)
        } else {
            Vec::new()
        };
        let state = |letter: usize| states.get(letter).copied().unwrap_or(LetterState::REST);
        let places: Vec<Affine> = match (&polyline, request.path) {
            (Some(line), Some(path)) => {
                path_places(&prepared, &states, line, path.offset * scale, style.align)
            }
            _ => Vec::new(),
        };
        let place =
            |letter: usize| origin * places.get(letter).copied().unwrap_or(Affine::IDENTITY);

        // Une unité de révélation : transformation autour de son centre (échelle, décalage).
        let unit_transform = |unit: usize| -> Affine {
            let l = look(unit);
            let Some(b) = prepared.units.get(unit).filter(|b| !b.is_empty()) else {
                return Affine::IDENTITY;
            };
            let (cx, cy) = b.center();
            let (dx, dy) = (
                f64::from(l.offset[0] * scale),
                f64::from(l.offset[1] * scale),
            );
            Affine::translate((cx + dx, cy + dy))
                * Affine::scale(f64::from(l.scale.max(0.0)))
                * Affine::translate((-cx, -cy))
        };
        // Transformation complète d'un groupe : tracé, révélation, animateurs.
        let transforms: Vec<Affine> = prepared
            .groups
            .iter()
            .map(|g| place(g.letter) * unit_transform(g.unit) * state(g.letter).transform)
            .collect();
        let opacities: Vec<f32> = prepared
            .groups
            .iter()
            .map(|g| look(g.unit).opacity * state(g.letter).opacity)
            .collect();
        // Une lettre floue est dessinée à part, dans son propre calque filtré.
        let blurred = |g: usize| state(prepared.groups[g].letter).blur > 0.05;

        let ctx = context_of(&mut self.context, width, height);

        // 1. Fond : une boîte derrière tout le texte, ou une pastille par ligne (pas sur un tracé).
        let bg = &style.background;
        if bg.enabled
            && polyline.is_none()
            && let Some(color) = parse_color(&bg.color)
            && !prepared.lines.is_empty()
        {
            ctx.set_transform(origin);
            ctx.set_paint(rgba(color, 1.0));
            let p = f64::from(bg.padding * scale);
            match bg.shape {
                BackgroundShape::Box => {
                    let mut all = Bounds::EMPTY;
                    for line in &prepared.lines {
                        all.union(line);
                    }
                    let r = f64::from(bg.corner_radius * scale);
                    ctx.fill_path(&rounded(all, p, r).to_path(0.1));
                }
                BackgroundShape::Pill => {
                    for line in prepared.lines.iter().filter(|l| !l.is_empty()) {
                        let r = f64::from(line.y1 - line.y0) / 2.0 + p;
                        ctx.fill_path(&rounded(*line, p, r).to_path(0.1));
                    }
                }
                // Un rectangle arrondi par ligne (sous-titre « surligné » : chaque ligne a son fond).
                BackgroundShape::Line => {
                    let r = f64::from(bg.corner_radius * scale);
                    for line in prepared.lines.iter().filter(|l| !l.is_empty()) {
                        ctx.fill_path(&rounded(*line, p, r).to_path(0.1));
                    }
                }
                // Une pastille par mot (banque de mots façon bouton d'application).
                BackgroundShape::Word => {
                    let r = f64::from(bg.corner_radius * scale);
                    for word in word_bounds(&prepared) {
                        ctx.fill_path(&rounded(word, p, r).to_path(0.1));
                    }
                }
            }
        }

        // Contours, du plus intérieur au plus extérieur : rayon extérieur de chacun.
        let strokes = stroke_rings(style, scale);
        let outer = strokes.last().map_or(0.0, |s| s.0);
        // Silhouette (contours compris) d'un texte, pour le halo et l'ombre.
        let silhouette = |ctx: &mut RenderContext, resources: &mut Resources, color: [u8; 4]| {
            for (g, group) in prepared.groups.iter().enumerate() {
                if opacities[g] <= 0.0 || blurred(g) {
                    continue;
                }
                ctx.set_transform(transforms[g]);
                ctx.set_paint(rgba(color, opacities[g]));
                if outer > 0.0 {
                    ctx.set_stroke(Stroke::new(f64::from(outer * 2.0)).with_join(Join::Round));
                    draw_glyphs(ctx, resources, group, false);
                }
                draw_glyphs(ctx, resources, group, true);
            }
        };

        // 3. Halo, puis 4. ombres portées : un filtre (flou gaussien du canal alpha) sur la
        // silhouette, dessiné SOUS les lettres. Les ombres supplémentaires passent dessous.
        let glow = &style.glow;
        if glow.enabled
            && let Some(color) = parse_color(&glow.color)
        {
            ctx.push_filter_layer(Filter::from_primitive(FilterPrimitive::DropShadowOnly {
                dx: 0.0,
                dy: 0.0,
                std_deviation: glow.radius * scale / 2.0,
                color: rgba(color, 1.0),
                edge_mode: EdgeMode::None,
            }));
            silhouette(ctx, &mut self.resources, [0, 0, 0, 255]);
            ctx.pop_layer();
        }
        for shadow in shadows(style).into_iter().rev() {
            let Some(color) = parse_color(&shadow.color) else {
                continue;
            };
            ctx.push_filter_layer(Filter::from_primitive(FilterPrimitive::DropShadowOnly {
                dx: shadow.offset.x * scale,
                dy: shadow.offset.y * scale,
                std_deviation: shadow.blur * scale / 2.0,
                color: rgba(color, 1.0),
                edge_mode: EdgeMode::None,
            }));
            silhouette(ctx, &mut self.resources, [0, 0, 0, 255]);
            ctx.pop_layer();
        }

        // 5. Contours : un trait de deux fois le rayon, dont la moitié intérieure est recouverte
        // par le contour suivant ou le remplissage. Du plus extérieur au plus intérieur, tous
        // avant tous les remplissages : en mode lettre, un contour ne mord pas sur la lettre d'avant.
        for &(radius, color) in strokes.iter().rev() {
            ctx.set_stroke(Stroke::new(f64::from(radius * 2.0)).with_join(Join::Round));
            for (g, group) in prepared.groups.iter().enumerate() {
                if opacities[g] <= 0.0 || blurred(g) {
                    continue;
                }
                ctx.set_transform(transforms[g]);
                ctx.set_paint(rgba(color, opacities[g]));
                draw_glyphs(ctx, &mut self.resources, group, false);
            }
        }

        // 6. Remplissage (couleur, dégradé sur tout le bloc, ou couleur propre à l'unité), puis
        // la couleur d'un animateur mêlée par-dessus.
        let gradient = match &style.fill {
            Paint::LinearGradient { from, to, angle } => Some((
                parse_color(from).unwrap_or([255; 4]),
                parse_color(to).unwrap_or([255; 4]),
                *angle,
            )),
            Paint::Solid { .. } => None,
        };
        let solid = match &style.fill {
            Paint::Solid { color } => parse_color(color).unwrap_or([255; 4]),
            Paint::LinearGradient { .. } => [255; 4],
        };
        let fill_group = |ctx: &mut RenderContext, resources: &mut Resources, g: usize| {
            let group = &prepared.groups[g];
            let opacity = opacities[g];
            let transform = transforms[g];
            ctx.set_transform(transform);
            match gradient {
                Some((from, to, angle)) => {
                    // Le dégradé couvre tout le bloc, en coordonnées du texte (pas de l'unité).
                    let (p0, p1) = gradient_line(prepared.width, prepared.height, angle);
                    let gradient = Gradient::new_linear(p0, p1)
                        .with_stops([rgba(from, opacity), rgba(to, opacity)].as_slice());
                    ctx.set_paint_transform(transform.inverse() * place(group.letter));
                    ctx.set_paint(gradient);
                }
                None => ctx.set_paint(rgba(solid, opacity)),
            }
            draw_glyphs(ctx, resources, group, true);
            ctx.reset_paint_transform();
            if let Some((color, part)) = state(group.letter).fill {
                ctx.set_paint(rgba(color, opacity * part));
                draw_glyphs(ctx, resources, group, true);
            }
        };
        for (g, _) in prepared.groups.iter().enumerate() {
            if opacities[g] > 0.0 && !blurred(g) {
                fill_group(ctx, &mut self.resources, g);
            }
        }

        // 6 bis. Lettres floues (animateurs) : contours et remplissage dans un calque filtré
        // limité à la lettre (plus sa traîne de flou), pour ne pas flouter toute l'image.
        for (g, group) in prepared.groups.iter().enumerate() {
            if opacities[g] <= 0.0 || !blurred(g) {
                continue;
            }
            let sigma = state(group.letter).blur;
            let reach = f64::from(sigma * 3.0 + outer) + f64::from(style.font_size * scale);
            let Some(b) = prepared.letters.get(group.letter).map(|l| l.bounds) else {
                continue;
            };
            let area = device_box(transforms[g], b, reach);
            ctx.set_transform(Affine::IDENTITY);
            ctx.push_layer(
                Some(&area.to_path(0.1)),
                None,
                None,
                None,
                Some(Filter::from_primitive(FilterPrimitive::GaussianBlur {
                    std_deviation_x: sigma,
                    std_deviation_y: sigma,
                    edge_mode: EdgeMode::None,
                })),
            );
            for &(radius, color) in strokes.iter().rev() {
                ctx.set_stroke(Stroke::new(f64::from(radius * 2.0)).with_join(Join::Round));
                ctx.set_transform(transforms[g]);
                ctx.set_paint(rgba(color, opacities[g]));
                draw_glyphs(ctx, &mut self.resources, group, false);
            }
            fill_group(ctx, &mut self.resources, g);
            ctx.pop_layer();
        }

        let mut pixmap = Pixmap::new(width, height);
        ctx.flush();
        ctx.render(&mut pixmap, &mut self.resources);
        Raster::from_pixmap(pixmap, scale)
    }
}

/// Contours actifs, du plus intérieur au plus extérieur : (rayon extérieur cumulé, couleur),
/// en pixels de rastérisation. Le contour principal d'abord, puis les supplémentaires.
fn stroke_rings(style: &TextStyle, scale: f32) -> Vec<(f32, [u8; 4])> {
    let mut rings = Vec::new();
    let mut radius = 0.0;
    let list = std::iter::once(&style.stroke).chain(style.extra_strokes.iter());
    for stroke in list.filter(|s| s.enabled && s.width > 0.0) {
        radius += stroke.width * scale;
        if let Some(color) = parse_color(&stroke.color) {
            rings.push((radius, color));
        }
    }
    rings
}

/// Ombres actives : la principale, puis les supplémentaires (dessinées dessous).
fn shadows(style: &TextStyle) -> Vec<&ShadowStyle> {
    std::iter::once(&style.shadow)
        .chain(style.extra_shadows.iter())
        .filter(|s| s.enabled)
        .collect()
}

/// Largeur totale des contours actifs, en pixels de séquence.
fn total_stroke(style: &TextStyle) -> f32 {
    std::iter::once(&style.stroke)
        .chain(style.extra_strokes.iter())
        .filter(|s: &&StrokeStyle| s.enabled)
        .map(|s| s.width.max(0.0))
        .sum()
}

/// Rectangle (pixels de l'image) qui contient une lettre transformée, élargi de `reach`.
fn device_box(transform: Affine, b: Bounds, reach: f64) -> Rect {
    let corners = [
        Point::new(f64::from(b.x0), f64::from(b.y0)),
        Point::new(f64::from(b.x1), f64::from(b.y0)),
        Point::new(f64::from(b.x1), f64::from(b.y1)),
        Point::new(f64::from(b.x0), f64::from(b.y1)),
    ];
    let mut out = Rect::new(f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for c in corners {
        let p = transform * c;
        out = Rect::new(
            out.x0.min(p.x),
            out.y0.min(p.y),
            out.x1.max(p.x),
            out.y1.max(p.y),
        );
    }
    out.inflate(reach, reach)
}

/// Applique les animateurs : sélection de chaque lettre (par lettre, mot ou ligne), puis
/// interlettrage, décalage, échelle et rotation autour du centre de l'unité, opacité, flou,
/// couleur. Les animateurs s'empilent dans l'ordre de la liste.
fn animate(
    prepared: &Prepared,
    animators: &[AnimatorFrame],
    align: TextAlign,
    scale: f32,
) -> Vec<LetterState> {
    let letters = &prepared.letters;
    let mut states = vec![LetterState::REST; letters.len()];
    let unit_of = |unit: AnimatorUnit, i: usize| match unit {
        AnimatorUnit::Letter => i,
        AnimatorUnit::Word => letters[i].word,
        AnimatorUnit::Line => letters[i].line,
    };
    let count = |unit: AnimatorUnit| match unit {
        AnimatorUnit::Letter => letters.len(),
        AnimatorUnit::Word => prepared.words,
        AnimatorUnit::Line => prepared.lines.len(),
    };
    // Part de sélection (× intensité) de chaque unité, par animateur.
    let selections: Vec<Vec<f32>> = animators
        .iter()
        .map(|a| {
            selection(a, count(a.unit))
                .into_iter()
                .map(|s| s * a.amount)
                .collect()
        })
        .collect();
    let selected = |k: usize, i: usize| -> f32 {
        let unit = unit_of(animators[k].unit, i);
        selections[k].get(unit).copied().unwrap_or(0.0)
    };

    // Interlettrage : chaque lettre pousse les suivantes de sa ligne, puis la ligne est
    // recalée selon l'alignement (un texte centré reste centré).
    let mut pushed = vec![0.0_f32; prepared.lines.len()];
    // Décalage de la dernière lettre de chaque ligne : ce dont la ligne s'allonge (ce que
    // pousse la dernière lettre ne compte pas, rien ne la suit).
    let mut spans = vec![0.0_f32; prepared.lines.len()];
    // Un MOT agrandi (mot actif d'un sous-titre karaoké, emphase) grandit autour de son centre :
    // sans place faite, il mangeait l'espace de ses voisins (« TONMODÈLE. » à l'export). Il
    // pousse donc les mots suivants de sa croissance, et se décale lui-même de la moitié.
    let mut word_box = vec![Bounds::EMPTY; prepared.words];
    for letter in letters {
        if let Some(w) = word_box.get_mut(letter.word) {
            w.union(&letter.bounds);
        }
    }
    let growth: Vec<f32> = (0..prepared.words)
        .map(|w| {
            let width = (word_box[w].x1 - word_box[w].x0).max(0.0);
            let grown: f32 = animators
                .iter()
                .zip(&selections)
                .filter(|(a, _)| a.unit == AnimatorUnit::Word && a.scale > 1.0)
                .map(|(a, sel)| (a.scale - 1.0) * sel.get(w).copied().unwrap_or(0.0))
                .sum();
            grown * width
        })
        .collect();
    for i in 0..letters.len() {
        let extra: f32 = (0..animators.len())
            .map(|k| animators[k].tracking * scale * selected(k, i))
            .sum();
        let line = letters[i].line;
        let word = letters[i].word;
        // Première lettre d'un mot : la croissance du mot d'avant (même ligne) est passée.
        let starts_word = i == 0 || letters[i - 1].word != word || letters[i - 1].line != line;
        let before = if starts_word && i > 0 && letters[i - 1].line == line {
            growth.get(letters[i - 1].word).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        let own = growth.get(word).copied().unwrap_or(0.0) / 2.0;
        if let (Some(total), Some(span)) = (pushed.get_mut(line), spans.get_mut(line)) {
            *total += before;
            states[i].shift = *total + own;
            *span = *total + own * 2.0;
            *total += extra;
        }
    }
    let factor = match align {
        TextAlign::Left => 0.0,
        TextAlign::Center => 0.5,
        TextAlign::Right => 1.0,
    };
    for (i, letter) in letters.iter().enumerate() {
        let span = spans.get(letter.line).copied().unwrap_or(0.0);
        states[i].shift -= span * factor;
    }
    // Boîtes décalées : centres des lettres, mots et lignes.
    let shifted: Vec<Bounds> = letters
        .iter()
        .zip(&states)
        .map(|(l, s)| l.bounds.shifted(s.shift))
        .collect();
    let mut words = vec![Bounds::EMPTY; prepared.words];
    let mut lines = vec![Bounds::EMPTY; prepared.lines.len()];
    for (letter, b) in letters.iter().zip(&shifted) {
        if let Some(w) = words.get_mut(letter.word) {
            w.union(b);
        }
        if let Some(l) = lines.get_mut(letter.line) {
            l.union(b);
        }
    }

    for (i, state) in states.iter_mut().enumerate() {
        let mut transform = Affine::translate((f64::from(state.shift), 0.0));
        for (k, a) in animators.iter().enumerate() {
            let s = selected(k, i);
            if s <= 0.0 {
                continue;
            }
            let center = match a.unit {
                AnimatorUnit::Letter => shifted[i].center(),
                AnimatorUnit::Word => words[letters[i].word].center(),
                AnimatorUnit::Line => lines[letters[i].line].center(),
            };
            let factor = 1.0 + (a.scale - 1.0) * s;
            let (cx, cy) = center;
            let (dx, dy) = (
                f64::from(a.position.x * scale * s),
                f64::from(a.position.y * scale * s),
            );
            let step = Affine::translate((cx + dx, cy + dy))
                * Affine::rotate(f64::from(a.rotation * s).to_radians())
                * Affine::scale(f64::from(factor.max(0.0)))
                * Affine::translate((-cx, -cy));
            transform = step * transform;
            state.opacity *= 1.0 + (a.opacity - 1.0) * s;
            // Écart type = moitié du rayon demandé, comme le halo et l'ombre.
            state.blur += a.blur * scale * s / 2.0;
            if let Some(color) = a.fill {
                state.fill = Some(match state.fill {
                    None => (color, s),
                    Some((previous, part)) => (mix(previous, color, s), part + s * (1.0 - part)),
                });
            }
        }
        state.transform = transform;
    }
    states
}

fn mix(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let t = t.clamp(0.0, 1.0);
    let channel =
        |i: usize| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8;
    [channel(0), channel(1), channel(2), channel(3)]
}

/// Placement de chaque lettre sur le tracé (repère : origine du tracé = centre du clip) : le
/// centre de la lettre va à sa distance le long du tracé, tourné selon la tangente ; la ligne de
/// base de la première ligne suit le tracé, les lignes suivantes passent dessous.
fn path_places(
    prepared: &Prepared,
    states: &[LetterState],
    line: &Polyline,
    offset: f32,
    align: TextAlign,
) -> Vec<Affine> {
    let length = line.length();
    prepared
        .letters
        .iter()
        .enumerate()
        .map(|(i, letter)| {
            let shift = states.get(i).map_or(0.0, |s| s.shift);
            let row = prepared
                .lines
                .get(letter.line)
                .copied()
                .unwrap_or(letter.bounds);
            let width = f64::from(row.x1 - row.x0);
            let start = match align {
                TextAlign::Left => 0.0,
                TextAlign::Center => (length - width) / 2.0,
                TextAlign::Right => length - width,
            };
            let (cx, _) = letter.bounds.shifted(shift).center();
            let along = start + f64::from(offset) + (cx - f64::from(row.x0));
            let (point, angle) = line.at(along);
            Affine::translate((point.x, point.y))
                * Affine::rotate(angle)
                * Affine::translate((-cx, -f64::from(prepared.first_baseline)))
        })
        .collect()
}

/// Taille du calque et repère. Elle ne dépend que du style, de la marge des animateurs et du
/// tracé : une animation ne change ni la taille ni le centre.
fn canvas(
    prepared: &Prepared,
    style: &TextStyle,
    extent: &AnimatorExtent,
    polyline: Option<&Polyline>,
    scale: f32,
) -> Canvas {
    let pad = padding(style, scale);
    let extra = animator_margin(prepared, extent, scale);
    match polyline {
        None => {
            let (px, py) = (pad[0] + extra[0], pad[1] + extra[1]);
            Canvas {
                width: (prepared.width + 2.0 * px).ceil().max(1.0) as u16,
                height: (prepared.height + 2.0 * py).ceil().max(1.0) as u16,
                origin: Affine::translate((f64::from(px), f64::from(py))),
            }
        }
        Some(line) => {
            // Centré sur l'origine du tracé : la moitié la plus large de chaque côté, plus la
            // hauteur du texte (au-dessus et au-dessous du tracé) et les marges.
            let (x0, y0, x1, y1) = line.bounds();
            let reach = f64::from(prepared.height + style.font_size * scale);
            let half_w = x0.abs().max(x1.abs()) + reach + f64::from(pad[0] + extra[0]);
            let half_h = y0.abs().max(y1.abs()) + reach + f64::from(pad[1] + extra[1]);
            let (half_w, half_h) = (half_w.min(16_000.0), half_h.min(16_000.0));
            Canvas {
                width: (half_w * 2.0).ceil().max(1.0) as u16,
                height: (half_h * 2.0).ceil().max(1.0) as u16,
                origin: Affine::translate((half_w.ceil(), half_h.ceil())),
            }
        }
    }
}

/// Marge due aux animateurs (pixels de rastérisation), par axe.
fn animator_margin(prepared: &Prepared, extent: &AnimatorExtent, scale: f32) -> [f32; 2] {
    // Demi-diagonale de la plus grande unité qui tourne ou grossit (pixels de rastérisation).
    let radius = |b: &Bounds| {
        if b.is_empty() {
            0.0
        } else {
            (b.x1 - b.x0).hypot(b.y1 - b.y0) / 2.0
        }
    };
    let largest = match extent.turning_unit {
        AnimatorUnit::Letter => prepared
            .letters
            .iter()
            .map(|l| radius(&l.bounds))
            .fold(0.0, f32::max),
        AnimatorUnit::Word => {
            let mut words = vec![Bounds::EMPTY; prepared.words];
            for l in &prepared.letters {
                if let Some(w) = words.get_mut(l.word) {
                    w.union(&l.bounds);
                }
            }
            words.iter().map(radius).fold(0.0, f32::max)
        }
        AnimatorUnit::Line => prepared.lines.iter().map(radius).fold(0.0, f32::max),
    };
    let blur = extent.blur * 1.5;
    let grow = (extent.scale - 1.0).max(0.0) * largest / scale;
    let turn = if extent.rotates { largest / scale } else { 0.0 };
    let tracking = extent.tracking * prepared.letters.len() as f32;
    [
        (extent.offset[0] + blur + grow + turn + tracking) * scale,
        (extent.offset[1] + blur + grow + turn) * scale,
    ]
}

/// Contexte de dessin à la bonne taille (réutilisé tant que la taille ne change pas).
/// Fonction libre (pas une méthode) : elle n'emprunte que le champ `context`, ce qui laisse
/// `resources` utilisable en même temps.
pub(crate) fn context_of(
    slot: &mut Option<RenderContext>,
    width: u16,
    height: u16,
) -> &mut RenderContext {
    let context = slot.get_or_insert_with(|| {
        RenderContext::new_with(
            width,
            height,
            RenderSettings {
                // Pas de fils supplémentaires : les filtres (ombre, halo) l'exigent, et
                // un dessin mono-fil est le même d'une exécution à l'autre.
                num_threads: 0,
                ..Default::default()
            },
        )
    });
    if context.width() != width || context.height() != height {
        context.reset_and_resize(width, height);
    } else {
        context.reset();
    }
    context
}

impl Renderer {
    /// Met le texte en page à l'échelle `scale` et range ses glyphes par unité de révélation,
    /// ou par lettre si `by_letter` (animateurs, tracé).
    fn prepare(&mut self, shown: &str, style: &TextStyle, scale: f32, by_letter: bool) -> Prepared {
        let units = unit_ranges(shown, style.reveal_unit);
        let letter_ranges = unit_ranges(shown, RevealUnit::Letter);
        let word_ranges = unit_ranges(shown, RevealUnit::Word);
        let layout = self.layout_text(shown, style, scale);
        let mut groups: Vec<GlyphGroup> = Vec::new();
        let mut unit_bounds = vec![Bounds::EMPTY; units.len()];
        let mut letters: Vec<Letter> = letter_ranges
            .iter()
            .map(|r| Letter {
                bounds: Bounds::EMPTY,
                word: unit_of(&word_ranges, r.start).unwrap_or(0),
                line: 0,
            })
            .collect();
        let mut lines = Vec::new();
        let mut first_baseline = None;
        for (line_index, line) in layout.lines().enumerate() {
            let metrics = line.metrics();
            let (top, bottom) = (metrics.block_min_coord, metrics.block_max_coord);
            if first_baseline.is_none() {
                first_baseline = Some(metrics.baseline);
            }
            let mut line_bounds = Bounds::EMPTY;
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else {
                    continue;
                };
                // Unité et lettre de chaque glyphe : on parcourt les « clusters » (groupes de
                // caractères qui donnent un ou plusieurs glyphes) dans le même ordre que les glyphes.
                let mut glyph_units: Vec<Option<(usize, usize)>> = Vec::new();
                for cluster in run.run().visual_clusters() {
                    let start = cluster.text_range().start;
                    let found = unit_of(&units, start).zip(unit_of(&letter_ranges, start));
                    for _ in cluster.glyphs() {
                        glyph_units.push(found);
                    }
                }
                let font = run.run().font().clone();
                let size = run.run().font_size();
                let coords: Vec<i16> = run
                    .run()
                    .normalized_coords()
                    .iter()
                    .map(|c| c.to_bits())
                    .collect();
                for (index, glyph) in run.positioned_glyphs().enumerate() {
                    let Some((unit, letter)) = glyph_units.get(index).copied().flatten() else {
                        continue; // espace : rien à dessiner
                    };
                    let (x0, x1) = (glyph.x, glyph.x + glyph.advance);
                    unit_bounds[unit].add(x0, top, x1, bottom);
                    line_bounds.add(x0, top, x1, bottom);
                    if let Some(l) = letters.get_mut(letter) {
                        l.bounds.add(x0, top, x1, bottom);
                        l.line = line_index;
                    }
                    let same = groups.last().is_some_and(|g| {
                        g.unit == unit
                            && (!by_letter || g.letter == letter)
                            && g.font == font
                            && g.size == size
                    });
                    if !same {
                        groups.push(GlyphGroup {
                            font: font.clone(),
                            size,
                            coords: coords.clone(),
                            unit,
                            letter,
                            glyphs: Vec::new(),
                        });
                    }
                    if let Some(group) = groups.last_mut() {
                        group.glyphs.push(Glyph {
                            id: glyph.id,
                            x: glyph.x,
                            y: glyph.y,
                        });
                    }
                }
            }
            lines.push(line_bounds);
        }
        Prepared {
            groups,
            units: unit_bounds,
            letters,
            words: word_ranges.len(),
            lines,
            first_baseline: first_baseline.unwrap_or(0.0),
            width: layout.width().max(1.0),
            height: layout.height().max(1.0),
        }
    }

    fn layout_text(&mut self, shown: &str, style: &TextStyle, scale: f32) -> Layout<()> {
        // Les tailles sont multipliées ici (et pas par l'échelle d'affichage de Parley) : tout
        // est en pixels de rastérisation.
        let mut builder = self
            .layout
            .ranged_builder(&mut self.fonts.context, shown, 1.0, true);
        builder.push_default(StyleProperty::FontFamily(font_stack(&style.font_family)));
        builder.push_default(StyleProperty::FontSize(style.font_size * scale));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(f32::from(
            style.font_weight,
        ))));
        if style.italic {
            builder.push_default(StyleProperty::FontStyle(FontStyle::Italic));
        }
        builder.push_default(StyleProperty::LetterSpacing(style.letter_spacing * scale));
        builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
            style.line_height,
        )));
        let mut layout = builder.build(shown);
        let max_width = (style.max_width > 0.0).then_some(style.max_width * scale);
        layout.break_all_lines(max_width);
        // Parley aligne dans la largeur demandée : un texte plus court que `max_width` serait
        // décalé (centré dans `max_width`) alors que le calque n'a que la largeur du texte. On
        // aligne donc dans la largeur réelle du bloc (les coupures de lignes ne changent pas).
        let content = layout.width().ceil() + 1.0;
        let max_width = max_width.map(|m| m.min(content));
        let alignment = match style.align {
            TextAlign::Left => Alignment::Left,
            TextAlign::Center => Alignment::Center,
            TextAlign::Right => Alignment::Right,
        };
        layout.set_alignment(alignment, AlignmentOptions::default());
        // L'alignement s'applique au prochain calcul des lignes.
        layout.break_all_lines(max_width);
        layout
    }
}

/// Police demandée, puis la police emoji du système (un emoji tapé dans un titre s'affiche),
/// puis la police d'interface. « emoji » seul désigne la police emoji du système.
fn font_stack(family: &str) -> FontFamily<'static> {
    let mut list = Vec::new();
    if !family.eq_ignore_ascii_case("emoji") {
        list.push(FontFamilyName::Named(Cow::Owned(family.to_owned())));
    }
    list.push(FontFamilyName::Generic(GenericFamily::Emoji));
    list.push(FontFamilyName::Generic(GenericFamily::SystemUi));
    FontFamily::List(Cow::Owned(list))
}

/// Unité (index dans `units`, triées et disjointes) qui contient l'octet `byte`.
fn unit_of(units: &[Range<usize>], byte: usize) -> Option<usize> {
    // Recherche dichotomique : première plage qui finit après `byte`.
    let i = units.partition_point(|r| r.end <= byte);
    units.get(i).filter(|r| r.contains(&byte)).map(|_| i)
}

/// Marge autour du bloc de texte (pixels de rastérisation) : contours, ombres, halo, fond, et
/// la place d'une unité qui grossit ou glisse pendant son animation. Elle ne dépend que du
/// style : la taille du calque ne change pas pendant l'animation (son centre reste fixe).
fn padding(style: &TextStyle, scale: f32) -> [f32; 2] {
    let stroke = total_stroke(style);
    let mut shadow = [0.0_f32, 0.0_f32];
    for s in shadows(style) {
        shadow[0] = shadow[0].max(s.offset.x.abs() + s.blur * 1.5);
        shadow[1] = shadow[1].max(s.offset.y.abs() + s.blur * 1.5);
    }
    let glow = if style.glow.enabled {
        style.glow.radius * 1.5
    } else {
        0.0
    };
    let background = if style.background.enabled {
        style.background.padding
    } else {
        0.0
    };
    // Pop à 115 % et glisse de 0,4 em : un quart de corps suffit autour du bloc.
    let motion = style.font_size * 0.4;
    let base = stroke + glow + background + motion;
    [(base + shadow[0]) * scale, (base + shadow[1]) * scale]
}

/// Boîte de chaque mot (union de ses lettres), dans l'ordre du texte ; un mot sans lettre
/// dessinée est sauté. Un mot coupé sur deux lignes donne une boîte par ligne.
fn word_bounds(prepared: &Prepared) -> Vec<Bounds> {
    let mut words: Vec<(usize, usize, Bounds)> = Vec::new();
    for letter in prepared.letters.iter().filter(|l| !l.bounds.is_empty()) {
        match words.last_mut() {
            Some((word, line, b)) if *word == letter.word && *line == letter.line => {
                b.union(&letter.bounds);
            }
            _ => words.push((letter.word, letter.line, letter.bounds)),
        }
    }
    words.into_iter().map(|(_, _, b)| b).collect()
}

fn rounded(b: Bounds, pad: f64, radius: f64) -> RoundedRect {
    let rect = Rect::new(
        f64::from(b.x0) - pad,
        f64::from(b.y0) - pad,
        f64::from(b.x1) + pad,
        f64::from(b.y1) + pad,
    );
    let max = rect.width().min(rect.height()) / 2.0;
    RoundedRect::from_rect(rect, radius.min(max).max(0.0))
}

/// Extrémités d'un dégradé linéaire d'angle `angle` (degrés, 0 = vers la droite) qui couvre
/// un bloc `width × height`.
fn gradient_line(width: f32, height: f32, angle: f32) -> (Point, Point) {
    let (sin, cos) = f64::from(angle).to_radians().sin_cos();
    let (w, h) = (f64::from(width), f64::from(height));
    let half = (w * cos.abs() + h * sin.abs()) / 2.0;
    let (cx, cy) = (w / 2.0, h / 2.0);
    (
        Point::new(cx - cos * half, cy - sin * half),
        Point::new(cx + cos * half, cy + sin * half),
    )
}

pub(crate) fn rgba(color: [u8; 4], opacity: f32) -> AlphaColor<Srgb> {
    let alpha = f32::from(color[3]) / 255.0 * opacity.clamp(0.0, 1.0);
    AlphaColor::from_rgba8(color[0], color[1], color[2], 255).with_alpha(alpha)
}

fn draw_glyphs(ctx: &mut RenderContext, resources: &mut Resources, group: &GlyphGroup, fill: bool) {
    let run = ctx
        .glyph_run(resources, &group.font)
        .font_size(group.size)
        .normalized_coords(&group.coords)
        .hint(false);
    let glyphs = group.glyphs.iter().copied();
    // Un glyphe qui ne se dessine pas (police incomplète) n'empêche pas les autres.
    let result = if fill {
        run.fill_glyphs(glyphs)
    } else {
        run.stroke_glyphs(glyphs)
    };
    if let Err(e) = result {
        tracing::debug!(?e, "glyphe non dessiné");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_runs_of_non_space_characters() {
        let text = "Bonjour  le monde!";
        let words: Vec<&str> = unit_ranges(text, RevealUnit::Word)
            .into_iter()
            .map(|r| &text[r])
            .collect();
        assert_eq!(words, vec!["Bonjour", "le", "monde!"]);
        assert_eq!(unit_ranges("é a", RevealUnit::Letter).len(), 2);
    }

    #[test]
    fn the_unit_of_a_byte_is_found_among_sorted_ranges() {
        let units = unit_ranges("ab cd", RevealUnit::Word);
        assert_eq!(unit_of(&units, 0), Some(0));
        assert_eq!(unit_of(&units, 2), None);
        assert_eq!(unit_of(&units, 4), Some(1));
    }

    #[test]
    fn the_pop_goes_from_80_to_110_then_back_to_100_percent() {
        assert!((pop_scale(0.0) - 0.8).abs() < 1e-6);
        assert!((pop_scale(0.6) - 1.1).abs() < 1e-6);
        assert!((pop_scale(1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_word_not_yet_revealed_is_invisible() {
        let looks = reveal_looks(0.5, 4, RevealEffect::Fade, 100.0);
        assert_eq!(looks[0].opacity, 1.0);
        assert_eq!(looks[3].opacity, 0.0);
        let slide = effect_look(0.0, RevealEffect::Slide, 100.0);
        assert!(slide.offset[1] > 0.0);
    }
}
