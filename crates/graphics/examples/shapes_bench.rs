//! 0.6-B : budget « 10 formes animées en 1080p tiennent dans l'image à 60 i/s » (plan 0.6 §4),
//! côté dessin CPU (le seul coût propre aux formes : la composition GPU est celle de tout calque).
//! `cargo run -p editor-graphics --release --example shapes_bench`
//!
//! Dix formes de 260 à 520 px (rectangle arrondi en dégradé, ellipse, polygone, étoile, tracé
//! libre ; remplissage et contour) dont le trim path ET la taille changent à chaque image : le
//! pire cas, chaque forme est redessinée à chaque image (une forme qui ne fait que bouger,
//! tourner ou suivre un comportement n'est dessinée qu'une fois). 240 images (4 s à 60 i/s).

#![allow(clippy::unwrap_used)] // outil de mesure

use editor_core::Flicks;
use editor_core::model::{Animatable, Easing, Keyframe, Vec2};
use editor_core::path::{BezierPath, BezierPoint};
use editor_core::shapes::*;
use editor_graphics::ShapeRenderer;
use std::time::Instant;

fn keys(a: f32, b: f32) -> Animatable<f32> {
    Animatable::Keyframed(vec![
        Keyframe {
            tangents: None,
            time: Flicks::ZERO,
            value: a,
            easing: Easing::Linear,
        },
        Keyframe {
            tangents: None,
            time: Flicks::from_seconds(4),
            value: b,
            easing: Easing::Linear,
        },
    ])
}

fn shape(n: usize) -> ShapeSource {
    let side = 260.0 + 26.0 * n as f32;
    let size = Animatable::Keyframed(vec![
        Keyframe {
            tangents: None,
            time: Flicks::ZERO,
            value: Vec2 {
                x: side * 0.8,
                y: side * 0.6,
            },
            easing: Easing::Linear,
        },
        Keyframe {
            tangents: None,
            time: Flicks::from_seconds(4),
            value: Vec2 { x: side, y: side },
            easing: Easing::Linear,
        },
    ]);
    let geometry = match n % 5 {
        0 => ShapeGeometry::Rectangle {
            size,
            corner_radius: Animatable::Static(side / 8.0),
        },
        1 => ShapeGeometry::Ellipse { size },
        2 => ShapeGeometry::Polygon {
            sides: 6,
            radius: keys(side * 0.3, side / 2.0),
        },
        3 => ShapeGeometry::Star {
            points: 5,
            radius: keys(side * 0.3, side / 2.0),
            inner_radius: Animatable::Static(side / 5.0),
        },
        _ => {
            let h = side / 2.0;
            let curve = |x: f32, y: f32| BezierPoint {
                position: Vec2 { x, y },
                in_handle: Vec2 {
                    x: -h / 2.0,
                    y: 0.0,
                },
                out_handle: Vec2 { x: h / 2.0, y: 0.0 },
            };
            ShapeGeometry::Path {
                path: Animatable::Static(BezierPath {
                    points: vec![curve(-h, 0.0), curve(0.0, -h), curve(h, 0.0), curve(0.0, h)],
                    closed: true,
                }),
            }
        }
    };
    ShapeSource {
        geometry,
        fill: Some(ShapePaint::LinearGradient {
            start: Vec2 {
                x: -side / 2.0,
                y: 0.0,
            },
            end: Vec2 {
                x: side / 2.0,
                y: 0.0,
            },
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: "#E5484D".into(),
                },
                GradientStop {
                    offset: 1.0,
                    color: "#3E63DD".into(),
                },
            ],
        }),
        stroke: Some(ShapeStroke {
            paint: ShapePaint::Solid {
                color: "#FFFFFF".into(),
            },
            width: Animatable::Static(12.0),
            join: LineJoin::Round,
            cap: LineCap::Round,
        }),
        trim: TrimPath {
            end: keys(0.0, 1.0),
            ..TrimPath::default()
        },
    }
}

fn main() {
    let shapes: Vec<ShapeSource> = (0..10).map(shape).collect();
    let mut renderer = ShapeRenderer::new();
    let frames = 240;
    let mut worst = 0.0f64;
    let mut total = 0.0f64;
    for i in 0..frames {
        let local = Flicks(Flicks::from_seconds(4).0 * i / frames);
        let start = Instant::now();
        for s in &shapes {
            let raster = renderer.render(&shape_at(s, local), 1.0);
            std::hint::black_box(raster);
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        worst = worst.max(ms);
        total += ms;
    }
    println!(
        "10 formes redessinées par image (1080p, échelle 1) : moyenne {:.2} ms, pire {:.2} ms, budget 16,7 ms",
        total / frames as f64,
        worst
    );
}
