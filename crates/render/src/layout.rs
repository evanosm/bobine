//! Calculs de placement, sans GPU : testables partout.

/// Rectangle en pixels physiques de la fenêtre (origine en haut à gauche).
/// La conversion depuis les pixels CSS de l'UI se fait dans `editor-app`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ViewportRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ViewportRect {
    pub fn is_empty(&self) -> bool {
        self.width < 1.0 || self.height < 1.0
    }

    /// Restreint le rectangle à la surface (wgpu refuse un viewport qui en déborde).
    pub fn clamp_to(&self, surface_width: u32, surface_height: u32) -> ViewportRect {
        let (sw, sh) = (surface_width as f32, surface_height as f32);
        let x = self.x.clamp(0.0, sw);
        let y = self.y.clamp(0.0, sh);
        ViewportRect {
            x,
            y,
            width: (self.x + self.width).clamp(0.0, sw) - x,
            height: (self.y + self.height).clamp(0.0, sh) - y,
        }
    }
}

/// Plus grand rectangle de ratio `content_width:content_height` centré dans `area`
/// (« Ajuster », avec bandes noires).
pub fn fit_inside(area: ViewportRect, content_width: u32, content_height: u32) -> ViewportRect {
    if area.is_empty() || content_width == 0 || content_height == 0 {
        return ViewportRect::default();
    }
    let content_ratio = content_width as f32 / content_height as f32;
    let area_ratio = area.width / area.height;
    let (width, height) = if content_ratio > area_ratio {
        (area.width, area.width / content_ratio)
    } else {
        (area.height * content_ratio, area.height)
    };
    ViewportRect {
        x: area.x + (area.width - width) / 2.0,
        y: area.y + (area.height - height) / 2.0,
        width,
        height,
    }
}

/// Taille de la texture de composition : le cadre affiché, plafonné à la taille de la séquence
/// (on ne compose jamais plus de pixels que l'écran n'en montre, ni plus que la séquence n'en
/// a), puis multiplié par `scale` (qualité de lecture 1/2 ou 1/4, 0.3). Jamais moins d'un pixel.
pub fn compose_size(frame: ViewportRect, canvas: (u32, u32), scale: f32) -> (u32, u32) {
    compose_size_in(frame, frame, canvas, scale)
}

/// Comme `compose_size` pour le plan de travail du viewer (0.6.2) : la texture couvre `area`
/// (la zone visible, cadre et marge) à la même densité que le cadre `frame` aurait seul. La
/// marge ne coûte donc que ses pixels en plus ; un cadre zoomé qui déborde ne compose que la
/// partie visible.
pub fn compose_size_in(
    area: ViewportRect,
    frame: ViewportRect,
    canvas: (u32, u32),
    scale: f32,
) -> (u32, u32) {
    // Même facteur sur les deux axes pour garder le ratio du cadre.
    let fit = (canvas.0 as f32 / frame.width)
        .min(canvas.1 as f32 / frame.height)
        .min(1.0);
    let shrink = fit * scale.clamp(0.05, 1.0);
    (
        (area.width * shrink).round().max(1.0) as u32,
        (area.height * shrink).round().max(1.0) as u32,
    )
}

/// Mise à l'échelle de la séquence vers un format de sortie d'un autre ratio (knowledge/05).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleMode {
    /// Toute l'image, avec des bandes noires.
    Fit,
    /// Remplit la sortie, en recadrant ce qui dépasse.
    Fill,
    /// Déforme l'image pour remplir exactement la sortie.
    Stretch,
}

/// Échelle du cadre de la séquence dans l'image de sortie, par axe : (1, 1) = il la remplit.
/// Une valeur < 1 laisse des bandes, > 1 recadre (le GPU coupe ce qui sort de l'image).
pub fn output_frame_scale(sequence: (u32, u32), output: (u32, u32), mode: ScaleMode) -> [f32; 2] {
    let (sw, sh) = (sequence.0.max(1) as f32, sequence.1.max(1) as f32);
    let (ow, oh) = (output.0.max(1) as f32, output.1.max(1) as f32);
    let s = match mode {
        ScaleMode::Stretch => return [1.0, 1.0],
        ScaleMode::Fit => (ow / sw).min(oh / sh),
        ScaleMode::Fill => (ow / sw).max(oh / sh),
    };
    [sw * s / ow, sh * s / oh]
}

