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
            &[layer(vec![EffectDraw::Blur {
                radius: 20.0,
                transparent: false,
            }])],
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

/// Rend une image avec un bord vertical (gauche noire, droite blanche) et ces effets.
fn render_edge(r: &mut OffscreenRenderer, effects: Vec<EffectDraw>) -> Vec<u8> {
    let edge: Vec<u8> = (0..W * H)
        .flat_map(|i| {
            let v = if i % W < W / 2 { 0u8 } else { 255 };
            [v, v, v, 255]
        })
        .collect();
    r.compositor().upload_rgba("clip", W, H, &edge);
    r.render((W, H), [1.0, 1.0], &[layer(effects)])
        .unwrap()
        .to_vec()
}

#[test]
fn a_directional_blur_smears_along_its_angle_only() {
    let Some(mut r) = renderer() else { return };
    // Traînée horizontale : le bord vertical s'adoucit.
    let across = render_edge(
        &mut r,
        vec![EffectDraw::DirectionalBlur { dx: 40.0, dy: 0.0 }],
    );
    let just_left = pixel(&across, W / 2 - 4, H / 2)[0];
    assert!(just_left > 20 && just_left < 230, "{just_left}");
    // Traînée verticale : le bord vertical reste net.
    let along = render_edge(
        &mut r,
        vec![EffectDraw::DirectionalBlur { dx: 0.0, dy: 40.0 }],
    );
    assert!(pixel(&along, W / 2 - 4, H / 2)[0] < 5);
}

#[test]
fn a_zoom_blur_keeps_the_center_sharp_and_smears_the_far_edge() {
    let Some(mut r) = renderer() else { return };
    let zoom = |center: [f32; 2]| EffectDraw::RadialBlur {
        spin: false,
        center,
        amount: 0.3,
    };
    // Centre du zoom sur le bord : les pixels voisins du centre bougent à peine.
    let near = render_edge(&mut r, vec![zoom([0.0, 0.0])]);
    assert!(pixel(&near, W / 2 - 2, H / 2)[0] < 40);
    // Centre loin à gauche : le bord, loin du centre, est étalé.
    let far = render_edge(&mut r, vec![zoom([-150.0, 0.0])]);
    let v = pixel(&far, W / 2 + 4, H / 2)[0];
    assert!(v > 20 && v < 235, "{v}");
}

#[test]
fn sharpen_raises_the_contrast_next_to_an_edge_and_leaves_flat_areas() {
    let Some(mut r) = renderer() else { return };
    let grey: Vec<u8> = (0..W * H)
        .flat_map(|i| {
            let v = if i % W < W / 2 { 60u8 } else { 180 };
            [v, v, v, 255]
        })
        .collect();
    r.compositor().upload_rgba("clip", W, H, &grey);
    let out = r
        .render(
            (W, H),
            [1.0, 1.0],
            &[layer(vec![EffectDraw::Sharpen {
                amount: 1.5,
                radius: 3.0,
            }])],
        )
        .unwrap()
        .to_vec();
    // À gauche du bord, plus sombre qu'avant ; loin du bord, inchangé.
    assert!(pixel(&out, W / 2 - 1, H / 2)[0] < 55);
    assert!(pixel(&out, 20, H / 2)[0].abs_diff(60) <= 2);
}

#[test]
fn a_blur_with_transparent_edges_fades_the_border_of_a_full_frame_picture() {
    let Some(mut r) = renderer() else { return };
    let blur = |transparent| EffectDraw::Blur {
        radius: 30.0,
        transparent,
    };
    let extended = render(&mut r, vec![blur(false)]);
    let faded = render(&mut r, vec![blur(true)]);
    assert!(pixel(&extended, 1, H / 2)[0].abs_diff(120) <= 2);
    assert!(
        pixel(&faded, 1, H / 2)[0] < 100,
        "bord effacé sur le fond noir"
    );
}

#[test]
fn a_glow_lights_the_dark_side_next_to_a_bright_edge_and_leaves_far_pixels() {
    let Some(mut r) = renderer() else { return };
    let glow = EffectDraw::Glow {
        threshold: 0.5,
        radius: 20.0,
        strength: 1.5,
        tint: [1.0, 1.0, 1.0],
    };
    let out = render_edge(&mut r, vec![glow]);
    assert!(pixel(&out, W / 2 - 3, H / 2)[0] > 30, "lueur près du bord");
    assert!(pixel(&out, 5, H / 2)[0] < 3, "rien loin du bord");
}

