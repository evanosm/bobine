//! Zéro-copie (0.3, macOS) : une image VideoToolbox lue directement comme texture Metal donne
//! EXACTEMENT les mêmes pixels composés que la même image copiée sur le CPU puis envoyée par
//! `upload_yuv` (même shader, mêmes textures R8/RG8 ou R16/RG16). Sans GPU, les tests le disent
//! et s'arrêtent sans échouer ; les médias viennent de `crates/media/tests/fixtures`.
#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used)] // code de test

use editor_media::{DecoderOptions, GpuSurface, PixelLayout, VideoDecoder, VideoFrame};
use editor_render::{
    LayerDraw, LayerLook, Matrix, OffscreenRenderer, Placement, TransferFn, YuvColor, YuvFrame,
};
use std::path::{Path, PathBuf};

const W: u32 = 960;
const H: u32 = 540;

fn media(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../media/tests/fixtures")
        .join(name);
    assert!(
        path.exists(),
        "{} absent (lancer `just fixtures`)",
        path.display()
    );
    path
}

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

fn layer(frame: &VideoFrame) -> LayerDraw {
    LayerDraw {
        key: "clip".into(),
        source_size: (frame.width, frame.height),
        pixel_size: None,
        placement: Placement {
            rotation_deg: 7.0,
            scale: 0.9,
            ..Placement::default()
        },
        opacity: 1.0,
        look: LayerLook::default(),
        blur: 0.0,
        effects: Vec::new(),
        adjustment: false,
        mask: false,
        blend: None,
    }
}

/// Une image du fichier par le chemin zéro-copie, `None` si VideoToolbox n'en rend pas.
fn gpu_frame(path: &Path) -> Option<VideoFrame> {
    let options = DecoderOptions {
        hardware: true,
        keep_10bit: true,
    };
    let mut decoder = VideoDecoder::open(path, options).unwrap();
    decoder.set_gpu_frames(true);
    let mut frame = None;
    for _ in 0..25 {
        frame = decoder.next_frame().unwrap();
    }
    frame.filter(|f| f.surface.is_some())
}

fn render_cpu(renderer: &mut OffscreenRenderer, frame: &VideoFrame) -> Vec<u8> {
    let cpu = frame.clone().into_cpu().unwrap();
    let yuv = YuvFrame {
        width: cpu.width,
        height: cpu.height,
        ten_bit: cpu.layout == PixelLayout::P010,
        y: &cpu.y,
        uv: &cpu.uv,
    };
    renderer
        .compositor()
        .upload_yuv("clip", &yuv, color(&cpu), cpu.rotation_degrees);
    let canvas = (cpu.width, cpu.height);
    renderer
        .render(canvas, [1.0, 1.0], &[layer(&cpu)])
        .unwrap()
        .to_vec()
}

fn render_gpu(renderer: &mut OffscreenRenderer, frame: &VideoFrame) -> Vec<u8> {
    let Some(GpuSurface::VideoToolbox(mac)) = &frame.surface else {
        panic!("image CPU");
    };
    let accepted = renderer.compositor().upload_pixel_buffer(
        "clip",
        mac.pixel_buffer(),
        frame.layout == PixelLayout::P010,
        color(frame),
        frame.rotation_degrees,
    );
    assert!(accepted, "le compositor accepte l'image VideoToolbox");
    let canvas = (frame.width, frame.height);
    renderer
        .render(canvas, [1.0, 1.0], &[layer(frame)])
        .unwrap()
        .to_vec()
}

#[test]
fn zero_copy_renders_exactly_like_the_cpu_upload() {
    for name in ["camera-1080p-h264-aac.mp4", "hdr-hevc10-hlg-vertical.mov"] {
        let path = media(name);
        let Some(frame) = gpu_frame(&path) else {
            eprintln!("{name} : pas d'image VideoToolbox, test ignoré");
            continue;
        };
        let mut renderer = match OffscreenRenderer::new(W, H, false) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("pas de GPU disponible, test ignoré : {e}");
                return;
            }
        };
        let cpu = render_cpu(&mut renderer, &frame);
        let gpu = render_gpu(&mut renderer, &frame);
        assert_eq!(cpu.len(), gpu.len());
        let differing = cpu.iter().zip(&gpu).filter(|(a, b)| a != b).count();
        assert_eq!(differing, 0, "{name} : {differing} octets différents");
        // Et retour au chemin CPU sur le même calque (textures empruntées remplacées).
        let again = render_cpu(&mut renderer, &frame);
        assert!(again == cpu, "{name} : chemin CPU après le zéro-copie");
    }
}