/// Applique l'échelle du cadre à une matrice de calque : les x et y GPU sont multipliés.
pub fn scale_frame(mut m: [[f32; 4]; 4], scale: [f32; 2]) -> [[f32; 4]; 4] {
    for column in &mut m {
        column[0] *= scale[0];
        column[1] *= scale[1];
    }
    m
}

/// Placement d'un calque dans le cadre de la séquence. Mêmes conventions que
/// `editor_core::model::Transform` : pixels de séquence, origine au centre, y vers le bas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Décalage du centre du calque par rapport au centre de la séquence.
    pub position: [f32; 2],
    /// 1.0 = taille « ajustée au cadre ».
    pub scale: f32,
    /// Degrés, sens horaire.
    pub rotation_deg: f32,
    /// Pivot de l'échelle et de la rotation, depuis le centre du calque, en pixels source.
    pub anchor: [f32; 2],
    /// Facteurs de largeur et de hauteur (V7), multipliés par `scale`.
    pub scale_xy: [f32; 2],
    /// Repère des parents (0.5, `editor_core::parenting::ParentFrame`), appliqué APRÈS le
    /// placement : identité sans parent.
    pub parent: ParentPlacement,
}

impl Default for Placement {
    fn default() -> Self {
        Placement {
            position: [0.0, 0.0],
            scale: 1.0,
            rotation_deg: 0.0,
            anchor: [0.0, 0.0],
            scale_xy: [1.0, 1.0],
            parent: ParentPlacement::default(),
        }
    }
}

/// `p ↦ scale · R(rotation) · p + offset`, en pixels de séquence centrés (y vers le bas).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParentPlacement {
    pub offset: [f32; 2],
    pub scale: f32,
    /// Degrés, sens horaire.
    pub rotation_deg: f32,
}

impl Default for ParentPlacement {
    fn default() -> Self {
        ParentPlacement {
            offset: [0.0, 0.0],
            scale: 1.0,
            rotation_deg: 0.0,
        }
    }
}

/// Matrice 3×3 rangée par lignes : `[x, y, w] = M · [u, v, 1]`.
type Mat3 = [[f32; 3]; 3];

fn mul3(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut out = [[0.0; 3]; 3];
    for (r, row) in out.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    out
}

/// `[a, b, c, d, tx, ty]` en matrice 3×3.
fn affine3([a, b, c, d, tx, ty]: [f32; 6]) -> Mat3 {
    [[a, c, tx], [b, d, ty], [0.0, 0.0, 1.0]]
}

/// Matrice 4×4 qui envoie un coin du calque (u, v dans [0, 1], v vers le bas, z = 0) vers les
/// coordonnées GPU du cadre (x, y dans [-1, 1], y vers le haut) : `[x, y, z, 1] = M · [u, v, 0, 1]`.
///
/// Rangée par **colonnes** (`m[colonne][ligne]`), comme `mat4x4<f32>` en WGSL. En 2D la 3e
/// ligne et la 3e colonne sont l'identité : passer en 2,5D (knowledge/10) sera un ajout
/// (rotation autour de x et y, perspective), pas une réécriture du renderer.
///
/// À l'échelle 1, la source est **ajustée au cadre** (ratio conservé, bandes si besoin).
/// La taille de base ne dépend donc que des dimensions d'origine de la source : un proxy
/// 720p s'affiche exactement comme l'original 4K.
pub fn layer_matrix(
    canvas: (u32, u32),
    source: (u32, u32),
    placement: &Placement,
) -> [[f32; 4]; 4] {
    let (cw, ch) = (canvas.0.max(1) as f32, canvas.1.max(1) as f32);
    let (sw, sh) = (source.0.max(1) as f32, source.1.max(1) as f32);
    let fit = (cw / sw).min(ch / sh);
    matrix(canvas, (sw, sh), fit, placement)
}

