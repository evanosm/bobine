//! Flou de transition rendu pour de vrai sur le GPU.
//! Sans adaptateur GPU (CI sans carte), les tests le disent et s'arrêtent sans échouer.

use editor_render::{LayerDraw, LayerLook, OffscreenRenderer, Placement};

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

fn layer(size: (u32, u32), pixel_size: Option<[f32; 2]>, blur: f32) -> LayerDraw {
    LayerDraw {
        key: "clip".into(),
        source_size: size,
        pixel_size,
        placement: Placement::default(),
        opacity: 1.0,
        look: LayerLook::default(),
        blur,
        effects: Vec::new(),
        adjustment: false,
        mask: false,
        blend: None,
    }
}

#[test]
fn an_opaque_layer_without_blur_round_trips_through_the_linear_pipeline() {
    let Some(mut r) = renderer() else { return };
    let grey: Vec<u8> = (0..W * H).flat_map(|_| [120u8, 60, 200, 255]).collect();
    r.compositor().upload_rgba("clip", W, H, &grey);
    let out = r
        .render((W, H), [1.0, 1.0], &[layer((W, H), None, 0.0)])
        .unwrap()
        .to_vec();
    let worst = out
        .iter()
        .zip(&grey)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0);
    assert!(worst <= 2, "l'image change sans flou (écart {worst})");
}

#[test]
fn a_graphic_layer_gets_a_margin_so_a_blur_spreads_beyond_its_edges() {
    let Some(mut r) = renderer() else { return };
    // Carré blanc opaque de 80 × 80 au centre d'une séquence de 320 × 180.
    let square = vec![255u8; 80 * 80 * 4];
    r.compositor()
        .upload_rgba_premultiplied("clip", 80, 80, &square);
    let draw = |blur| layer((80, 80), Some([80.0, 80.0]), blur);
    let sharp = r.render((W, H), [1.0, 1.0], &[draw(0.0)]).unwrap().to_vec();
    let soft = r
        .render((W, H), [1.0, 1.0], &[draw(30.0)])
        .unwrap()
        .to_vec();
    // Pixel juste à gauche du carré (x = 118, y = 90) : noir sans flou, éclairci avec.
    let at = |img: &[u8]| img[((90 * W + 118) * 4) as usize];
    assert_eq!(at(&sharp), 0);
    assert!(at(&soft) > 10, "le flou doit déborder du carré (marge)");
}

#[test]
fn a_blurred_video_layer_keeps_bright_edges() {
    let Some(mut r) = renderer() else { return };
    let grey: Vec<u8> = (0..W * H).flat_map(|_| [200u8, 200, 200, 255]).collect();
    r.compositor().upload_rgba("clip", W, H, &grey);
    let out = r
        .render((W, H), [1.0, 1.0], &[layer((W, H), None, 40.0)])
        .unwrap()
        .to_vec();
    // Coin haut gauche : pas de bord sombre (échantillonnage « clamp to edge »).
    assert!(out[0] >= 198, "bord assombri : {}", out[0]);
}

#[test]
fn a_zoomed_layer_with_an_almost_zero_blur_stays_as_sharp_as_without_effect() {
    // Hotfix 2026-11-29 : un calque agrandi était aplati à sa taille de base puis agrandi, donc
    // moins net ; il redevenait net d'un coup quand le flou d'une transition arrivait à zéro.
    let Some(mut r) = renderer() else { return };
    // Vidéo en rayures verticales d'un pixel, deux fois plus grande que la séquence.
    let (sw, sh) = (W * 2, H * 2);
    let stripes: Vec<u8> = (0..sw * sh)
        .flat_map(|i| {
            if i % 2 == 0 {
                [255u8, 255, 255, 255]
            } else {
                [0, 0, 0, 255]
            }
        })
        .collect();
    r.compositor().upload_rgba("clip", sw, sh, &stripes);
    let zoomed = |blur| LayerDraw {
        placement: Placement {
            scale: 2.0,
            ..Placement::default()
        },
        ..layer((sw, sh), None, blur)
    };
    let direct = r
        .render((W, H), [1.0, 1.0], &[zoomed(0.0)])
        .unwrap()
        .to_vec();
    let flattened = r
        .render((W, H), [1.0, 1.0], &[zoomed(0.05)])
        .unwrap()
        .to_vec();
    let mean = direct
        .iter()
        .zip(&flattened)
        .map(|(a, b)| f64::from(a.abs_diff(*b)))
        .sum::<f64>()
        / direct.len() as f64;
    assert!(
        mean < 8.0,
        "le calque aplati perd sa netteté (écart moyen {mean:.1}/255)"
    );
}
