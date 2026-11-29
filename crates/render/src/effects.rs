//! Effets d'image d'un clip (0.5, lot E2) : ce que le compositing dessine, découpé en passes.
//!
//! Le catalogue (paramètres, bornes, préréglages) et l'évaluation à un instant sont dans
//! `editor-core` (`clip_effects.rs`) ; ici, ce qu'un effet fait aux pixels. Le calque est
//! aplati dans une texture `Rgba16Float` (lumière linéaire, alpha prémultiplié), passe dans les
//! effets dans l'ordre de la pile (ping-pong entre deux textures), puis est placé : le même
//! chemin que le flou de transition (`blur.rs`), donc viewer et export identiques.

use crate::blur::{self, LayerGeo, PassSpec, PixelShader};

/// Un effet à appliquer à un calque, évalué à l'instant de l'image. Distances en pixels de
/// SÉQUENCE ; couleurs en sRGB droit (0 à 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EffectDraw {
    /// Flou gaussien.
    Blur { radius: f32 },
    /// Flou le long d'un déplacement (tremblement) : vecteur du mouvement.
    MotionBlur { dx: f32, dy: f32 },
    /// Correction de couleur (voir `ColorGrade` dans `editor-core`).
    Color(ColorValues),
    Vignette {
        amount: f32,
        radius: f32,
        softness: f32,
        roundness: f32,
    },
    /// Quatre coins déplacés (haut-gauche, haut-droite, bas-droite, bas-gauche, x puis y), en
    /// pixels de la SOURCE : l'image est déformée en perspective, transparente autour.
    CornerPin { offsets: [f32; 8] },
    /// Mélange vers une couleur.
    Flash { color: [f32; 3], amount: f32 },
}

/// Réglages d'une correction de couleur, dans l'ordre lu par `fs_color`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ColorValues {
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub temperature: f32,
    pub tint: f32,
    pub fade: f32,
    /// Teintes du virage (degrés) et sa quantité.
    pub split_shadows: f32,
    pub split_highlights: f32,
    pub split_amount: f32,
    pub mono: f32,
}

/// Étalement des effets autour du calque, en pixels de séquence (marge des calques graphiques).
/// `fit` = pixels de séquence par pixel de la source (les coins sont réglés en pixels de la source).
pub(crate) fn spread(effects: &[EffectDraw], fit: f32) -> f32 {
    effects
        .iter()
        .map(|effect| match effect {
            EffectDraw::Blur { radius } => blur::spread(*radius),
            EffectDraw::MotionBlur { dx, dy } => dx.hypot(*dy),
            // Majorant : le plus grand déplacement d'un coin (l'image peut sortir de son cadre).
            EffectDraw::CornerPin { offsets } => {
                offsets.iter().fold(0.0f32, |m, o| m.max(o.abs())) * fit
            }
            _ => 0.0,
        })
        .sum()
}

/// L'effet « coins » est dans la pile : le calque a besoin d'une marge, même un média.
pub(crate) fn has_corner_pin(effects: &[EffectDraw]) -> bool {
    effects
        .iter()
        .any(|effect| matches!(effect, EffectDraw::CornerPin { .. }))
}

/// Mouvement d'un calque d'effets (0.6-F) appliqué à l'image composée : position, échelle et
/// rotation autour du centre (tremblement compris), le vide découvert reste noir. Vide quand le
/// placement ne bouge rien. Les parents ne comptent pas : un calque d'effets n'en a pas.
pub(crate) fn plan_motion(placement: &crate::Placement, geo: &LayerGeo) -> Vec<PassSpec> {
    let sx = placement.scale * placement.scale_xy[0];
    let sy = placement.scale * placement.scale_xy[1];
    let [x, y] = placement.position;
    let still = x.abs() < 1e-3
        && y.abs() < 1e-3
        && placement.rotation_deg.abs() < 1e-4
        && (sx - 1.0).abs() < 1e-5
        && (sy - 1.0).abs() < 1e-5;
    if still || sx.abs() < 1e-4 || sy.abs() < 1e-4 {
        return vec![];
    }
    let mut v = [0.0; 16];
    v[..5].copy_from_slice(&[
        x * geo.ratio,
        y * geo.ratio,
        placement.rotation_deg.to_radians(),
        sx,
        sy,
    ]);
    vec![PassSpec::Pixel {
        shader: PixelShader::Transform,
        v,
    }]
}

