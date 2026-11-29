//! Temps GPU des effets d'image d'un clip (0.5, lot E2), sans fenêtre.
//!
//!   cargo run -p editor-render --release --example effects_bench -- [largeur] [hauteur]
//!
//! Compose une vidéo plein cadre (NV12) dans une image de `largeur` × `hauteur` (défaut 1920 ×
//! 1080, la taille d'un export 1080p), sans effet puis avec plusieurs piles. Frames envoyées une
//! seule fois : seul le coût GPU est mesuré (temps médian par horodatage, bench/RESULTS.md).

use editor_render::{
    ColorValues, Compositor, EffectDraw, Frame, LayerDraw, LayerLook, Matrix, Placement,
    TransferFn, ViewportRect, YuvColor, YuvFrame,
};

const FRAMES: u32 = 60;

/// Horodatages GPU autour du compositing : deux passes vides (Apple Silicon n'horodate qu'aux
/// limites des passes).
struct GpuTimer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
}

impl GpuTimer {
    fn new(device: &wgpu::Device) -> Self {
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bench timer"),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        GpuTimer {
            set: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("bench timer"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            read: buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
        }
    }

    fn mark(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, index: u32) {
        let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("bench timer"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                query_set: &self.set,
                beginning_of_pass_write_index: (index == 0).then_some(0),
                end_of_pass_write_index: (index == 1).then_some(1),
            }),
            ..Default::default()
        });
    }

    fn resolve(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.resolve_query_set(&self.set, 0..2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, 16);
    }

    fn read_ms(
        &self,
        device: &wgpu::Device,
        period_ns: f32,
    ) -> Result<f64, Box<dyn std::error::Error>> {
        let slice = self.read.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely())?;
        let ticks = {
            let data = slice.get_mapped_range()?;
            let at =
                |i: usize| u64::from_le_bytes(data[i * 8..i * 8 + 8].try_into().unwrap_or([0; 8]));
            at(1).saturating_sub(at(0))
        };
        self.read.unmap();
        Ok(ticks as f64 * f64::from(period_ns) / 1.0e6)
    }
}

