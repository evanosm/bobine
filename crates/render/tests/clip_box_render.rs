//! « Rogner au cadre » d'un groupe (0.6-G) rendu sur le GPU : la zone du groupe, coins arrondis
//! compris, masque l'enfant au pixel, même tourné. Sans GPU, le test le dit et s'arrête.
#![allow(clippy::unwrap_used)] // code de test

use editor_render::{ClipBox, LayerDraw, LayerLook, OffscreenRenderer, ParentPlacement, Placement};

const W: u32 = 320;
const H: u32 = 180;

fn pixel(img: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * W + x) * 4) as usize;
    [img[i], img[i + 1], img[i + 2], img[i + 3]]
}

#[test]
fn a_clip_box_masks_a_turned_child_with_rounded_corners() {
    let mut r = match OffscreenRenderer::new(W, H, false) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("pas de GPU disponible, test ignoré : {e}");
            return;
        }
    };
    let white: Vec<u8> = (0..W * H).flat_map(|_| [255, 255, 255, 255]).collect();
    r.compositor().upload_rgba("child", W, H, &white);
    // Enfant plein cadre, tourné de 30° (il couvre tout le cadre agrandi), dans un groupe dont
    // la boîte fait 200 × 100 au centre, coins de 40. Le parent décale le tout de 10 px à droite.
    let child = LayerDraw {
        key: "child".into(),
        source_size: (W, H),
        pixel_size: None,
        placement: Placement {
            scale: 2.0,
            rotation_deg: 30.0,
            parent: ParentPlacement {
                offset: [10.0, 0.0],
                ..ParentPlacement::default()
            },
            ..Placement::default()
        },
        opacity: 1.0,
        look: LayerLook {
            clip_boxes: vec![ClipBox {
                half: [100.0, 50.0],
                radius: 40.0,
                to_box: ParentPlacement::default(),
            }],
            ..LayerLook::default()
        },
        blur: 0.0,
        effects: vec![],
        adjustment: false,
        mask: false,
        blend: None,
    };
    let out = r.render((W, H), [1.0, 1.0], &[child]).unwrap().to_vec();
    let (cx, cy) = (W / 2 + 10, H / 2);
    // Au centre de la boîte : dessiné.
    assert!(pixel(&out, cx, cy)[0] > 250);
    // Hors de la boîte (à gauche, en bas) : rien, même si l'enfant tourné couvre ce pixel.
    assert!(pixel(&out, cx - 110, cy)[0] < 5);
    assert!(pixel(&out, cx, cy + 60)[0] < 5);
    // Dans le rectangle mais dans un coin arrondi : rien ; juste à l'intérieur du bord : dessiné.
    assert!(pixel(&out, cx - 97, cy - 47)[0] < 5);
    assert!(pixel(&out, cx - 95, cy)[0] > 250);
}

#[test]
fn two_nested_clip_boxes_keep_only_their_intersection() {
    let mut r = match OffscreenRenderer::new(W, H, false) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("pas de GPU disponible, test ignoré : {e}");
            return;
        }
    };
    let white: Vec<u8> = (0..W * H).flat_map(|_| [255, 255, 255, 255]).collect();
    r.compositor().upload_rgba("child", W, H, &white);
    // Groupe direct : 200 × 100 au centre. Groupe du dessus : 120 × 160, dont le repère est
    // décalé de 30 px à droite de celui du groupe direct. Reste : x de -90 à 30, y de -50 à 50.
    let child = LayerDraw {
        key: "child".into(),
        source_size: (W, H),
        pixel_size: None,
        placement: Placement::default(),
        opacity: 1.0,
        look: LayerLook {
            clip_boxes: vec![
                ClipBox {
                    half: [100.0, 50.0],
                    radius: 0.0,
                    to_box: ParentPlacement::default(),
                },
                ClipBox {
                    half: [60.0, 80.0],
                    radius: 0.0,
                    to_box: ParentPlacement {
                        offset: [30.0, 0.0],
                        ..ParentPlacement::default()
                    },
                },
            ],
            ..LayerLook::default()
        },
        blur: 0.0,
        effects: vec![],
        adjustment: false,
        mask: false,
        blend: None,
    };
    let out = r.render((W, H), [1.0, 1.0], &[child]).unwrap().to_vec();
    let (cx, cy) = (W / 2, H / 2);
    assert!(pixel(&out, cx - 80, cy)[0] > 250);
    assert!(pixel(&out, cx, cy + 45)[0] > 250);
    // Dans la boîte directe mais hors de celle du dessus, et l'inverse.
    assert!(pixel(&out, cx + 50, cy)[0] < 5);
    assert!(pixel(&out, cx - 95, cy)[0] < 5);
    assert!(pixel(&out, cx, cy + 60)[0] < 5);
}
