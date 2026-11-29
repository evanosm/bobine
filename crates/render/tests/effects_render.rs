//! Effets d'image (0.5, lot E2) rendus pour de vrai sur le GPU.
//! Sans adaptateur GPU (CI sans carte), les tests le disent et s'arrêtent sans échouer.
#![allow(clippy::unwrap_used)] // code de test

use editor_render::{ColorValues, EffectDraw, LayerDraw, LayerLook, OffscreenRenderer, Placement};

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

fn layer(effects: Vec<EffectDraw>) -> LayerDraw {
    LayerDraw {
        key: "clip".into(),
        source_size: (W, H),
        pixel_size: None,
        placement: Placement::default(),
        opacity: 1.0,
        look: LayerLook::default(),
        blur: 0.0,
        effects,
        adjustment: false,
        mask: false,
        blend: None,
    }
}

/// Rend un gris uni avec ces effets ; renvoie l'image RGBA.
fn render(r: &mut OffscreenRenderer, effects: Vec<EffectDraw>) -> Vec<u8> {
    let grey: Vec<u8> = (0..W * H).flat_map(|_| [120u8, 100, 80, 255]).collect();
    r.compositor().upload_rgba("clip", W, H, &grey);
    r.render((W, H), [1.0, 1.0], &[layer(effects)])
        .unwrap()
        .to_vec()
}

fn pixel(img: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * W + x) * 4) as usize;
    [img[i], img[i + 1], img[i + 2], img[i + 3]]
}

fn vignette() -> EffectDraw {
    EffectDraw::Vignette {
        amount: 0.8,
        radius: 0.5,
        softness: 0.5,
        roundness: 1.0,
    }
}

fn white_flash(amount: f32) -> EffectDraw {
    EffectDraw::Flash {
        color: [1.0, 1.0, 1.0],
        amount,
    }
}

#[test]
fn a_vignette_darkens_the_corners_and_keeps_the_center() {
    let Some(mut r) = renderer() else { return };
    let plain = render(&mut r, vec![]);
    let out = render(&mut r, vec![vignette()]);
    let center = pixel(&out, W / 2, H / 2)[0];
    assert!(center.abs_diff(pixel(&plain, W / 2, H / 2)[0]) <= 2);
    assert!(pixel(&out, 2, 2)[0] < center / 2, "coin pas assombri");
}

#[test]
fn a_full_white_flash_gives_a_white_frame() {
    let Some(mut r) = renderer() else { return };
    let out = render(&mut r, vec![white_flash(1.0)]);
    assert!(pixel(&out, 10, 10)[..3].iter().all(|&c| c >= 254));
}

#[test]
fn the_order_of_the_stack_changes_the_picture() {
    let Some(mut r) = renderer() else { return };
    // Flash puis vignette : les coins blancs sont assombris ; vignette puis flash : tout est blanc.
    let flash_first = render(&mut r, vec![white_flash(1.0), vignette()]);
    let vignette_first = render(&mut r, vec![vignette(), white_flash(1.0)]);
    assert!(pixel(&flash_first, 2, 2)[0] < 200);
    assert!(pixel(&vignette_first, 2, 2)[0] >= 254);
}

#[test]
fn a_color_correction_warms_and_brightens_the_picture() {
    let Some(mut r) = renderer() else { return };
    let plain = render(&mut r, vec![]);
    let warm = render(
        &mut r,
        vec![EffectDraw::Color(ColorValues {
            exposure: 0.5,
            temperature: 0.5,
            ..ColorValues::default()
        })],
    );
    let [r0, _, b0, _] = pixel(&plain, 100, 100);
    let [r1, _, b1, _] = pixel(&warm, 100, 100);
    assert!(r1 > r0 + 10, "plus clair et plus chaud : {r0} → {r1}");
    assert!(i32::from(r1) - i32::from(b1) > i32::from(r0) - i32::from(b0));
}

#[test]
fn a_neutral_color_correction_leaves_the_picture_unchanged() {
    let Some(mut r) = renderer() else { return };
    let plain = render(&mut r, vec![]);
    let neutral = render(&mut r, vec![EffectDraw::Color(ColorValues::default())]);
    let worst = plain
        .iter()
        .zip(&neutral)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0);
    assert!(worst <= 2, "écart {worst}");
}