/// Les passes GPU des effets, dans l'ordre de la pile.
pub(crate) fn plan(effects: &[EffectDraw], geo: &LayerGeo) -> Vec<PassSpec> {
    let mut passes = Vec::new();
    for effect in effects {
        match *effect {
            EffectDraw::Blur { radius } => passes.extend(blur::plan(radius, geo)),
            EffectDraw::MotionBlur { dx, dy } => {
                passes.extend(blur::plan_directional(dx, dy, geo));
            }
            EffectDraw::Color(c) => passes.push(PassSpec::Pixel {
                shader: PixelShader::Color,
                v: [
                    c.exposure,
                    c.contrast,
                    c.highlights,
                    c.shadows,
                    c.saturation,
                    c.vibrance,
                    c.temperature,
                    c.tint,
                    c.fade,
                    c.split_shadows,
                    c.split_highlights,
                    c.split_amount,
                    c.mono,
                    0.0,
                    0.0,
                    0.0,
                ],
            }),
            EffectDraw::Vignette {
                amount,
                radius,
                softness,
                roundness,
            } => passes.push(PassSpec::Pixel {
                shader: PixelShader::Vignette,
                v: [
                    amount,
                    radius,
                    softness,
                    roundness,
                    geo.size.0 as f32 / geo.size.1.max(1) as f32,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ],
            }),
            EffectDraw::CornerPin { offsets } => {
                let moved = offsets.map(|o| o * geo.source_scale);
                if moved.iter().all(|o| o.abs() < 1e-3) {
                    continue;
                }
                let mut v = [0.0; 16];
                // Quadrilatère non convexe ou aplati : valeur 0 en v[9], la passe efface tout.
                if let Some(h) = corner_pin_homography(geo.source, moved) {
                    v[..9].copy_from_slice(&h);
                    v[9] = 1.0;
                }
                v[10..14].copy_from_slice(&geo.source);
                passes.push(PassSpec::Pixel {
                    shader: PixelShader::CornerPin,
                    v,
                });
            }
            EffectDraw::Flash { color, amount } => {
                let linear = color.map(crate::compositor::srgb_to_linear);
                passes.push(PassSpec::Pixel {
                    shader: PixelShader::Flash,
                    v: [
                        linear[0],
                        linear[1],
                        linear[2],
                        amount.clamp(0.0, 1.0),
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                    ],
                });
            }
        }
    }
    passes
}

