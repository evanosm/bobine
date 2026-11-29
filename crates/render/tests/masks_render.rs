//! Masques (0.6) rendus pour de vrai sur le GPU : l'image d'alpha envoyée par `upload_mask`
//! cache une partie du calque (direct ou aplati pour ses effets), ou limite la zone où un calque
//! d'effets agit. Sans adaptateur GPU (CI sans carte), les tests le disent et s'arrêtent.
#![allow(clippy::unwrap_used)] // code de test

use editor_render::{EffectDraw, LayerDraw, LayerLook, OffscreenRenderer, Placement};

const W: u32 = 320;
const H: u32 = 180;

fn renderer() -> Option<OffscreenRenderer> {
    match OffscreenRenderer::new(W, H, false) {
        Ok(r) => Some(r),
        Err(e) => {
            eprintln!("pas de GPU disponible, test ignoré : {e}");
            None
        }
    }
}

fn clip(key: &str, effects: Vec<EffectDraw>, mask: bool) -> LayerDraw {
    LayerDraw {
        key: key.into(),
        source_size: (W, H),
        pixel_size: None,
        placement: Placement::default(),
        opacity: 1.0,
        look: LayerLook::default(),
        blur: 0.0,
        effects,
        adjustment: false,
        mask,
        blend: None,
    }
}

fn upload_grey(r: &mut OffscreenRenderer, key: &str, v: u8) {
    let grey: Vec<u8> = (0..W * H).flat_map(|_| [v, v, v, 255]).collect();
    r.compositor().upload_rgba(key, W, H, &grey);
}

/// Masque qui ne garde que la moitié gauche (image de 64 × 36 : agrandie au rendu).
fn upload_left_half(r: &mut OffscreenRenderer, key: &str) {
    let (w, h) = (64u32, 36u32);
    let alpha: Vec<u8> = (0..w * h)
        .map(|i| if i % w < w / 2 { 255 } else { 0 })
        .collect();
    r.compositor().upload_mask(key, w, h, &alpha);
}

fn render(r: &mut OffscreenRenderer, layers: &[LayerDraw]) -> Vec<u8> {
    r.render((W, H), [1.0, 1.0], layers).unwrap().to_vec()
}

fn red(img: &[u8], x: u32, y: u32) -> u8 {
    img[((y * W + x) * 4) as usize]
}

#[test]
fn a_mask_hides_the_part_of_the_layer_outside_it() {
    let Some(mut r) = renderer() else { return };
    upload_grey(&mut r, "c", 200);
    upload_left_half(&mut r, "c");
    let out = render(&mut r, &[clip("c", vec![], true)]);
    assert!(red(&out, 20, H / 2).abs_diff(200) <= 2, "gauche visible");
    assert_eq!(red(&out, W - 20, H / 2), 0, "droite cachée (fond noir)");
    // Sans le drapeau, le masque envoyé n'est pas lu.
    let out = render(&mut r, &[clip("c", vec![], false)]);
    assert!(red(&out, W - 20, H / 2).abs_diff(200) <= 2);
}

#[test]
fn a_masked_layer_with_effects_is_masked_too() {
    let Some(mut r) = renderer() else { return };
    upload_grey(&mut r, "c", 200);
    upload_left_half(&mut r, "c");
    let flash = EffectDraw::Flash {
        color: [1.0; 3],
        amount: 0.5,
    };
    let out = render(&mut r, &[clip("c", vec![flash], true)]);
    assert!(red(&out, 20, H / 2) > 210, "gauche : flash");
    assert_eq!(red(&out, W - 20, H / 2), 0, "droite cachée");
}

#[test]
fn a_mask_limits_where_an_effect_layer_applies() {
    let Some(mut r) = renderer() else { return };
    upload_grey(&mut r, "below", 100);
    upload_left_half(&mut r, "fx");
    let flash = EffectDraw::Flash {
        color: [1.0; 3],
        amount: 1.0,
    };
    let layer = LayerDraw {
        adjustment: true,
        ..clip("fx", vec![flash], true)
    };
    let out = render(&mut r, &[clip("below", vec![], false), layer]);
    assert!(red(&out, 20, H / 2) >= 254, "gauche : effet");
    assert!(
        red(&out, W - 20, H / 2).abs_diff(100) <= 2,
        "droite : intacte"
    );
}
