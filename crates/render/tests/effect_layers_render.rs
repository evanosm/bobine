//! Calques d'effets (0.6-F) rendus pour de vrai sur le GPU : leur pile travaille l'image
//! composée de tout ce qui est dessiné avant eux (les pistes du dessous).
//! Sans adaptateur GPU (CI sans carte), les tests le disent et s'arrêtent sans échouer.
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

/// Un clip plein cadre (image envoyée sous la clé `key`) avec sa pile.
fn clip(key: &str, effects: Vec<EffectDraw>) -> LayerDraw {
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
        mask: false,
        blend: None,
    }
}

fn effect_layer(key: &str, effects: Vec<EffectDraw>, opacity: f32) -> LayerDraw {
    LayerDraw {
        adjustment: true,
        mask: false,
        opacity,
        ..clip(key, effects)
    }
}

fn flash(color: f32, amount: f32) -> EffectDraw {
    EffectDraw::Flash {
        color: [color; 3],
        amount,
    }
}

fn upload_grey(r: &mut OffscreenRenderer, key: &str, v: u8) {
    let grey: Vec<u8> = (0..W * H).flat_map(|_| [v, v, v, 255]).collect();
    r.compositor().upload_rgba(key, W, H, &grey);
}

fn render(r: &mut OffscreenRenderer, layers: &[LayerDraw]) -> Vec<u8> {
    r.render((W, H), [1.0, 1.0], layers).unwrap().to_vec()
}

fn pixel(img: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * W + x) * 4) as usize;
    [img[i], img[i + 1], img[i + 2], img[i + 3]]
}

fn worst_gap(a: &[u8], b: &[u8]) -> u8 {
    a.iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0)
}

#[test]
fn an_effect_layer_changes_the_picture_below_and_not_the_layers_above() {
    let Some(mut r) = renderer() else { return };
    upload_grey(&mut r, "below", 100);
    upload_grey(&mut r, "above", 100);
    // Le clip du dessus ne couvre que la moitié droite du cadre.
    let mut above = clip("above", vec![]);
    above.placement.position = [W as f32 * 0.5, 0.0];
    let out = render(
        &mut r,
        &[
            clip("below", vec![]),
            effect_layer("layer", vec![flash(1.0, 1.0)], 1.0),
            above,
        ],
    );
    assert!(
        pixel(&out, 20, H / 2)[..3].iter().all(|&c| c >= 254),
        "dessous : blanc"
    );
    let right = pixel(&out, W - 20, H / 2)[0];
    assert!(right.abs_diff(100) <= 2, "dessus : intact ({right})");
}

/// Décision 8 de la 0.6 : effets du clip, puis effets de piste (ajoutés à la fin de la pile du
/// clip par `editor_core::playback`), puis calques d'effets du plus bas au plus haut. Deux
/// flashs ne commutent pas : l'ordre se lit dans l'image.
#[test]
fn clip_then_track_then_effect_layers_from_bottom_to_top() {
    let Some(mut r) = renderer() else { return };
    upload_grey(&mut r, "clip", 120);
    let clip_effect = flash(0.0, 0.5);
    let track_effect = EffectDraw::Vignette {
        amount: 0.6,
        radius: 0.5,
        softness: 0.5,
        roundness: 1.0,
    };
    let (lower, upper) = (flash(1.0, 0.5), flash(0.0, 0.3));
    let layered = render(
        &mut r,
        &[
            clip("clip", vec![clip_effect, track_effect]),
            effect_layer("lower", vec![lower], 1.0),
            effect_layer("upper", vec![upper], 1.0),
        ],
    );
    let in_order = render(
        &mut r,
        &[clip("clip", vec![clip_effect, track_effect, lower, upper])],
    );
    let gap = worst_gap(&layered, &in_order);
    assert!(
        gap <= 2,
        "même image que la pile dans cet ordre (écart {gap})"
    );
    let reversed = render(
        &mut r,
        &[
            clip("clip", vec![clip_effect, track_effect]),
            effect_layer("upper", vec![upper], 1.0),
            effect_layer("lower", vec![lower], 1.0),
        ],
    );
    assert!(
        worst_gap(&layered, &reversed) > 10,
        "l'ordre des calques compte"
    );
}

#[test]
fn the_opacity_of_an_effect_layer_mixes_with_the_original_picture() {
    let Some(mut r) = renderer() else { return };
    upload_grey(&mut r, "clip", 0);
    let full = render(
        &mut r,
        &[
            clip("clip", vec![]),
            effect_layer("l", vec![flash(1.0, 1.0)], 1.0),
        ],
    );
    let half = render(
        &mut r,
        &[
            clip("clip", vec![]),
            effect_layer("l", vec![flash(1.0, 1.0)], 0.5),
        ],
    );
    let none = render(&mut r, &[clip("clip", vec![])]);
    let (full, half, none) = (
        pixel(&full, 50, 50)[0],
        pixel(&half, 50, 50)[0],
        pixel(&none, 50, 50)[0],
    );
    assert!(
        none < full && half > none + 40 && half < full - 40,
        "{none} < {half} < {full}"
    );
}

#[test]
fn an_effect_layer_without_effects_or_motion_changes_nothing() {
    let Some(mut r) = renderer() else { return };
    upload_grey(&mut r, "clip", 90);
    let plain = render(&mut r, &[clip("clip", vec![])]);
    let with_layer = render(
        &mut r,
        &[clip("clip", vec![]), effect_layer("l", vec![], 1.0)],
    );
    assert_eq!(worst_gap(&plain, &with_layer), 0);
}

#[test]
fn a_moving_effect_layer_shifts_the_picture_below_and_uncovers_black() {
    let Some(mut r) = renderer() else { return };
    upload_grey(&mut r, "clip", 200);
    let mut shaken = effect_layer("l", vec![], 1.0);
    // Tremblement figé : 40 px vers la droite (pixels de séquence = pixels ici).
    shaken.placement.position = [40.0, 0.0];
    let out = render(&mut r, &[clip("clip", vec![]), shaken]);
    assert!(
        pixel(&out, 10, H / 2)[0] <= 2,
        "bord gauche découvert : noir"
    );
    assert!(
        pixel(&out, 100, H / 2)[0].abs_diff(200) <= 2,
        "image décalée"
    );
}
