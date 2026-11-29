//! Mélange d'images (0.6.5, ralenti) rendu pour de vrai sur le GPU : l'image suivante d'un calque
//! vidéo (`next_layer_key`) est mêlée à son image, en lumière linéaire, selon `LayerDraw.blend`.
//! Sans adaptateur GPU (CI sans carte), les tests le disent et s'arrêtent.
#![allow(clippy::unwrap_used)] // code de test

use editor_render::{
    EffectDraw, LayerDraw, LayerLook, OffscreenRenderer, Placement, YuvColor, YuvFrame,
    next_layer_key,
};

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

fn layer(blend: Option<f32>, effects: Vec<EffectDraw>) -> LayerDraw {
    LayerDraw {
        key: "c".into(),
        source_size: (W, H),
        pixel_size: None,
        placement: Placement::default(),
        opacity: 1.0,
        look: LayerLook::default(),
        blur: 0.0,
        effects,
        adjustment: false,
        mask: false,
        blend,
    }
}

/// Image grise unie en NV12 plage complète (luma `y`, chroma neutre).
fn upload_grey(r: &mut OffscreenRenderer, key: &str, y: u8) {
    let luma = vec![y; (W * H) as usize];
    let chroma = vec![128u8; (W.div_ceil(2) * H.div_ceil(2) * 2) as usize];
    let frame = YuvFrame {
        width: W,
        height: H,
        ten_bit: false,
        y: &luma,
        uv: &chroma,
    };
    let color = YuvColor {
        full_range: true,
        ..YuvColor::default()
    };
    r.compositor().upload_yuv(key, &frame, color, 0);
}

fn centre_red(r: &mut OffscreenRenderer, layers: &[LayerDraw]) -> u8 {
    let image = r.render((W, H), [1.0, 1.0], layers).unwrap();
    image[(((H / 2) * W + W / 2) * 4) as usize]
}

fn to_linear(v: u8) -> f64 {
    let c = f64::from(v) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(l: f64) -> u8 {
    let c = if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    };
    (c * 255.0).round() as u8
}

fn prepared() -> Option<OffscreenRenderer> {
    let mut r = renderer()?;
    upload_grey(&mut r, "c", 40);
    upload_grey(&mut r, &next_layer_key("c"), 220);
    Some(r)
}

#[test]
fn halfway_between_two_frames_the_layer_is_their_mean_in_linear_light() {
    let Some(mut r) = prepared() else { return };
    let expected = to_srgb((to_linear(40) + to_linear(220)) / 2.0);
    let got = centre_red(&mut r, &[layer(Some(0.5), vec![])]);
    assert!(got.abs_diff(expected) <= 1, "{got} au lieu de {expected}");
}

#[test]
fn a_zero_weight_shows_the_current_frame_alone() {
    let Some(mut r) = prepared() else { return };
    let alone = centre_red(&mut r, &[layer(None, vec![])]);
    assert!(alone.abs_diff(40) <= 1, "image seule : {alone}");
    assert_eq!(centre_red(&mut r, &[layer(Some(0.0), vec![])]), alone);
}

#[test]
fn a_full_weight_shows_the_next_frame() {
    let Some(mut r) = prepared() else { return };
    let got = centre_red(&mut r, &[layer(Some(1.0), vec![])]);
    assert!(got.abs_diff(220) <= 1, "{got}");
}

#[test]
fn without_a_next_frame_the_blend_is_ignored() {
    let Some(mut r) = renderer() else { return };
    upload_grey(&mut r, "c", 40);
    let got = centre_red(&mut r, &[layer(Some(0.5), vec![])]);
    assert!(got.abs_diff(40) <= 1, "{got}");
}

#[test]
fn a_layer_with_effects_is_blended_before_its_effects() {
    let Some(mut r) = prepared() else { return };
    // Effet neutre en apparence mais qui force l'aplatissement (chemin des effets).
    let fade = EffectDraw::Flash {
        color: [0.0; 3],
        amount: 0.0001,
    };
    let direct = centre_red(&mut r, &[layer(Some(0.5), vec![])]);
    let flattened = centre_red(&mut r, &[layer(Some(0.5), vec![fade])]);
    assert!(
        direct.abs_diff(flattened) <= 1,
        "direct {direct}, aplati {flattened}"
    );
}
