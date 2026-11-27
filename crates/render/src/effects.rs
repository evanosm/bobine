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
pub(crate) fn spread(effects: &[EffectDraw]) -> f32 {
    effects
        .iter()
        .map(|effect| match effect {
            EffectDraw::Blur { radius } => blur::spread(*radius),
            EffectDraw::MotionBlur { dx, dy } => dx.hypot(*dy),
            _ => 0.0,
        })
        .sum()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn geo() -> LayerGeo {
        LayerGeo {
            size: (64, 36),
            ratio: 1.0,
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
}
