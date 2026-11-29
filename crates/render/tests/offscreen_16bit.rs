//! Export 10 bits : la cible `Rgba16Unorm` du rendu hors écran doit vraiment être dessinée.
//! Sans `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES`, wgpu 30 refusait cette cible de rendu sous
//! Metal et le rendu renvoyait une image entièrement nulle (alpha compris), sans autre signe que
//! des erreurs de validation journalisées. Sans GPU 16 bits, le test s'arrête sans échouer.
#![allow(clippy::unwrap_used)] // code de test

use editor_render::{LayerDraw, LayerLook, OffscreenRenderer, Placement};

#[test]
fn a_sixteen_bit_offscreen_render_draws_the_layer_like_the_eight_bit_one() {
    let (Ok(mut eight), Ok(mut sixteen)) = (
        OffscreenRenderer::new(64, 64, false),
        OffscreenRenderer::new(64, 64, true),
    ) else {
        eprintln!("pas de GPU 16 bits : test ignoré");
        return;
    };
    let layer = || LayerDraw {
        key: "clip".into(),
        source_size: (64, 64),
        pixel_size: None,
        placement: Placement::default(),
        opacity: 1.0,
        look: LayerLook::default(),
        blur: 0.0,
        effects: Vec::new(),
        adjustment: false,
        mask: false,
        blend: None,
    };
    let image = vec![200u8; 64 * 64 * 4];
    eight.compositor().upload_rgba("clip", 64, 64, &image);
    sixteen.compositor().upload_rgba("clip", 64, 64, &image);
    let low = eight
        .render((64, 64), [1.0, 1.0], &[layer()])
        .unwrap()
        .to_vec();
    let high = sixteen
        .render((64, 64), [1.0, 1.0], &[layer()])
        .unwrap()
        .to_vec();
    assert_eq!(high.len(), low.len() * 2);
    // Premier pixel : chaque canal 16 bits (petit-boutiste) vaut celui de 8 bits, à 1 niveau près.
    for channel in 0..4 {
        let wide = u16::from_le_bytes([high[channel * 2], high[channel * 2 + 1]]);
        let narrow = i32::from(low[channel]);
        assert!(
            (i32::from(wide) / 257 - narrow).abs() <= 1,
            "canal {channel} : {wide} contre {narrow}"
        );
    }
    assert_eq!(&high[6..8], &[255, 255], "alpha opaque");
}
