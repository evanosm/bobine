//! Zéro-copie (0.3, macOS) : images VideoToolbox restées sur le GPU, sur les médias versionnés de
//! `crates/media/tests/fixtures` (`just fixtures`).
//!
//! Fichier de test à part : le compteur d'images GPU vivantes est global au processus, aucun
//! autre test ne doit en créer en même temps (les tests d'ici se suivent, verrou `SERIAL`).
#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used)] // code de test

use editor_core::Flicks;
use editor_media::{DecoderOptions, PixelLayout, VideoDecoder, VideoFrame, live_gpu_frames};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static SERIAL: Mutex<()> = Mutex::new(());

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

fn decoder(path: &Path, gpu: bool) -> VideoDecoder {
    let options = DecoderOptions {
        hardware: true,
        keep_10bit: true,
    };
    let mut decoder = VideoDecoder::open(path, options).unwrap();
    decoder.set_gpu_frames(gpu);
    decoder
}

/// La 40e image du fichier, par le chemin demandé.
fn fortieth(path: &Path, gpu: bool) -> VideoFrame {
    let mut decoder = decoder(path, gpu);
    let mut frame = None;
    for _ in 0..40 {
        frame = decoder.next_frame().unwrap();
    }
    frame.unwrap()
}

#[test]
fn gpu_frames_hold_the_same_pixels_as_the_cpu_path() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    for (name, layout) in [
        ("camera-1080p-h264-aac.mp4", PixelLayout::Nv12),
        ("hdr-hevc10-hlg-vertical.mov", PixelLayout::P010),
    ] {
        let path = media(name);
        let gpu = fortieth(&path, true);
        if gpu.surface.is_none() {
            eprintln!("{name} : pas d'image VideoToolbox sur cette machine, test ignoré");
            continue;
        }
        assert!(
            gpu.y.is_empty() && gpu.uv.is_empty(),
            "{name} : plans CPU vides"
        );
        assert_eq!(gpu.layout, layout, "{name}");
        let cpu = fortieth(&path, false);
        assert_eq!(
            (gpu.pts, gpu.width, gpu.height),
            (cpu.pts, cpu.width, cpu.height)
        );
        assert_eq!(gpu.color, cpu.color, "{name} : même couleur");
        assert_eq!(gpu.rotation_degrees, cpu.rotation_degrees, "{name}");
        assert_eq!(gpu.byte_size(), cpu.byte_size(), "{name}");
        let copied = gpu.into_cpu().unwrap();
        assert!(copied.surface.is_none());
        assert!(copied.y == cpu.y, "{name} : plan Y identique à l'octet");
        assert!(copied.uv == cpu.uv, "{name} : plan UV identique à l'octet");
    }
}

#[test]
fn retained_gpu_frames_stay_bounded_and_are_all_released() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let path = media("camera-1080p-h264-aac.mp4");
    let before = live_gpu_frames();
    {
        let mut decoder = decoder(&path, true);
        // Comme le lecteur : quelques images d'avance, les plus anciennes lâchées.
        let mut kept: VecDeque<VideoFrame> = VecDeque::new();
        let mut peak = 0;
        for _ in 0..240 {
            let Some(frame) = decoder.next_frame().unwrap() else {
                break;
            };
            kept.push_back(frame);
            if kept.len() > 4 {
                kept.pop_front();
            }
            peak = peak.max(live_gpu_frames() - before);
        }
        assert!(peak <= 4, "au plus les 4 images gardées, vu {peak}");
        // Un seek ne laisse pas d'image retenue derrière lui.
        kept.clear();
        let frame = decoder.seek(Flicks::from_seconds(1)).unwrap().unwrap();
        assert!(live_gpu_frames() - before <= 1);
        drop(frame);
    }
    assert_eq!(
        live_gpu_frames(),
        before,
        "toutes les images GPU sont relâchées"
    );
}

#[test]
fn holding_many_gpu_frames_does_not_stall_the_decoder() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let path = media("camera-1080p-h264-aac.mp4");
    // Le cache du lecteur en garde au plus 8, le canal 3 par clip, la lecture inverse 12 :
    // 32 images retenues d'un coup doivent encore laisser VideoToolbox décoder.
    let mut decoder = decoder(&path, true);
    let mut held = Vec::new();
    let started = std::time::Instant::now();
    for _ in 0..32 {
        held.push(decoder.next_frame().unwrap().unwrap());
    }
    assert!(held.iter().all(|f| f.surface.is_some()));
    assert!(started.elapsed().as_secs() < 10, "décodage bloqué");
    drop(held);
}

#[test]
fn a_prores_proxy_stays_on_the_gpu_in_422_and_copies_back_as_420() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let source = media("camera-1080p-h264-aac.mp4");
    let dest = std::env::temp_dir().join("editor-media-zero-copy-prores.mov");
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
    let gpu = fortieth(&dest, true);
    let Some(editor_media::GpuSurface::VideoToolbox(mac)) = &gpu.surface else {
        eprintln!("pas d'image VideoToolbox pour le proxy ProRes, test ignoré");
        return;
    };
    assert_eq!(gpu.layout, PixelLayout::P010);
    assert!(mac.is_422());
    // 4:2:2 : chrominance en pleine hauteur, donc deux fois celle d'un 4:2:0.
    let (w, h) = (gpu.width as usize, gpu.height as usize);
    assert_eq!(gpu.byte_size(), (w * h + w * h) * 2);
    // Le repli CPU promet un plan UV en demi-hauteur, comme le chemin swscale.
    let cpu = fortieth(&dest, false);
    let copied = gpu.into_cpu().unwrap();
    assert_eq!(copied.y.len(), cpu.y.len());
    assert_eq!(copied.uv.len(), cpu.uv.len());
    assert!(copied.y == cpu.y, "plan Y identique à l'octet");
    let _ = std::fs::remove_file(&dest);
}