#[test]
fn a_uniform_chromatic_aberration_splits_red_and_blue_at_an_edge() {
    let Some(mut r) = renderer() else { return };
    let out = render_edge(
        &mut r,
        vec![EffectDraw::Chromatic {
            dx: 6.0,
            dy: 0.0,
            edges: false,
        }],
    );
    // Juste à gauche du bord : le rouge vient de la droite (blanche), le bleu de la gauche.
    let [red, green, blue, _] = pixel(&out, W / 2 - 3, H / 2);
    assert!(red > 200 && green < 10 && blue < 10, "{red} {green} {blue}");
}

#[test]
fn grain_changes_with_the_frame_and_the_seed_but_not_between_two_renders() {
    let Some(mut r) = renderer() else { return };
    let grain = |seed, frame| EffectDraw::Grain {
        amount: 0.5,
        size: 1.0,
        color: false,
        seed,
        frame,
    };
    let a = render(&mut r, vec![grain(1, 0)]);
    assert_eq!(a, render(&mut r, vec![grain(1, 0)]));
    assert_ne!(a, render(&mut r, vec![grain(1, 1)]));
    assert_ne!(a, render(&mut r, vec![grain(2, 0)]));
    // En moyenne, l'image garde sa luminosité.
    let mean = |img: &[u8]| img.chunks(4).map(|p| f64::from(p[1])).sum::<f64>() / f64::from(W * H);
    assert!((mean(&a) - 100.0).abs() < 4.0, "{}", mean(&a));
}

#[test]
fn a_full_glitch_moves_some_bands_and_none_at_zero() {
    let Some(mut r) = renderer() else { return };
    let glitch = |amount| EffectDraw::Glitch {
        amount,
        block: 10.0,
        rgb: 0.0,
        seed: 3,
        step: 0,
    };
    let plain = render_edge(&mut r, vec![]);
    let off = render_edge(&mut r, vec![glitch(0.0)]);
    assert_eq!(plain, off);
    let on = render_edge(&mut r, vec![glitch(1.0)]);
    assert_ne!(plain, on);
}

/// Points d'une courbe neutre (maître, rouge, vert, bleu).
fn neutral_curves() -> [f32; 20] {
    std::array::from_fn(|i| (i % 5) as f32 / 4.0)
}

#[test]
fn neutral_curves_leave_the_picture_and_an_s_curve_darkens_the_shadows() {
    let Some(mut r) = renderer() else { return };
    let plain = render(&mut r, vec![]);
    let neutral = render(
        &mut r,
        vec![EffectDraw::Curves {
            points: neutral_curves(),
        }],
    );
    let worst = plain
        .iter()
        .zip(&neutral)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0);
    assert!(worst <= 2, "écart {worst}");
    let mut s_curve = neutral_curves();
    s_curve[1] = 0.1;
    s_curve[3] = 0.9;
    let out = render(&mut r, vec![EffectDraw::Curves { points: s_curve }]);
    // Le bleu (80/255, une ombre) baisse ; le rouge (120/255, près du milieu) bouge peu.
    assert!(pixel(&out, 50, 50)[2] < 75, "{:?}", pixel(&out, 50, 50));
}

#[test]
fn an_inverting_lut_inverts_the_picture_and_an_unknown_one_changes_nothing() {
    let Some(mut r) = renderer() else { return };
    let n = 2u32;
    let colors: Vec<[f32; 3]> = (0..n * n * n)
        .map(|i| {
            let (rr, g, b) = (i % n, (i / n) % n, i / (n * n));
            [1.0 - rr as f32, 1.0 - g as f32, 1.0 - b as f32]
        })
        .collect();
    let key = 0xfeed_u64;
    editor_render::luts::register(
        key,
        editor_render::luts::LutTable::from_rgb(n, &colors).unwrap(),
    );
    let plain = render(&mut r, vec![]);
    let unknown = render(
        &mut r,
        vec![EffectDraw::Lut {
            key: 0xdead,
            amount: 1.0,
        }],
    );
    assert_eq!(plain, unknown);
    let out = render(&mut r, vec![EffectDraw::Lut { key, amount: 1.0 }]);
    let [red, green, blue, _] = pixel(&out, 50, 50);
    // En sRGB, 120 devient 255 - 120 = 135 (à l'arrondi près).
    assert!(red.abs_diff(135) <= 3 && green.abs_diff(155) <= 3 && blue.abs_diff(175) <= 3);
    let half = render(&mut r, vec![EffectDraw::Lut { key, amount: 0.0 }]);
    assert_eq!(plain, half);
}

