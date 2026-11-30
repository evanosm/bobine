//! Modes de fusion (P2) rendus pour de vrai sur le GPU : un gris à 100 posé sur un gris à 100 en
//! addition, écran et multiplication (le mélange se fait en lumière linéaire). Sans adaptateur
//! GPU (CI sans carte), les tests le disent et s'arrêtent.
#![allow(clippy::unwrap_used)] // code de test

use editor_render::{LayerBlend, LayerDraw, LayerLook, OffscreenRenderer, Placement};

const W: u32 = 64;
const H: u32 = 36;

fn renderer() -> Option<OffscreenRenderer> {
    match OffscreenRenderer::new(W, H, false) {
        Ok(r) => Some(r),
        Err(e) => {
            eprintln!("pas de GPU disponible, test ignoré : {e}");
            None
        }
    }
}

fn layer(key: &str, blend: LayerBlend, opacity: f32, blur: f32) -> LayerDraw {
    LayerDraw {
        key: key.into(),
        source_size: (W, H),
        pixel_size: None,
        placement: Placement::default(),
        opacity,
        look: LayerLook {
            blend,
            ..LayerLook::default()
        },
        blur,
        effects: Vec::new(),
        adjustment: false,
        mask: false,
        blend: None,
    }
}

fn grey(r: &mut OffscreenRenderer, key: &str, v: u8) {
    let pixels: Vec<u8> = (0..W * H).flat_map(|_| [v, v, v, 255]).collect();
    r.compositor().upload_rgba(key, W, H, &pixels);
}

/// Rouge au centre de l'image rendue.
fn center(r: &mut OffscreenRenderer, layers: &[LayerDraw]) -> u8 {
    let out = r.render((W, H), [1.0, 1.0], layers).unwrap().to_vec();
    out[(((H / 2) * W + W / 2) * 4) as usize]
}

/// Deux gris de 100 l'un sur l'autre, dans le mode `blend` (flou de transition : le calque passe
/// par le pipeline de placement des calques aplatis, pas par le dessin direct).
fn mixed(blend: LayerBlend, opacity: f32, blur: f32) -> Option<u8> {
    let mut r = renderer()?;
    grey(&mut r, "below", 100);
    grey(&mut r, "top", 100);
    Some(center(
        &mut r,
        &[
            layer("below", LayerBlend::Normal, 1.0, 0.0),
            layer("top", blend, opacity, blur),
        ],
    ))
}

#[test]
fn normal_covers_what_is_under() {
    let Some(v) = mixed(LayerBlend::Normal, 1.0, 0.0) else {
        return;
    };
    assert!(v.abs_diff(100) <= 2, "{v}");
}

#[test]
fn screen_lightens_add_lightens_more_and_multiply_darkens() {
    let (Some(screen), Some(add), Some(multiply)) = (
        mixed(LayerBlend::Screen, 1.0, 0.0),
        mixed(LayerBlend::Add, 1.0, 0.0),
        mixed(LayerBlend::Multiply, 1.0, 0.0),
    ) else {
        return;
    };
    // En lumière linéaire : écran 0,239 (sRGB 134), addition 0,255 (138), multiplication 0,016 (34).
    assert!(screen.abs_diff(134) <= 3, "écran {screen}");
    assert!(add.abs_diff(138) <= 3, "addition {add}");
    assert!(multiply.abs_diff(34) <= 3, "multiplication {multiply}");
}

#[test]
fn a_transparent_blended_layer_leaves_what_is_under_untouched() {
    for mode in [LayerBlend::Add, LayerBlend::Screen, LayerBlend::Multiply] {
        let Some(v) = mixed(mode, 0.0, 0.0) else {
            return;
        };
        assert!(v.abs_diff(100) <= 2, "{mode:?} à 0 % : {v}");
    }
}

#[test]
fn a_blurred_layer_blends_like_a_direct_one() {
    let (Some(direct), Some(flattened)) = (
        mixed(LayerBlend::Screen, 1.0, 0.0),
        mixed(LayerBlend::Screen, 1.0, 2.0),
    ) else {
        return;
    };
    assert!(direct.abs_diff(flattened) <= 2, "{direct} et {flattened}");
}
