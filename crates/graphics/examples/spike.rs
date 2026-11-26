//! Spike V3 (knowledge/12) : 1080×1920, 4 mots animés en pop, contour 8 px et ombre.
//! `cargo run -p editor-graphics --release --example spike -- [sortie.png]`
//! Affiche le temps de rendu par image (budget à 60 i/s : 16,7 ms) et écrit l'image 9.

#![allow(clippy::unwrap_used)] // outil de mesure

use editor_core::graphics::*;
use editor_graphics::*;
use std::time::Instant;

fn main() {
    let mut renderer = Renderer::new();
    let mut style = TextStyle {
        font_family: "Montserrat".into(),
        font_weight: 900,
        font_size: 130.0,
        uppercase: true,
        max_width: 1000.0,
        reveal_effect: RevealEffect::Pop,
        ..TextStyle::default()
    };
    style.stroke.enabled = true;
    style.stroke.width = 8.0;
    style.shadow.enabled = true;
    let text = "ceci est un test";
    let frames = 240;
    let mut times = Vec::new();
    for frame in 0..frames {
        let start = Instant::now();
        // Un mot toutes les 6 images, pop sur 12 images : chaque mot a son propre avancement.
        let looks: Vec<UnitLook> = (0..4)
            .map(|word| {
                let p = ((frame % 60) as f32 - word as f32 * 6.0) / 12.0;
                effect_look(p, RevealEffect::Pop, style.font_size)
            })
            .collect();
        let raster = renderer.render_text(&TextRequest {
            text,
            style: &style,
            looks: &looks,
            scale: 1.0,
            animators: &[],
            extent: Default::default(),
            path: None,
        });
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        if frame == 9
            && let Some(path) = std::env::args().nth(1)
        {
            write_png(&path, &raster);
        }
    }
    times.sort_by(|a, b| a.total_cmp(b));
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    println!(
        "{frames} images : moyenne {mean:.2} ms, médiane {:.2} ms, p95 {:.2} ms, max {:.2} ms",
        times[times.len() / 2],
        times[times.len() * 95 / 100],
        times[times.len() - 1]
    );
}

fn write_png(path: &str, raster: &Raster) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, raster.width, raster.height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    // Le PNG attend un alpha NON prémultiplié.
    let mut straight = raster.pixels.clone();
    for p in straight.chunks_mut(4) {
        if p[3] > 0 && p[3] < 255 {
            for c in 0..3 {
                p[c] = ((u32::from(p[c]) * 255) / u32::from(p[3])) as u8;
            }
        }
    }
    writer.write_image_data(&straight).unwrap();
}