/// Comme `layer_matrix`, pour un calque dont la taille est donnée en pixels de séquence
/// (texte, V3) : pas d'ajustement au cadre (`fit` = 1).
pub fn layer_matrix_pixels(
    canvas: (u32, u32),
    size: [f32; 2],
    placement: &Placement,
) -> [[f32; 4]; 4] {
    matrix(
        canvas,
        (size[0].max(1e-3), size[1].max(1e-3)),
        1.0,
        placement,
    )
}

/// Point (u, v) du calque → pixel du repère de son PARENT (avant `placement.parent`), en
/// matrice 2×3 rangée par lignes. `size` : taille du calque dans son repère, `fit` : ajustement
/// au cadre (1 pour un dessin). Sert au placement et au masque « rogner au cadre » (0.6-G).
pub fn local_to_parent(size: (f32, f32), fit: f32, placement: &Placement) -> [[f32; 3]; 2] {
    let m = own_placement(size, fit, placement);
    [m[0], m[1]]
}

fn own_placement((sw, sh): (f32, f32), fit: f32, placement: &Placement) -> Mat3 {
    let k = fit * placement.scale;
    let (kx, ky) = (k * placement.scale_xy[0], k * placement.scale_xy[1]);
    let (sin, cos) = placement.rotation_deg.to_radians().sin_cos();
    let [ax, ay] = placement.anchor;
    let [px, py] = placement.position;

    // Point (u, v) → point local centré l = ((u − 0,5)·sw, (v − 0,5)·sh).
    let to_local: Mat3 = [[sw, 0.0, -0.5 * sw], [0.0, sh, -0.5 * sh], [0.0, 0.0, 1.0]];
    // Pixel de séquence : w = position + fit·anchor + R·K·(l − anchor), K = (kx, ky).
    // Avec y vers le bas, la matrice de rotation usuelle tourne dans le sens horaire.
    let (a, b, c, d) = (cos * kx, sin * kx, -sin * ky, cos * ky);
    let tx = px + fit * ax - (a * ax + c * ay);
    let ty = py + fit * ay - (b * ax + d * ay);
    mul3(&affine3([a, b, c, d, tx, ty]), &to_local)
}

