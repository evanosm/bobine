//! Où poser un texte ou un dessin pour qu'il ne couvre JAMAIS un visage détecté et reste dans la
//! zone sûre du format (9:16 : 6 % sur les côtés, 8 % en haut, 20 % en bas, sous les boutons des
//! applications ; 16:9 : 5 % partout). Règle générale, pour tous les gabarits : la place voulue
//! par le gabarit si elle est libre, sinon au-dessus ou en dessous des visages selon la place
//! libre. Les tailles sont ESTIMÉES (pas de mesure de police ici) : largeur moyenne d'un signe.

use editor_core::Flicks;
use editor_core::groups::LayoutDirection;
use editor_core::model::{Animatable, Clip, ClipSource, Sequence};
use editor_core::shapes::ShapeGeometry;

/// Largeur moyenne d'un signe, en corps (un peu plus en capitales).
const CHAR_WIDTH: f64 = 0.6;
const UPPERCASE_WIDTH: f64 = 1.1;
/// Part de l'aire d'un visage qu'un calque peut toucher sans compter comme le couvrir.
const MAX_FACE_OVERLAP: f64 = 0.02;
/// Écart laissé entre un calque déplacé et les visages, en part de la hauteur du cadre.
const FACE_GAP: f64 = 0.02;

/// Une boîte à l'écran : centre et taille, pixels de séquence depuis le centre du cadre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn left(&self) -> f64 {
        self.x - self.w / 2.0
    }
    fn right(&self) -> f64 {
        self.x + self.w / 2.0
    }
    fn top(&self) -> f64 {
        self.y - self.h / 2.0
    }
    fn bottom(&self) -> f64 {
        self.y + self.h / 2.0
    }

    /// Part de l'aire de `self` couverte par `other` (0 à 1).
    fn covered_by(&self, other: &Rect) -> f64 {
        let w = (self.right().min(other.right()) - self.left().max(other.left())).max(0.0);
        let h = (self.bottom().min(other.bottom()) - self.top().max(other.top())).max(0.0);
        let area = self.w * self.h;
        if area <= 0.0 { 0.0 } else { w * h / area }
    }
}

/// Bords de la zone sûre `[gauche, haut, droite, bas]`, pixels depuis le centre.
pub fn safe_zone(width: f64, height: f64) -> [f64; 4] {
    let (left, right, top, bottom) = if height > width {
        (0.06, 0.06, 0.08, 0.20)
    } else {
        (0.05, 0.05, 0.05, 0.05)
    };
    [
        -width / 2.0 + left * width,
        -height / 2.0 + top * height,
        width / 2.0 - right * width,
        height / 2.0 - bottom * height,
    ]
}

/// Le centre le plus proche de `wanted` qui garde une boîte `size` dans la zone sûre (centrée
/// si elle est plus grande que la zone).
fn inside(zone: [f64; 4], size: (f64, f64), wanted: (f64, f64)) -> (f64, f64) {
    let axis = |lo: f64, hi: f64, half: f64, v: f64| {
        let (a, b) = (lo + half, hi - half);
        if a > b {
            (lo + hi) / 2.0
        } else {
            v.clamp(a, b)
        }
    };
    (
        axis(zone[0], zone[2], size.0 / 2.0, wanted.0),
        axis(zone[1], zone[3], size.1 / 2.0, wanted.1),
    )
}

/// Ce que couvre une boîte `size` centrée en `at` : la pire part d'un visage.
fn worst_cover(at: (f64, f64), size: (f64, f64), faces: &[Rect]) -> f64 {
    let rect = Rect {
        x: at.0,
        y: at.1,
        w: size.0,
        h: size.1,
    };
    faces
        .iter()
        .map(|f| f.covered_by(&rect))
        .fold(0.0, f64::max)
}