/// Homographie INVERSE d'un effet « coins » : envoie un point de la texture (pixels de texture)
/// vers le point de l'image d'origine qui s'y dessine. `source` = (x, y, largeur, hauteur) de
/// l'image d'origine dans la texture, `offsets` = déplacement des quatre coins (haut-gauche,
/// haut-droite, bas-droite, bas-gauche, x puis y) en pixels de texture. Renvoie les 9 nombres
/// d'une matrice 3 × 3 (par lignes), `None` si le quadrilatère d'arrivée n'est pas convexe ou
/// est aplati : on ne dessine alors rien plutôt qu'une image fausse.
pub(crate) fn corner_pin_homography(source: [f32; 4], offsets: [f32; 8]) -> Option<[f32; 9]> {
    let [x, y, w, h] = source.map(f64::from);
    let from = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    let to: Vec<(f64, f64)> = from
        .iter()
        .enumerate()
        .map(|(i, (px, py))| {
            (
                px + f64::from(offsets[2 * i]),
                py + f64::from(offsets[2 * i + 1]),
            )
        })
        .collect();
    // Convexe : les quatre virages ont le même sens, aucun n'est plat.
    let turn = |i: usize| {
        let (a, b, c) = (to[i], to[(i + 1) % 4], to[(i + 2) % 4]);
        (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0)
    };
    let turns: Vec<f64> = (0..4).map(turn).collect();
    let all_positive = turns.iter().all(|t| *t > 0.5);
    let all_negative = turns.iter().all(|t| *t < -0.5);
    if !all_positive && !all_negative {
        return None;
    }
    // Système 8 × 8 : pour chaque coin d'arrivée (X, Y) vers son coin d'origine (u, v),
    //   X·h0 + Y·h1 + h2 - u·X·h6 - u·Y·h7 = u   et   X·h3 + Y·h4 + h5 - v·X·h6 - v·Y·h7 = v.
    let mut m = [[0.0f64; 9]; 8];
    for i in 0..4 {
        let (px, py) = to[i];
        let (u, v) = from[i];
        m[2 * i] = [px, py, 1.0, 0.0, 0.0, 0.0, -u * px, -u * py, u];
        m[2 * i + 1] = [0.0, 0.0, 0.0, px, py, 1.0, -v * px, -v * py, v];
    }
    // Élimination de Gauss avec choix du plus grand pivot.
    for col in 0..8 {
        let pivot = (col..8).max_by(|a, b| m[*a][col].abs().total_cmp(&m[*b][col].abs()))?;
        if m[pivot][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, pivot);
        for row in 0..8 {
            if row != col {
                let k = m[row][col] / m[col][col];
                for c in col..9 {
                    m[row][c] -= k * m[col][c];
                }
            }
        }
    }
    let mut hm: Vec<f64> = (0..8).map(|i| m[i][8] / m[i][i]).collect();
    hm.push(1.0);
    // Le dénominateur doit être positif dans le quadrilatère (sinon les points au-delà de
    // l'horizon se replieraient dans l'image) : on le lit au centre et on change le signe.
    let cx = to.iter().map(|p| p.0).sum::<f64>() / 4.0;
    let cy = to.iter().map(|p| p.1).sum::<f64>() / 4.0;
    let w_center = hm[6] * cx + hm[7] * cy + hm[8];
    if w_center.abs() < 1e-12 {
        return None;
    }
    let sign = w_center.signum();
    let mut out = [0.0f32; 9];
    for (o, value) in out.iter_mut().zip(&hm) {
        *o = (value * sign) as f32;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo() -> LayerGeo {
        LayerGeo {
            size: (64, 36),
            ratio: 1.0,
            source: [0.0, 0.0, 64.0, 36.0],
            source_scale: 1.0,
        }
    }

    #[test]
    fn the_effects_shader_is_valid_wgsl() {
        let source = include_str!("effects.wgsl");
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("shader invalide : {e:?}"));
    }

    #[test]
    fn passes_follow_the_order_of_the_stack() {
        let passes = plan(
            &[
                EffectDraw::Vignette {
                    amount: 0.5,
                    radius: 0.8,
                    softness: 0.5,
                    roundness: 1.0,
                },
                EffectDraw::Blur { radius: 10.0 },
                EffectDraw::Flash {
                    color: [1.0; 3],
                    amount: 1.0,
                },
            ],
            &geo(),
        );
        let names: Vec<&str> = passes
            .iter()
            .map(|p| match p {
                PassSpec::Blur { .. } => "blur",
                PassSpec::Pixel { shader, .. } => match shader {
                    PixelShader::Vignette => "vignette",
                    PixelShader::Color => "color",
                    PixelShader::Flash => "flash",
                    PixelShader::Transform => "transform",
                    PixelShader::CornerPin => "corner_pin",
                },
            })
            .collect();
        assert_eq!(names, ["vignette", "blur", "blur", "flash"]);
    }

    #[test]
    fn a_motion_blur_is_one_pass_along_the_movement() {
        let passes = plan(&[EffectDraw::MotionBlur { dx: 0.0, dy: 12.0 }], &geo());
        assert_eq!(passes.len(), 1);
        assert!(matches!(passes[0], PassSpec::Blur { direction, .. } if direction == (0.0, 1.0)));
    }

    /// Applique une matrice 3 × 3 (par lignes) à un point.
    fn apply(h: &[f32; 9], x: f32, y: f32) -> (f32, f32) {
        let w = h[6] * x + h[7] * y + h[8];
        (
            (h[0] * x + h[1] * y + h[2]) / w,
            (h[3] * x + h[4] * y + h[5]) / w,
        )
    }

    #[test]
    fn corners_at_zero_give_the_identity_and_no_pass() {
        let rect = [0.0, 0.0, 64.0, 36.0];
        let h = corner_pin_homography(rect, [0.0; 8]).unwrap();
        let (x, y) = apply(&h, 20.0, 10.0);
        assert!((x - 20.0).abs() < 1e-3 && (y - 10.0).abs() < 1e-3);
        assert!(plan(&[EffectDraw::CornerPin { offsets: [0.0; 8] }], &geo()).is_empty());
    }

    #[test]
    fn moved_corners_send_each_dragged_corner_back_to_the_matching_source_corner() {
        let rect = [0.0, 0.0, 64.0, 36.0];
        // Haut-gauche poussé de (10, 4), bas-droite tiré de (-6, 2).
        let h = corner_pin_homography(rect, [10.0, 4.0, 0.0, 0.0, -6.0, 2.0, 0.0, 0.0]).unwrap();
        for ((dx, dy), (sx, sy)) in [
            ((10.0, 4.0), (0.0, 0.0)),
            ((64.0, 0.0), (64.0, 0.0)),
            ((58.0, 38.0), (64.0, 36.0)),
            ((0.0, 36.0), (0.0, 36.0)),
        ] {
            let (x, y) = apply(&h, dx, dy);
            assert!((x - sx).abs() < 1e-2 && (y - sy).abs() < 1e-2, "{x} {y}");
        }
    }

    #[test]
    fn a_non_convex_or_flat_quadrilateral_clears_the_image_instead_of_warping_it() {
        let rect = [0.0, 0.0, 64.0, 36.0];
        // Haut-gauche passé au-delà du bas-droite : papillon.
        assert!(corner_pin_homography(rect, [80.0, 50.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]).is_none());
        // Les quatre coins sur une droite : aplati.
        assert!(
            corner_pin_homography(rect, [0.0, 18.0, 0.0, 18.0, 0.0, -18.0, 0.0, -18.0]).is_none()
        );
        let passes = plan(
            &[EffectDraw::CornerPin {
                offsets: [80.0, 50.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            }],
            &geo(),
        );
        assert!(matches!(passes[0], PassSpec::Pixel { v, .. } if v[9] == 0.0));
    }

    #[test]
    fn a_mirrored_quadrilateral_is_still_drawn() {
        // Coins gauche et droite échangés : l'image est retournée, pas effacée.
        let rect = [0.0, 0.0, 64.0, 36.0];
        let h = corner_pin_homography(rect, [64.0, 0.0, -64.0, 0.0, -64.0, 0.0, 64.0, 0.0]);
        assert!(h.is_some());
    }

    #[test]
    fn corner_offsets_are_scaled_from_source_pixels_to_texture_pixels() {
        let mut geo = geo();
        geo.source_scale = 0.5;
        let passes = plan(
            &[EffectDraw::CornerPin {
                offsets: [20.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            }],
            &geo,
        );
        let PassSpec::Pixel { v, .. } = passes[0] else {
            panic!("une passe par pixel attendue");
        };
        // Le coin haut-gauche d'arrivée est à 10 pixels de texture : il revient en (0, 0).
        let h: [f32; 9] = v[..9].try_into().unwrap();
        let (x, y) = apply(&h, 10.0, 0.0);
        assert!(x.abs() < 1e-2 && y.abs() < 1e-2, "{x} {y}");
    }
}
