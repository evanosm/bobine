//! Plan de travail du viewer (0.6.2) : seul le viewer laisse voir ce qui sort du cadre. L'export
//! (et le rendu de référence) reste coupé au cadre, sur fond noir, au bit près.
#![allow(clippy::unwrap_used)] // code de test

use editor_render::{LayerDraw, LayerLook, OffscreenRenderer, Placement};

const W: u32 = 160;
const H: u32 = 90;

fn red_layer(scale: f32) -> LayerDraw {
    LayerDraw {
        key: "red".into(),
        source_size: (W, H),
        pixel_size: None,
        placement: Placement {
            scale,
            ..Placement::default()
        },
        opacity: 1.0,
        look: LayerLook::default(),
        blur: 0.0,
        effects: vec![],
        adjustment: false,
        mask: false,
        blend: None,
    }
}

fn render(scale: f32) -> Option<Vec<u8>> {
    let mut r = match OffscreenRenderer::new(W, H, false) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("pas de GPU disponible, test ignoré : {e}");
            return None;
        }
    };
    let red: Vec<u8> = (0..W * H).flat_map(|_| [255, 0, 0, 255]).collect();
    r.compositor().upload_rgba("red", W, H, &red);
    Some(
        r.render((W, H), [1.0, 1.0], &[red_layer(scale)])
            .unwrap()
            .to_vec(),
    )
}

#[test]
fn an_export_is_cut_at_the_frame_with_nothing_dimmed_around_it() {
    // Calque plus petit : tout ce qui l'entoure est du noir pur, pas un fond de plan de travail.
    let Some(small) = render(0.5) else { return };
    assert_eq!(&small[..4], &[0, 0, 0, 255]);
    let center = ((H / 2 * W + W / 2) * 4) as usize;
    assert_eq!(&small[center..center + 4], &[255, 0, 0, 255]);
    // Calque plus grand : la partie hors cadre est perdue, le cadre est plein.
    let Some(big) = render(2.0) else { return };
    assert!(big.chunks(4).all(|p| p == [255, 0, 0, 255]));
}
