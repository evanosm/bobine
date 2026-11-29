//! Coût par image du viewer dessiné par la webview (0.5-G), côté moteur, sans fenêtre.
//!
//!   cargo run -p editor-render --release --example webview_bench
//!
//! Pour une séquence 1080p et une 4K, à plusieurs largeurs de cadre affiché : envoi d'une
//! image vidéo NV12 (comme en lecture), compositing, relecture de l'image et copie dans le
//! tampon envoyé à la webview (`Viewer::for_webview`, `take_webview_image`). Affiche le temps
//! moyen et le 95e centile par image, et le débit à transmettre à 30 et 60 i/s
//! (bench/RESULTS.md). Le transport vers la webview et son dessin se mesurent dans l'app
//! (`PlaybackStats.webview`, bench de lecture avec `BOBINE_VIEWER_WEBVIEW=1`).

use editor_render::{
    LayerDraw, LayerLook, Matrix, Placement, TransferFn, Viewer, ViewportRect, YuvColor, YuvFrame,
};
use std::time::{Duration, Instant};

const FRAMES: usize = 120;

fn nv12(width: u32, height: u32) -> (Vec<u8>, Vec<u8>) {
    let y: Vec<u8> = (0..width * height)
        .map(|i| ((i % width) * 255 / width) as u8)
        .collect();
    let uv = vec![128u8; (width * height / 2) as usize];
    (y, uv)
}

fn measure(sequence: (u32, u32), shown_width: f32, scale: f32) {
    let mut viewer = match Viewer::for_webview(3000, 2000) {
        Ok(viewer) => viewer,
        Err(e) => {
            eprintln!("pas de GPU : {e}");
            return;
        }
    };
    viewer.set_canvas(sequence.0, sequence.1);
    let shown_height = shown_width * sequence.1 as f32 / sequence.0 as f32;
    viewer.set_viewport(ViewportRect {
        x: 0.0,
        y: 0.0,
        width: shown_width,
        height: shown_height,
    });
    viewer.set_render_scale(scale);
    let (y, uv) = nv12(sequence.0, sequence.1);
    let color = YuvColor {
        matrix: Matrix::Bt709,
        full_range: false,
        transfer: TransferFn::Sdr,
    };
    let layers = [LayerDraw {
        key: "video".into(),
        source_size: sequence,
        pixel_size: None,
        placement: Placement::default(),
        opacity: 1.0,
        look: LayerLook::default(),
        blur: 0.0,
        effects: Vec::new(),
        adjustment: false,
        mask: false,
        blend: None,
    }];
    let mut times = Vec::with_capacity(FRAMES);
    let mut waits = Vec::with_capacity(FRAMES);
    let mut size = (0, 0);
    for i in 0..FRAMES + 10 {
        let frame = YuvFrame {
            width: sequence.0,
            height: sequence.1,
            y: &y,
            uv: &uv,
            ten_bit: false,
        };
        let started = Instant::now();
        viewer.upload_yuv("video", &frame, color, 0);
        viewer.render(&layers).expect("rendu");
        let image = viewer.take_webview_image().expect("image");
        let elapsed = started.elapsed();
        size = (image.width, image.height);
        if i >= 10 {
            // 10 images de chauffe (pipelines, textures)
            times.push(elapsed);
            waits.push(viewer.last_timing().acquire);
        }
        std::hint::black_box(image);
    }
    times.sort();
    let average = times.iter().sum::<Duration>() / FRAMES as u32;
    let p95 = times[FRAMES * 95 / 100];
    let wait = waits.iter().sum::<Duration>() / FRAMES as u32;
    let megabytes = f64::from(size.0 * size.1 * 4) / 1_000_000.0;
    println!(
        "séquence {}×{}, cadre {:.0} px, qualité {}: image {}×{} ({megabytes:.1} Mo) — {:.2} ms en moyenne (attente relecture {:.2}), p95 {:.2} ms ; {:.0} Mo/s à 30 i/s, {:.0} à 60",
        sequence.0,
        sequence.1,
        shown_width,
        scale,
        size.0,
        size.1,
        average.as_secs_f64() * 1000.0,
        wait.as_secs_f64() * 1000.0,
        p95.as_secs_f64() * 1000.0,
        megabytes * 30.0,
        megabytes * 60.0,
    );
}

fn main() {
    for (sequence, shown) in [
        ((1920, 1080), 1400.0),
        ((1920, 1080), 1920.0),
        ((3840, 2160), 1400.0),
        ((3840, 2160), 2800.0),
    ] {
        for scale in [1.0, 0.5] {
            measure(sequence, shown, scale);
        }
    }
}
