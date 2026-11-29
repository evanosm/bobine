//! Temps GPU du compositing du viewer selon la qualité de lecture (0.3), sans fenêtre.
//!
//!   cargo run -p editor-render --release --example compose_bench -- [largeur] [hauteur] [calques] [fixe]
//!
//! Compose `calques` vidéos 4K (NV12, comme le scénario `multitrack`) dans un cadre affiché de
//! `largeur` × `hauteur` pixels (défaut : 2880 × 1620, un viewer plein écran Retina), à 1, 1/2
//! et 1/4 du cadre. Chaque image : envoi des frames (comme en lecture), compositing, attente du
//! GPU. Affiche le temps moyen par image et la part de l'envoi des frames (bench/RESULTS.md).

use editor_render::{
    Compositor, Frame, LayerDraw, LayerLook, Matrix, Placement, TransferFn, ViewportRect, YuvColor,
    YuvFrame, compose_size_in,
};
use std::time::{Duration, Instant};

const FRAMES: u32 = 120;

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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let width: u32 = args.next().map_or(Ok(2880), |a| a.parse())?;
    let height: u32 = args.next().map_or(Ok(1620), |a| a.parse())?;
    let layers: usize = args.next().map_or(Ok(3), |a| a.parse())?;
    // `fixe` : frames envoyées une seule fois (mesure le compositing seul).
    let fixed = args.next().is_some_and(|mode| mode == "fixe");

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))?;
    println!("GPU : {}", adapter.get_info().name);
    // Temps GPU par horodatage (médiane) quand l'adaptateur le permet : le temps mur est
    // faussé sur une machine chargée.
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

    // Une frame 4K NV12 grise avec un dégradé (le contenu ne change pas le coût).
    let (w, h) = (3840u32, 2160u32);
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
    let draws: Vec<LayerDraw> = (0..layers)
        .map(|i| LayerDraw {
            key: format!("clip{i}"),
            source_size: (w, h),
            pixel_size: None,
            placement: Placement {
                scale: 1.0 - 0.3 * i as f32,
                rotation_deg: 4.0 * i as f32,
                ..Placement::default()
            },
            opacity: if i == 0 { 1.0 } else { 0.8 },
            look: LayerLook::default(),
            blur: 0.0,
            effects: Vec::new(),
            adjustment: false,
            mask: false,
            blend: None,
        })
        .collect();
    let viewport = ViewportRect {
        x: 0.0,
        y: 0.0,
        width: width as f32,
        height: height as f32,
    };

    println!("cadre affiché {width}×{height}, {layers} calque(s) 4K, {FRAMES} images par mesure");
    // Cadre seul (avant), puis plan de travail (0.6.2) : le même cadre dans une zone visible plus
    // grande de 48 px de chaque côté, 96 px en haut et en bas (marge de « Ajuster »).
    let area = ViewportRect {
        x: 0.0,
        y: 0.0,
        width: width as f32 + 96.0,
        height: height as f32 + 144.0,
    };
    for (work, scale) in [(false, 1.0f32), (true, 1.0), (false, 0.5), (true, 0.5)] {
        let (region, outside, frame_scale) = if work {
            (
                area,
                Some(0.5),
                [viewport.width / area.width, viewport.height / area.height],
            )
        } else {
            (viewport, None, [1.0, 1.0])
        };
        let compose = compose_size_in(region, viewport, (w, h), scale);
        let mut total = Duration::ZERO;
        let mut upload = Duration::ZERO;
        let mut gpu_ms: Vec<f64> = Vec::new();
        for n in 0..FRAMES + 10 {
            let started = Instant::now();
            for draw in draws.iter().filter(|_| !fixed || n == 0) {
                compositor.upload_yuv(&draw.key, &frame, color, 0);
            }
            let uploaded = started.elapsed();
            let mut encoder = device.create_command_encoder(&Default::default());
            let frame_info = Frame {
                canvas: (w, h),
                compose,
                viewport: region,
                frame_scale,
                frame_offset: [0.0, 0.0],
                outside,
                background: [0.1; 3],
            };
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
            if n >= 10 {
                // Les 10 premières images chauffent les pipelines et les textures.
                total += started.elapsed();
                upload += uploaded;
                if let Some(t) = &timer {
                    gpu_ms.push(t.read_ms(&device, queue.get_timestamp_period())?);
                }
            }
        }
        let ms = |d: Duration| d.as_secs_f64() * 1000.0 / f64::from(FRAMES);
        gpu_ms.sort_by(f64::total_cmp);
        let gpu = gpu_ms
            .get(gpu_ms.len() / 2)
            .map_or(String::new(), |m| format!(", GPU médian {m:.2} ms"));
        println!(
            "  {:>4} {} : composition {}×{} → {:.2} ms/image (dont envoi des frames {:.2} ms){gpu}",
            format!("{scale}"),
            if work {
                "plan de travail"
            } else {
                "cadre seul    "
            },
            compose.0,
            compose.1,
            ms(total),
            ms(upload)
        );
    }
    Ok(())
}