#[test]
fn a_green_key_clears_the_green_and_keeps_the_rest() {
    let Some(mut r) = renderer() else { return };
    // Moitié gauche verte (fond), moitié droite grise (sujet).
    let screen: Vec<u8> = (0..W * H)
        .flat_map(|i| {
            if i % W < W / 2 {
                [0u8, 177, 64, 255]
            } else {
                [120, 100, 80, 255]
            }
        })
        .collect();
    r.compositor().upload_rgba("clip", W, H, &screen);
    let key = EffectDraw::ChromaKey {
        color: [0.0, 177.0 / 255.0, 64.0 / 255.0],
        tolerance: 0.12,
        softness: 0.08,
        spill: 0.6,
    };
    let out = r
        .render((W, H), [1.0, 1.0], &[layer(vec![key])])
        .unwrap()
        .to_vec();
    // Le fond noir de la séquence apparaît à la place du vert ; le gris reste.
    assert!(
        pixel(&out, 20, H / 2)[1] < 5,
        "{:?}",
        pixel(&out, 20, H / 2)
    );
    assert!(pixel(&out, W - 20, H / 2)[0].abs_diff(120) <= 3);
}

/// Un fond blanc plein cadre, puis un carré gris à mi-taille au centre avec ces effets.
fn render_on_white(r: &mut OffscreenRenderer, effects: Vec<EffectDraw>) -> Vec<u8> {
    let white: Vec<u8> = (0..W * H).flat_map(|_| [255u8, 255, 255, 255]).collect();
    let grey: Vec<u8> = (0..W * H).flat_map(|_| [120u8, 100, 80, 255]).collect();
    r.compositor().upload_rgba("bg", W, H, &white);
    r.compositor().upload_rgba("clip", W, H, &grey);
    let mut background = layer(vec![]);
    background.key = "bg".into();
    let mut top = layer(effects);
    top.placement.scale = 0.5;
    r.render((W, H), [1.0, 1.0], &[background, top])
        .unwrap()
        .to_vec()
}

#[test]
fn a_drop_shadow_darkens_the_background_beside_the_layer_and_an_outline_rings_it() {
    let Some(mut r) = renderer() else { return };
    let shadow = |opacity, stroke| EffectDraw::Shadow {
        dx: 12.0,
        dy: 12.0,
        softness: 4.0,
        opacity,
        color: [0.0; 3],
        stroke,
        stroke_color: [1.0, 0.0, 0.0],
    };
    // Le carré va de 80 à 240 en x, de 45 à 135 en y ; à mi-taille, le décalage de 12 px (réglé à
    // la taille du calque) fait 6 px à l'écran : l'ombre déborde juste sous le carré.
    let out = render_on_white(&mut r, vec![shadow(0.8, 0.0)]);
    assert!(
        pixel(&out, 200, 138)[0] < 150,
        "ombre : {:?}",
        pixel(&out, 200, 138)
    );
    assert!(pixel(&out, 70, 35)[0] > 250, "rien en haut à gauche");
    let ring = render_on_white(&mut r, vec![shadow(0.0, 6.0)]);
    let [red, green, _, _] = pixel(&ring, 77, 90);
    assert!(red > 240 && green < 20, "contour rouge : {red} {green}");
}

#[test]
fn a_mosaic_makes_flat_blocks() {
    let Some(mut r) = renderer() else { return };
    let out = render_edge(&mut r, vec![EffectDraw::Mosaic { size: 40.0 }]);
    // Deux pixels du même bloc ont la même couleur.
    assert_eq!(pixel(&out, 1, 1), pixel(&out, 38, 38));
    // Le bord tombe entre deux blocs (160 = 4 × 40) : il reste net.
    assert!(pixel(&out, W / 2 - 1, 20)[0] < 5 && pixel(&out, W / 2 + 1, 20)[0] > 250);
}