/// Les piles mesurées : un nom, les effets du clip (effets de piste compris : ils s'ajoutent à
/// la fin de sa pile) et ceux des calques d'effets posés au-dessus (0.6-F), dans l'ordre.
type Stack = (&'static str, Vec<EffectDraw>, Vec<Vec<EffectDraw>>);

fn stacks() -> Vec<Stack> {
    let color = EffectDraw::Color(ColorValues {
        contrast: 0.12,
        vibrance: 0.15,
        ..ColorValues::default()
    });
    let look = EffectDraw::Color(ColorValues {
        contrast: 0.2,
        saturation: -0.1,
        highlights: -0.2,
        split_shadows: 190.0,
        split_highlights: 30.0,
        split_amount: 0.35,
        ..ColorValues::default()
    });
    let vignette = EffectDraw::Vignette {
        amount: 0.25,
        radius: 0.85,
        softness: 0.6,
        roundness: 1.0,
    };
    let flash = EffectDraw::Flash {
        color: [1.0; 3],
        amount: 0.5,
    };
    let mut list: Vec<Stack> = vec![
        ("aucun effet", vec![]),
        ("couleur", vec![color]),
        (
            "flou 12 px",
            vec![EffectDraw::Blur {
                radius: 12.0,
                transparent: false,
            }],
        ),
        (
            "flou 40 px",
            vec![EffectDraw::Blur {
                radius: 40.0,
                transparent: false,
            }],
        ),
        (
            "5 effets (filtre, couleur, vignette, flou 12, flash)",
            vec![
                look,
                color,
                vignette,
                EffectDraw::Blur {
                    radius: 12.0,
                    transparent: false,
                },
                flash,
            ],
        ),
        (
            "7 effets (+ flou 40, flou de mouvement)",
            vec![
                look,
                color,
                vignette,
                EffectDraw::Blur {
                    radius: 12.0,
                    transparent: false,
                },
                flash,
                EffectDraw::Blur {
                    radius: 40.0,
                    transparent: false,
                },
                EffectDraw::MotionBlur { dx: 18.0, dy: 6.0 },
            ],
        ),
    ]
    .into_iter()
    .map(|(name, effects)| (name, effects, Vec::new()))
    .collect();
    list.push((
        "5 effets répartis (clip 2, piste 1, deux calques d'effets)",
        vec![look, color, vignette],
        vec![
            vec![EffectDraw::Blur {
                radius: 12.0,
                transparent: false,
            }],
            vec![flash],
        ],
    ));
    list.push((
        "un calque d'effets (couleur) sur la vidéo",
        vec![],
        vec![vec![color]],
    ));
    // Refonte des effets (FX-1, FX-2) : chaque nouvel effet seul, puis cinq empilés.
    let glow = EffectDraw::Glow {
        threshold: 0.6,
        radius: 24.0,
        strength: 0.8,
        tint: [1.0; 3],
    };
    let grain = EffectDraw::Grain {
        amount: 0.12,
        size: 1.5,
        color: false,
        seed: 1,
        frame: 0,
    };
    let chroma = EffectDraw::Chromatic {
        dx: 4.0,
        dy: 0.0,
        edges: true,
    };
    let sharpen = EffectDraw::Sharpen {
        amount: 0.6,
        radius: 1.5,
    };
    let radial = EffectDraw::RadialBlur {
        spin: false,
        center: [0.0, 0.0],
        amount: 0.2,
    };
    let directional = EffectDraw::DirectionalBlur { dx: 40.0, dy: 0.0 };
    // FX-3, FX-4.
    let mut s_curve: [f32; 20] = std::array::from_fn(|i| (i % 5) as f32 / 4.0);
    s_curve[1] = 0.18;
    s_curve[3] = 0.82;
    let key = EffectDraw::ChromaKey {
        color: [0.0, 0.69, 0.25],
        tolerance: 0.12,
        softness: 0.08,
        spill: 0.6,
    };
    let shadow = EffectDraw::Shadow {
        dx: 8.5,
        dy: 8.5,
        softness: 16.0,
        opacity: 0.5,
        color: [0.0; 3],
        stroke: 4.0,
        stroke_color: [1.0; 3],
    };
    let glitch = EffectDraw::Glitch {
        amount: 0.25,
        block: 12.0,
        rgb: 5.0,
        seed: 1,
        step: 0,
    };
    for (name, effects) in [
        ("lueur", vec![glow]),
        ("grain", vec![grain]),
        ("aberration chromatique", vec![chroma]),
        ("netteté", vec![sharpen]),
        ("flou radial", vec![radial]),
        ("flou directionnel 40 px", vec![directional]),
        ("glitch", vec![glitch]),
        ("courbes", vec![EffectDraw::Curves { points: s_curve }]),
        ("clé chroma", vec![key]),
        ("ombre portée", vec![shadow]),
        ("mosaïque", vec![EffectDraw::Mosaic { size: 24.0 }]),
        (
            "5 effets FX-3/4 (clé, courbes, ombre, mosaïque, lueur)",
            vec![
                key,
                EffectDraw::Curves { points: s_curve },
                shadow,
                EffectDraw::Mosaic { size: 24.0 },
                glow,
            ],
        ),
        (
            "5 effets FX (couleur, netteté, lueur, aberration, grain)",
            vec![color, sharpen, glow, chroma, grain],
        ),
    ] {
        list.push((name, effects, Vec::new()));
    }
    list
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let width: u32 = args.next().map_or(Ok(1920), |a| a.parse())?;
    let height: u32 = args.next().map_or(Ok(1080), |a| a.parse())?;

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))?;
    println!("GPU : {}", adapter.get_info().name);
    let timestamps = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: if timestamps {
            wgpu::Features::TIMESTAMP_QUERY
        } else {
            wgpu::Features::empty()
        },
        ..Default::default()
    }))?;
    let timer = timestamps.then(|| GpuTimer::new(&device));
    let format = wgpu::TextureFormat::Bgra8Unorm;
    let mut compositor = Compositor::new(&device, &queue, format, false);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());

    // Une frame NV12 de la taille de l'image, avec un dégradé (le contenu ne change pas le coût).
    let (w, h) = (width, height);
    let y: Vec<u8> = (0..w * h).map(|i| (i % 220 + 16) as u8).collect();
    let uv = vec![128u8; (w * h / 2) as usize];
    let frame = YuvFrame {
        width: w,
        height: h,
        ten_bit: false,
        y: &y,
        uv: &uv,
    };
    let color = YuvColor {
        full_range: false,
        matrix: Matrix::default(),
        transfer: TransferFn::default(),
    };
    compositor.upload_yuv("clip", &frame, color, 0);
    let frame_info = Frame {
        canvas: (w, h),
        compose: (w, h),
        viewport: ViewportRect {
            x: 0.0,
            y: 0.0,
            width: width as f32,
            height: height as f32,
        },
        frame_scale: [1.0, 1.0],
        frame_offset: [0.0, 0.0],
        outside: None,
        background: [0.0; 3],
    };

    println!("image {width}×{height}, {FRAMES} images par mesure (médianes)");
    for (name, effects, layers) in stacks() {
        let mut draws = vec![LayerDraw {
            key: "clip".into(),
            source_size: (w, h),
            pixel_size: None,
            placement: Placement::default(),
            opacity: 1.0,
            look: LayerLook::default(),
            blur: 0.0,
            effects,
            adjustment: false,
            mask: false,
            blend: None,
        }];
        for (i, effects) in layers.into_iter().enumerate() {
            draws.push(LayerDraw {
                key: format!("layer{i}"),
                effects,
                adjustment: true,
                mask: false,
                ..draws[0].clone()
            });
        }
        let mut gpu_ms: Vec<f64> = Vec::new();
        let mut wall_ms: Vec<f64> = Vec::new();
        for n in 0..FRAMES + 10 {
            let started = std::time::Instant::now();
            let mut encoder = device.create_command_encoder(&Default::default());
            if let Some(t) = &timer {
                t.mark(&mut encoder, &view, 0);
            }
            compositor.draw(&mut encoder, &view, &frame_info, &draws);
            if let Some(t) = &timer {
                t.mark(&mut encoder, &view, 1);
                t.resolve(&mut encoder);
            }
            queue.submit([encoder.finish()]);
            device.poll(wgpu::PollType::wait_indefinitely())?;
            // Les 10 premières images chauffent les pipelines et les textures.
            if n >= 10 {
                wall_ms.push(started.elapsed().as_secs_f64() * 1000.0);
                if let Some(t) = &timer {
                    gpu_ms.push(t.read_ms(&device, queue.get_timestamp_period())?);
                }
            }
        }
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied()
        };
        let show = |m: Option<f64>| m.map_or(String::from("?"), |m| format!("{m:.2} ms"));
        println!(
            "  {name:<55} GPU {:>9}   mur {:>9}",
            show(median(gpu_ms)),
            show(median(wall_ms))
        );
    }
    Ok(())
}