fn matrix(
    canvas: (u32, u32),
    (sw, sh): (f32, f32),
    fit: f32,
    placement: &Placement,
) -> [[f32; 4]; 4] {
    let (cw, ch) = (canvas.0.max(1) as f32, canvas.1.max(1) as f32);
    let placed = own_placement((sw, sh), fit, placement);
    // Parents (0.5) : leur repère s'applique au calque déjà placé.
    let parent = &placement.parent;
    let (psin, pcos) = parent.rotation_deg.to_radians().sin_cos();
    let s = parent.scale;
    let [ox, oy] = parent.offset;
    let placed = mul3(
        &affine3([s * pcos, s * psin, -s * psin, s * pcos, ox, oy]),
        &placed,
    );
    // Pixels de séquence → coordonnées GPU (y inversé).
    let gpu: Mat3 = [[2.0 / cw, 0.0, 0.0], [0.0, -2.0 / ch, 0.0], [0.0, 0.0, 1.0]];
    let f = mul3(&gpu, &placed);
    [
        [f[0][0], f[1][0], 0.0, f[2][0]], // colonne de u
        [f[0][1], f[1][1], 0.0, f[2][1]], // colonne de v
        [0.0, 0.0, 1.0, 0.0],             // z inchangé
        [f[0][2], f[1][2], 0.0, f[2][2]], // translation (et w)
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Applique la matrice (rangée par colonnes) au point (u, v, 0, 1).
    fn apply(m: [[f32; 4]; 4], u: f32, v: f32) -> (f32, f32) {
        let w = m[0][3] * u + m[1][3] * v + m[3][3];
        (
            (m[0][0] * u + m[1][0] * v + m[3][0]) / w,
            (m[0][1] * u + m[1][1] * v + m[3][1]) / w,
        )
    }

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5
    }

    #[test]
    fn a_text_layer_keeps_its_size_in_sequence_pixels() {
        // Un calque de 960 × 540 px dans une séquence 1920 × 1080 : la moitié du cadre.
        let m = layer_matrix_pixels((1920, 1080), [960.0, 540.0], &Placement::default());
        assert!(close(apply(m, 0.0, 0.0), (-0.5, 0.5)));
        assert!(close(apply(m, 1.0, 1.0), (0.5, -0.5)));
    }

    #[test]
    fn a_source_with_the_canvas_ratio_fills_the_frame() {
        let m = layer_matrix((1920, 1080), (3840, 2160), &Placement::default());
        assert!(close(apply(m, 0.0, 0.0), (-1.0, 1.0))); // haut gauche
        assert!(close(apply(m, 1.0, 1.0), (1.0, -1.0))); // bas droite
    }

    #[test]
    fn a_proxy_is_placed_like_its_original() {
        let original = layer_matrix((1920, 1080), (3840, 2160), &Placement::default());
        let proxy = layer_matrix((1920, 1080), (1280, 720), &Placement::default());
        assert!(close(apply(original, 0.3, 0.7), apply(proxy, 0.3, 0.7)));
    }

    #[test]
    fn a_vertical_source_in_a_wide_frame_is_pillarboxed() {
        let m = layer_matrix((1920, 1080), (1080, 1920), &Placement::default());
        let (left, top) = apply(m, 0.0, 0.0);
        assert!((top - 1.0).abs() < 1e-5);
        // Largeur affichée : 1080 · (1080 / 1920) = 607,5 px sur 1920.
        assert!((left + 607.5 / 1920.0).abs() < 1e-5);
    }

    #[test]
    fn half_scale_and_offset_move_the_center() {
        let placement = Placement {
            position: [480.0, 270.0], // un quart du cadre vers la droite et vers le bas
            scale: 0.5,
            ..Placement::default()
        };
        let m = layer_matrix((1920, 1080), (1920, 1080), &placement);
        assert!(close(apply(m, 0.5, 0.5), (0.5, -0.5)));
        assert!(close(apply(m, 0.0, 0.0), (0.0, 0.0)));
    }

    #[test]
    fn rotation_is_clockwise_on_screen() {
        let placement = Placement {
            rotation_deg: 90.0,
            ..Placement::default()
        };
        let m = layer_matrix((1000, 1000), (1000, 1000), &placement);
        // Le haut gauche part en haut à droite après un quart de tour horaire.
        assert!(close(apply(m, 0.0, 0.0), (1.0, 1.0)));
    }

    #[test]
    fn a_parent_moves_turns_and_scales_the_placed_layer_around_its_own_position() {
        // Calque de 100 px décalé de 100 px à droite, sous un parent en (200, 0) tourné de 90°
        // et doublé : le centre part 200 px sous le parent, le calque mesure 200 px.
        let placement = Placement {
            position: [100.0, 0.0],
            parent: ParentPlacement {
                offset: [200.0, 0.0],
                scale: 2.0,
                rotation_deg: 90.0,
            },
            ..Placement::default()
        };
        let m = layer_matrix_pixels((1000, 1000), [100.0, 100.0], &placement);
        // Centre en (200, 200) pixels de séquence → (0,4 ; -0,4) en coordonnées GPU.
        assert!(close(apply(m, 0.5, 0.5), (0.4, -0.4)));
        // Le coin haut gauche (−50, −50) devient (−100, −100) tourné : (100, −100) autour du centre.
        assert!(close(apply(m, 0.0, 0.0), (0.6, -0.2)));
    }

    #[test]
    fn scaling_around_an_anchor_keeps_the_anchor_in_place() {
        let placement = Placement {
            scale: 2.0,
            anchor: [-500.0, -500.0], // coin haut gauche de la source
            ..Placement::default()
        };
        let m = layer_matrix((1000, 1000), (1000, 1000), &placement);
        assert!(close(apply(m, 0.0, 0.0), (-1.0, 1.0)));
        assert!(close(apply(m, 0.5, 0.5), (1.0, -1.0)));
    }

    #[test]
    fn a_stretched_layer_keeps_its_center() {
        let placement = Placement {
            scale_xy: [2.0, 0.5],
            ..Placement::default()
        };
        let m = layer_matrix((1000, 1000), (1000, 1000), &placement);
        assert!(close(apply(m, 0.5, 0.5), (0.0, 0.0)));
        // Deux fois plus large (déborde), moitié moins haut.
        assert!(close(apply(m, 0.0, 0.0), (-2.0, 0.5)));
    }

    fn rect(x: f32, y: f32, width: f32, height: f32) -> ViewportRect {
        ViewportRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn wide_video_in_square_area_gets_bars_top_and_bottom() {
        let fitted = fit_inside(rect(0.0, 0.0, 1000.0, 1000.0), 1920, 1080);
        assert_eq!(fitted, rect(0.0, 218.75, 1000.0, 562.5));
    }

    #[test]
    fn vertical_video_in_wide_area_gets_bars_on_the_sides() {
        let fitted = fit_inside(rect(100.0, 50.0, 1600.0, 900.0), 1080, 1920);
        assert_eq!(fitted.height, 900.0);
        assert_eq!(fitted.width, 506.25);
        assert_eq!(fitted.x, 100.0 + (1600.0 - 506.25) / 2.0);
    }

    #[test]
    fn a_wide_sequence_fitted_into_a_vertical_output_gets_bars_top_and_bottom() {
        let [sx, sy] = output_frame_scale((1920, 1080), (1080, 1920), ScaleMode::Fit);
        assert!((sx - 1.0).abs() < 1e-6);
        // 1080 × 1080/1920 = 607,5 px de haut sur 1920.
        assert!((sy - 607.5 / 1920.0).abs() < 1e-6);
    }

    #[test]
    fn a_wide_sequence_filling_a_vertical_output_is_cropped_on_the_sides() {
        let [sx, sy] = output_frame_scale((1920, 1080), (1080, 1920), ScaleMode::Fill);
        assert!((sy - 1.0).abs() < 1e-6);
        assert!(sx > 3.0); // 3413 px de large pour 1080 : le reste est coupé
    }

    #[test]
    fn the_same_ratio_needs_no_scaling() {
        assert_eq!(
            output_frame_scale((3840, 2160), (1920, 1080), ScaleMode::Fit),
            [1.0, 1.0]
        );
        assert_eq!(
            output_frame_scale((3840, 2160), (1920, 1080), ScaleMode::Fill),
            [1.0, 1.0]
        );
    }

    #[test]
    fn scaling_the_frame_scales_the_corners() {
        let m = scale_frame(
            layer_matrix((1000, 1000), (1000, 1000), &Placement::default()),
            [0.5, 1.0],
        );
        assert!(close(apply(m, 0.0, 0.0), (-0.5, 1.0)));
    }

    #[test]
    fn the_playback_quality_divides_the_displayed_frame() {
        let frame = rect(0.0, 0.0, 1920.0, 1080.0);
        assert_eq!(compose_size(frame, (3840, 2160), 1.0), (1920, 1080));
        assert_eq!(compose_size(frame, (3840, 2160), 0.5), (960, 540));
        assert_eq!(compose_size(frame, (3840, 2160), 0.25), (480, 270));
    }

    #[test]
    fn the_compose_texture_never_exceeds_the_sequence() {
        // Viewer zoomé à 400 % sur une séquence 1080p : on compose 1080p, pas 4 fois plus.
        let frame = rect(0.0, 0.0, 7680.0, 4320.0);
        assert_eq!(compose_size(frame, (1920, 1080), 1.0), (1920, 1080));
        assert_eq!(compose_size(frame, (1920, 1080), 0.5), (960, 540));
    }

    #[test]
    fn empty_area_gives_empty_rect() {
        assert!(fit_inside(rect(0.0, 0.0, 0.0, 100.0), 1920, 1080).is_empty());
    }

    #[test]
    fn rect_overflowing_the_surface_is_clamped() {
        let clamped = rect(-10.0, 20.0, 100.0, 1000.0).clamp_to(50, 500);
        assert_eq!(clamped, rect(0.0, 20.0, 50.0, 480.0));
    }
}