/// Le centre d'une boîte `size` voulue en `wanted` dans un cadre `frame` : dans la zone sûre, et
/// hors des visages `faces` (toutes les boîtes vues pendant que le calque se voit). Libre : la
/// place voulue. Sinon au-dessus ou en dessous des visages, au milieu de la place libre : du
/// côté voulu par le gabarit si la boîte y tient, sinon du côté qui a le plus de place ; à
/// défaut, à gauche ou à droite ; au pire, la place qui en couvre le moins.
pub fn clear_of_faces(
    frame: (f64, f64),
    wanted: (f64, f64),
    size: (f64, f64),
    faces: &[Rect],
) -> (f64, f64) {
    let zone = safe_zone(frame.0, frame.1);
    let start = inside(zone, size, wanted);
    if worst_cover(start, size, faces) <= MAX_FACE_OVERLAP {
        return start;
    }
    let gap = FACE_GAP * frame.1;
    // Les visages dans la bande verticale (puis horizontale) qu'occupe la boîte.
    let across: Vec<&Rect> = faces
        .iter()
        .filter(|f| {
            f.right() + gap > start.0 - size.0 / 2.0 && f.left() - gap < start.0 + size.0 / 2.0
        })
        .collect();
    let top = across.iter().map(|f| f.top()).fold(f64::MAX, f64::min) - gap;
    let bottom = across.iter().map(|f| f.bottom()).fold(f64::MIN, f64::max) + gap;
    let above = (start.0, (zone[1] + top) / 2.0);
    let below = (start.0, (bottom + zone[3]) / 2.0);
    let room_above = top - zone[1];
    let room_below = zone[3] - bottom;
    let wants_below = wanted.1 > (top + bottom) / 2.0;
    let vertical = match (room_above >= size.1, room_below >= size.1) {
        (true, true) if wants_below => vec![below, above],
        (true, true) => vec![above, below],
        (true, false) => vec![above, below],
        (false, true) => vec![below, above],
        (false, false) if room_above >= room_below => vec![above, below],
        (false, false) => vec![below, above],
    };
    let beside: Vec<&Rect> = faces
        .iter()
        .filter(|f| {
            f.bottom() + gap > start.1 - size.1 / 2.0 && f.top() - gap < start.1 + size.1 / 2.0
        })
        .collect();
    let left = beside.iter().map(|f| f.left()).fold(f64::MAX, f64::min) - gap;
    let right = beside.iter().map(|f| f.right()).fold(f64::MIN, f64::max) + gap;
    let sideways = [
        ((zone[0] + left) / 2.0, start.1),
        ((right + zone[2]) / 2.0, start.1),
    ];
    let candidates: Vec<(f64, f64)> = vertical
        .into_iter()
        .chain(sideways)
        .map(|c| inside(zone, size, c))
        .collect();
    candidates
        .iter()
        .find(|c| worst_cover(**c, size, faces) <= MAX_FACE_OVERLAP)
        .or_else(|| {
            candidates.iter().min_by(|a, b| {
                worst_cover(**a, size, faces).total_cmp(&worst_cover(**b, size, faces))
            })
        })
        .copied()
        .unwrap_or(start)
}

