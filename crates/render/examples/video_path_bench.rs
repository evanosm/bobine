//! Mesure le chemin du lecteur, décodage + affichage, image par image : décodage (VideoToolbox
//! sous macOS), envoi au GPU, compositing et attente de la fin du rendu.
//!
//!   cargo run -p editor-render --release --example video_path_bench -- <fichier> [--cpu] [--layers N] [--frames N] [--blend]
//!
//! `--cpu` : ancien chemin (copie GPU → CPU des plans, puis `upload_yuv`). Sans lui, sous
//! macOS : zéro-copie (`set_gpu_frames`, `upload_pixel_buffer`). `--layers N` : N pistes
//! empilées, chacune avec son décodeur (même fichier).
//! `--blend` : mélange d'images (0.6.5), chaque image envoyée aussi comme image suivante, poids 0,5.

use editor_media::{DecoderOptions, PixelLayout, VideoDecoder, VideoFrame};
use editor_render::{
    LayerDraw, LayerLook, Matrix, OffscreenRenderer, Placement, TransferFn, YuvColor, YuvFrame,
    next_layer_key,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn color(frame: &VideoFrame) -> YuvColor {
    YuvColor {
        full_range: frame.color.full_range,
        matrix: match frame.color.matrix {
            editor_media::ColorMatrix::Bt601 => Matrix::Bt601,
            editor_media::ColorMatrix::Bt709 => Matrix::Bt709,
            editor_media::ColorMatrix::Bt2020 => Matrix::Bt2020,
        },
        transfer: match frame.color.transfer {
            editor_media::Transfer::Sdr => TransferFn::Sdr,
            editor_media::Transfer::Pq => TransferFn::Pq,
            editor_media::Transfer::Hlg => TransferFn::Hlg,
        },
    }
}

fn upload(renderer: &mut OffscreenRenderer, key: &str, frame: &VideoFrame) {
    #[cfg(target_os = "macos")]
    if let Some(editor_media::GpuSurface::VideoToolbox(mac)) = &frame.surface {
        let ten_bit = frame.layout == PixelLayout::P010;
        if renderer.compositor().upload_pixel_buffer(
            key,
            mac.pixel_buffer(),
            ten_bit,
            color(frame),
            frame.rotation_degrees,
        ) {
            return;
        }
        panic!("zéro-copie refusé pour {key}");
    }
    let yuv = YuvFrame {
        width: frame.width,
        height: frame.height,
        ten_bit: frame.layout == PixelLayout::P010,
        y: &frame.y,
        uv: &frame.uv,
    };
    renderer
        .compositor()
        .upload_yuv(key, &yuv, color(frame), frame.rotation_degrees);
}

/// Temps CPU du processus (utilisateur + système) et pic de mémoire résidente.
fn usage() -> (Duration, u64) {
    let out = std::process::Command::new("ps")
        .args(["-o", "time=,rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok();
    let text = out
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let mut parts = text.split_whitespace();
    let time = parts.next().unwrap_or("0:0");
    let rss_kb: u64 = parts.next().and_then(|r| r.parse().ok()).unwrap_or(0);
    // `ps` donne « minutes:secondes.centièmes ».
    let (minutes, seconds) = time.split_once(':').unwrap_or(("0", time));
    let cpu = minutes.parse::<f64>().unwrap_or(0.0) * 60.0 + seconds.parse::<f64>().unwrap_or(0.0);
    (Duration::from_secs_f64(cpu), rss_kb / 1024)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = PathBuf::from(
        args.first()
            .ok_or("usage : video_path_bench <fichier> [--cpu]")?,
    );
    let cpu = args.iter().any(|a| a == "--cpu");
    let blend = args.iter().any(|a| a == "--blend");
    let value = |flag: &str, default: usize| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let layers = value("--layers", 1);
    let max_frames = value("--frames", 300);

    let mut renderer = OffscreenRenderer::new(1280, 720, false)?;
    let options = DecoderOptions {
        hardware: true,
        keep_10bit: renderer.compositor().supports_10bit(),
    };
    let mut decoders = Vec::new();
    for _ in 0..layers {
        let mut decoder = VideoDecoder::open(&path, options)?;
        decoder.set_gpu_frames(!cpu);
        decoders.push(decoder);
    }
    println!(
        "{} | {} | {layers} piste(s) | accélération {}",
        path.display(),
        if cpu {
            "chemin CPU (avant)"
        } else {
            "zéro-copie (après)"
        },
        decoders[0].hw_accel().unwrap_or("logiciel")
    );

    let (cpu_before, _) = usage();
    let start = Instant::now();
    let (mut decode_time, mut upload_time, mut render_time) =
        (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let mut frames = 0usize;
    let mut size = (0, 0);
    'frames: while frames < max_frames {
        let mut draws = Vec::new();
        for (i, decoder) in decoders.iter_mut().enumerate() {
            let t = Instant::now();
            let Some(frame) = decoder.next_frame()? else {
                break 'frames;
            };
            decode_time += t.elapsed();
            let key = format!("clip{i}");
            let t = Instant::now();
            upload(&mut renderer, &key, &frame);
            if blend {
                upload(&mut renderer, &next_layer_key(&key), &frame);
            }
            upload_time += t.elapsed();
            size = (frame.width, frame.height);
            draws.push(LayerDraw {
                key,
                source_size: size,
                pixel_size: None,
                placement: Placement::default(),
                opacity: if i == 0 { 1.0 } else { 0.5 },
                look: LayerLook::default(),
                blur: 0.0,
                effects: Vec::new(),
                adjustment: false,
                mask: false,
                blend: blend.then_some(0.5),
            });
        }
        let t = Instant::now();
        renderer.render(size, [1.0, 1.0], &draws)?;
        render_time += t.elapsed();
        frames += 1;
    }
    let elapsed = start.elapsed();
    let (cpu_after, rss_mb) = usage();
    let per = |d: Duration| d.as_secs_f64() * 1000.0 / frames.max(1) as f64;
    println!(
        "{frames} images ({}×{}) en {:.2} s → {:.1} images/s",
        size.0,
        size.1,
        elapsed.as_secs_f64(),
        frames as f64 / elapsed.as_secs_f64()
    );
    println!(
        "par image : décodage {:.2} ms, envoi GPU {:.2} ms, rendu + attente {:.2} ms",
        per(decode_time),
        per(upload_time),
        per(render_time)
    );
    println!(
        "CPU {:.0} % d'un cœur en moyenne, RSS {rss_mb} Mo",
        (cpu_after - cpu_before).as_secs_f64() / elapsed.as_secs_f64() * 100.0
    );
    Ok(())
}