#[test]
fn an_effect_blur_softens_a_hard_edge() {
    let Some(mut r) = renderer() else { return };
    // Moitié gauche noire, moitié droite blanche.
    let edge: Vec<u8> = (0..W * H)
        .flat_map(|i| {
            let v = if i % W < W / 2 { 0u8 } else { 255 };
            [v, v, v, 255]
        })
        .collect();
    r.compositor().upload_rgba("clip", W, H, &edge);
    let out = r
        .render(
            (W, H),
            [1.0, 1.0],
            &[layer(vec![EffectDraw::Blur { radius: 20.0 }])],
        )
        .unwrap()
        .to_vec();
    let just_left = pixel(&out, W / 2 - 3, H / 2)[0];
    assert!(
        just_left > 30 && just_left < 220,
        "bord adouci : {just_left}"
    );
}

#[test]
fn corners_pulled_in_leave_the_picture_in_a_smaller_shape_with_nothing_around() {
    let Some(mut r) = renderer() else { return };
    // Les quatre coins rentrent de 60 pixels de chaque côté.
    let out = render(
        &mut r,
        vec![EffectDraw::CornerPin {
            offsets: [60.0, 40.0, -60.0, 40.0, -60.0, -40.0, 60.0, -40.0],
        }],
    );
    let centre = pixel(&out, W / 2, H / 2);
    assert!(centre[0] > 100, "le centre garde l'image : {centre:?}");
    // Un pixel connu de la source (gris au centre) reste au centre ; le bord d'origine est vide.
    let corner = pixel(&out, 5, 5);
    assert!(corner[0] < 5, "hors du quadrilatère, rien : {corner:?}");
    let inside = pixel(&out, 70, 50);
    assert!(inside[0] > 100, "dans le quadrilatère : {inside:?}");
}

#[test]
fn a_pushed_corner_moves_a_known_source_pixel_to_the_right_place() {
    let Some(mut r) = renderer() else { return };
    // Moitié gauche noire, moitié droite blanche ; les bords haut et bas descendent de 0.
    let edge: Vec<u8> = (0..W * H)
        .flat_map(|i| {
            let v = if i % W < W / 2 { 0u8 } else { 255 };
            [v, v, v, 255]
        })
        .collect();
    r.compositor().upload_rgba("clip", W, H, &edge);
    // Les coins de droite se décalent de 40 vers la gauche : la frontière noir / blanc (milieu)
    // passe de 160 à 140 (à mi-hauteur, la perspective est nulle).
    let out = r
        .render(
            (W, H),
            [1.0, 1.0],
            &[layer(vec![EffectDraw::CornerPin {
                offsets: [0.0, 0.0, -40.0, 0.0, -40.0, 0.0, 0.0, 0.0],
            }])],
        )
        .unwrap()
        .to_vec();
    assert!(pixel(&out, 135, H / 2)[0] < 30, "à gauche du bord déplacé");
    assert!(pixel(&out, 146, H / 2)[0] > 225, "à droite du bord déplacé");
    // Au-delà du bord droit déplacé, plus d'image (le fond noir de la composition).
    assert!(pixel(&out, W - 5, H / 2)[0] < 5);
}

#[test]
fn a_butterfly_quadrilateral_draws_nothing() {
    let Some(mut r) = renderer() else { return };
    let out = render(
        &mut r,
        vec![EffectDraw::CornerPin {
            offsets: [200.0, 100.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        }],
    );
    let lit = out.chunks(4).filter(|p| p[0] > 5).count();
    assert_eq!(lit, 0, "aucun pixel dessiné");
}

#[test]
fn corners_at_zero_leave_the_picture_unchanged() {
    let Some(mut r) = renderer() else { return };
    let plain = render(&mut r, vec![]);
    let pinned = render(&mut r, vec![EffectDraw::CornerPin { offsets: [0.0; 8] }]);
    assert_eq!(plain, pinned);
}

#[test]
fn a_pin_can_push_a_small_layer_beyond_its_own_edges() {
    let Some(mut r) = renderer() else { return };
    let grey: Vec<u8> = (0..W * H).flat_map(|_| [120u8, 100, 80, 255]).collect();
    r.compositor().upload_rgba("clip", W, H, &grey);
    // Calque à mi-taille (de 80 à 240) : le bord gauche part 80 pixels de source vers la gauche,
    // soit 40 pixels de séquence, hors du cadre d'origine du calque.
    let mut draw = layer(vec![EffectDraw::CornerPin {
        offsets: [-80.0, 0.0, 0.0, 0.0, 0.0, 0.0, -80.0, 0.0],
    }]);
    draw.placement.scale = 0.5;
    let out = r.render((W, H), [1.0, 1.0], &[draw]).unwrap().to_vec();
    assert!(pixel(&out, 60, H / 2)[0] > 100, "l'image dépasse à gauche");
}