/// La taille estimée d'un calque posé par un effet (texte, forme, groupe), échelle comprise, en
/// pixels de séquence ; `None` si elle ne se devine pas.
pub fn layer_size(sequence: &Sequence, clip: &Clip, depth: usize) -> Option<(f64, f64)> {
    let local = Flicks::ZERO;
    let scale = f64::from(clip.props.transform.scale.value_at(local)).abs();
    let (w, h) = match &clip.source {
        ClipSource::Text(source) => {
            let style = &source.style;
            let size = f64::from(style.font_size);
            let widest = source
                .text
                .lines()
                .map(|l| l.chars().count())
                .max()
                .unwrap_or(0) as f64;
            let per_char = size
                * CHAR_WIDTH
                * if style.uppercase {
                    UPPERCASE_WIDTH
                } else {
                    1.0
                }
                + f64::from(style.letter_spacing);
            let mut width = widest * per_char;
            let mut lines = source.text.lines().count().max(1) as f64;
            let wrap = f64::from(style.max_width);
            if wrap > 0.0 && width > wrap {
                lines *= (width / wrap).ceil();
                width = wrap;
            }
            let pad = if style.background.enabled {
                f64::from(style.background.padding)
            } else {
                0.0
            };
            (
                width + 2.0 * pad,
                lines * size * f64::from(style.line_height) + 2.0 * pad,
            )
        }
        ClipSource::Shape(shape) => match &shape.geometry {
            ShapeGeometry::Rectangle { size, .. } | ShapeGeometry::Ellipse { size } => {
                let s = size.value_at(local);
                (f64::from(s.x), f64::from(s.y))
            }
            ShapeGeometry::Polygon { radius, .. } | ShapeGeometry::Star { radius, .. } => {
                let d = 2.0 * f64::from(radius.value_at(local));
                (d, d)
            }
            ShapeGeometry::Path { path } => {
                let path = path.value_at(local);
                let xs = path.points.iter().map(|p| f64::from(p.position.x));
                let ys = path.points.iter().map(|p| f64::from(p.position.y));
                let span = |v: Vec<f64>| {
                    v.iter().copied().fold(f64::MIN, f64::max)
                        - v.iter().copied().fold(f64::MAX, f64::min)
                };
                if path.points.is_empty() {
                    return None;
                }
                (span(xs.collect()), span(ys.collect()))
            }
        },
        ClipSource::Group(group) if depth < 4 => {
            let children: Vec<(Rect, Clip)> = sequence
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .filter(|c| c.props.parent.as_ref() == Some(&clip.id))
                .filter_map(|c| {
                    let (w, h) = layer_size(sequence, c, depth + 1)?;
                    let p = c.props.transform.position.value_at(local);
                    let rect = Rect {
                        x: f64::from(p.x),
                        y: f64::from(p.y),
                        w,
                        h,
                    };
                    Some((rect, c.clone()))
                })
                .collect();
            if children.is_empty() {
                return None;
            }
            match &group.layout {
                Some(layout) => {
                    let gap = f64::from(layout.gap.value_at(local));
                    let pad = &layout.padding;
                    let (pl, pr) = (
                        f64::from(pad.left.value_at(local)),
                        f64::from(pad.right.value_at(local)),
                    );
                    let (pt, pb) = (
                        f64::from(pad.top.value_at(local)),
                        f64::from(pad.bottom.value_at(local)),
                    );
                    let n = children.len() as f64;
                    let along = gap * (n - 1.0);
                    let widths = children.iter().map(|(r, _)| r.w);
                    let heights = children.iter().map(|(r, _)| r.h);
                    match layout.direction {
                        LayoutDirection::Column => (
                            widths.fold(0.0, f64::max) + pl + pr,
                            heights.sum::<f64>() + along + pt + pb,
                        ),
                        LayoutDirection::Row => (
                            widths.sum::<f64>() + along + pl + pr,
                            heights.fold(0.0, f64::max) + pt + pb,
                        ),
                    }
                }
                // Groupe libre (dessin) : les enfants gardent leurs positions.
                None => {
                    let rects: Vec<Rect> = children.iter().map(|(r, _)| *r).collect();
                    let left = rects.iter().map(Rect::left).fold(f64::MAX, f64::min);
                    let right = rects.iter().map(Rect::right).fold(f64::MIN, f64::max);
                    let top = rects.iter().map(Rect::top).fold(f64::MAX, f64::min);
                    let bottom = rects.iter().map(Rect::bottom).fold(f64::MIN, f64::max);
                    (right - left, bottom - top)
                }
            }
        }
        _ => return None,
    };
    Some((w * scale, h * scale))
}

/// La position fixe d'un calque (`None` si elle est animée : on ne la déplace pas).
pub fn fixed_position(clip: &Clip) -> Option<(f64, f64)> {
    match &clip.props.transform.position {
        Animatable::Static(p) => Some((f64::from(p.x), f64::from(p.y))),
        Animatable::Keyframed(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORTRAIT: (f64, f64) = (1080.0, 1920.0);

    #[test]
    fn a_free_place_is_kept_and_only_pulled_into_the_safe_zone() {
        assert_eq!(
            clear_of_faces(PORTRAIT, (0.0, 0.0), (400.0, 100.0), &[]),
            (0.0, 0.0)
        );
        // Trop bas : remonte au-dessus des 20 % du bas.
        let (_, y) = clear_of_faces(PORTRAIT, (0.0, 900.0), (400.0, 100.0), &[]);
        assert_eq!(y, 960.0 - 0.20 * 1920.0 - 50.0);
    }

    #[test]
    fn a_box_on_a_face_goes_above_or_below_where_there_is_room() {
        // Un visage haut dans le cadre : la place libre est dessous.
        let face = Rect {
            x: 0.0,
            y: -500.0,
            w: 200.0,
            h: 260.0,
        };
        let (x, y) = clear_of_faces(PORTRAIT, (0.0, -480.0), (700.0, 200.0), &[face]);
        assert_eq!(x, 0.0);
        assert!(y - 100.0 > face.bottom(), "{y}");
        assert!(y + 100.0 <= 960.0 - 0.20 * 1920.0);
    }
}