/// Proxy ProRes 422 de `camera-1080p-h264-aac.mp4` (360p), généré à chaque appel.
fn prores_proxy() -> PathBuf {
    let source = media("camera-1080p-h264-aac.mp4");
    let dest = std::env::temp_dir().join("editor-render-zero-copy-prores.mov");
    let _ = std::fs::remove_file(&dest);
    editor_media::generate_proxy(
        &source,
        &dest,
        360,
        editor_media::ProxyCodec::ProRes,
        &mut |_| {},
        &|| false,
    )
    .unwrap();
    dest
}

/// Écart entre deux images RGBA : (moyenne, maximum) des différences par canal, en 1/255.
fn difference(a: &[u8], b: &[u8]) -> (f64, u8) {
    assert_eq!(a.len(), b.len());
    let mut sum = 0u64;
    let mut max = 0u8;
    for (x, y) in a.iter().zip(b) {
        let d = x.abs_diff(*y);
        sum += u64::from(d);
        max = max.max(d);
    }
    (sum as f64 / a.len() as f64, max)
}

#[test]
fn prores_422_zero_copy_stays_close_to_the_cpu_conversion() {
    let proxy = prores_proxy();
    let Some(frame) = gpu_frame(&proxy) else {
        eprintln!("pas d'image VideoToolbox pour le proxy ProRes, test ignoré");
        return;
    };
    assert_eq!(frame.layout, PixelLayout::P010, "ProRes 10 bits");
    let Some(GpuSurface::VideoToolbox(mac)) = &frame.surface else {
        panic!("image CPU");
    };
    assert!(mac.is_422(), "le proxy ProRes sort en 4:2:2");
    let mut renderer = match OffscreenRenderer::new(640, 360, false) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("pas de GPU disponible, test ignoré : {e}");
            return;
        }
    };
    let gpu = render_gpu(&mut renderer, &frame);

    // Même image par le chemin CPU du lecteur avant le zéro-copie : conversion swscale
    // 4:2:2 vers P010, chrominance ramenée en demi-hauteur.
    let options = DecoderOptions {
        hardware: true,
        keep_10bit: true,
    };
    let mut decoder = VideoDecoder::open(&proxy, options).unwrap();
    let mut cpu_frame = None;
    for _ in 0..25 {
        cpu_frame = decoder.next_frame().unwrap();
    }
    let cpu = render_cpu(&mut renderer, &cpu_frame.unwrap());
    let (mean, max) = difference(&gpu, &cpu);
    eprintln!("4:2:2 zéro-copie contre swscale : moyenne {mean:.3}/255, maximum {max}/255");
    // L'écart vient de la chrominance : le zéro-copie la garde en pleine hauteur, swscale la
    // décime puis le shader la ré-étire. Nul sur les aplats, visible seulement sur les
    // contours colorés.
    assert!(mean < 1.0, "moyenne {mean}");

    // Le repli (`into_cpu`, moyenne de deux lignes de chrominance) reste proche aussi.
    let fallback = render_cpu(&mut renderer, &frame);
    let (mean_fallback, max_fallback) = difference(&gpu, &fallback);
    eprintln!(
        "4:2:2 zéro-copie contre repli : moyenne {mean_fallback:.3}/255, maximum {max_fallback}/255"
    );
    assert!(mean_fallback < 1.0, "moyenne {mean_fallback}");
    // Et retour au chemin CPU sur le même calque (textures empruntées remplacées).
    let again = render_cpu(&mut renderer, &frame);
    assert!(again == fallback, "chemin CPU après le zéro-copie");
    let _ = std::fs::remove_file(&proxy);
}
