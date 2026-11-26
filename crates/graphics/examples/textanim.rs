//! 0.3 : planche des animateurs de texte et du texte sur un tracé, pour juger à l'œil.
//! `cargo run -p editor-graphics --release --example textanim -- <dossier>`
//! Écrit `cascade.png` (lettres en vague, flou, couleur), `outlines.png` (contours et ombres
//! multiples) et `path.png` (texte sur un arc). Affiche aussi le temps de rendu.

#![allow(clippy::unwrap_used)] // outil de mesure

use editor_core::graphics::*;
use editor_core::model::{Animatable, Vec2};
use editor_core::text_animators::BezierPoint;
use editor_core::text_animators::*;
use editor_core::time::Flicks;
use editor_graphics::*;
use std::time::Instant;

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let mut renderer = Renderer::new();
    let mut style = TextStyle::default();
    style.stroke.enabled = true;

    let mut wave = TextAnimator::new("a");
    wave.shape = SelectorShape::Smooth;
    wave.start = Animatable::Static(20.0);
    wave.end = Animatable::Static(70.0);
    wave.position = Animatable::Static(Vec2 { x: 0.0, y: -60.0 });
    wave.rotation = Animatable::Static(-15.0);
    wave.scale = Animatable::Static(1.3);
    wave.fill = Some("#FF3355".into());
    let mut fog = TextAnimator::new("b");
    fog.shape = SelectorShape::RampUp;
    fog.start = Animatable::Static(70.0);
    fog.blur = Animatable::Static(18.0);
    fog.opacity = Animatable::Static(0.3);
    let list = [wave, fog];
    let start = Instant::now();
    let raster = draw(&mut renderer, "BONJOUR LE MONDE", &style, &list, None);
    println!("cascade : {:.2} ms", start.elapsed().as_secs_f64() * 1000.0);
    write_png(&format!("{dir}/cascade.png"), &raster);

    let mut layered = style.clone();
    layered.extra_strokes = vec![
        StrokeStyle {
            enabled: true,
            color: "#FF3355".into(),
            width: 10.0,
        },
        StrokeStyle {
            enabled: true,
            color: "#FFE600".into(),
            width: 8.0,
        },
    ];
    layered.shadow.enabled = true;
    layered.extra_shadows = vec![ShadowStyle {
        enabled: true,
        color: "#3355FFFF".into(),
        offset: Vec2 { x: 24.0, y: 24.0 },
        blur: 0.0,
    }];
    let raster = draw(&mut renderer, "Contours", &layered, &[], None);
    write_png(&format!("{dir}/outlines.png"), &raster);

    let point = |x: f32, y: f32, hx: f32, hy: f32| BezierPoint {
        position: Vec2 { x, y },
        in_handle: Vec2 { x: -hx, y: -hy },
        out_handle: Vec2 { x: hx, y: hy },
    };
    let arc = PathFrame {
        points: vec![
            point(-500.0, 150.0, 0.0, -250.0),
            point(0.0, -250.0, 280.0, 0.0),
            point(500.0, 150.0, 0.0, 250.0),
        ],
        closed: false,
        offset: 0.0,
    };
    let start = Instant::now();
    let raster = draw(&mut renderer, "Texte sur un arc", &style, &[], Some(&arc));
    println!("tracé : {:.2} ms", start.elapsed().as_secs_f64() * 1000.0);
    write_png(&format!("{dir}/path.png"), &raster);
}

fn draw(
    renderer: &mut Renderer,
    text: &str,
    style: &TextStyle,
    animators: &[TextAnimator],
    path: Option<&PathFrame>,
) -> Raster {
    let frames: Vec<_> = animators
        .iter()
        .map(|a| evaluate(a, Flicks::ZERO))
        .collect();
    renderer.render_text(&TextRequest {
        text,
        style,
        looks: &[],
        scale: 1.0,
        animators: &frames,
        extent: extent(animators),
        path,
    })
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
