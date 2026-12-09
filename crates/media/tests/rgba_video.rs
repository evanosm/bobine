//! Lecture RGBA d'un rendu de composition (0.9, lot 2c) : ProRes 4444 avec alpha.
#![allow(clippy::unwrap_used)]

use editor_media::RgbaVideo;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 10 images 64 × 32 à 30 i/s : la moitié gauche opaque, la droite transparente ; le rouge
/// monte d'image en image (repère de l'index). `None` sans la CLI `ffmpeg` (le test passe).
fn prores_4444(dir: &Path) -> Option<PathBuf> {
    let out = dir.join("alpha.mov");
    let filter = "color=c=black@0:s=64x32:r=30:d=0.3333,format=rgba,\
geq=r='N*20':g=0:b=0:a='if(lt(X,32),255,0)'";
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", filter])
        .args([
            "-c:v",
            "prores_ks",
            "-profile:v",
            "4444",
            "-pix_fmt",
            "yuva444p10le",
        ])
        .arg(&out)
        .status()
        .ok()?
        .success();
    ok.then_some(out)
}

fn pixel(frame: &editor_media::RgbaFrame, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * frame.width + x) * 4) as usize;
    frame.pixels[i..i + 4].try_into().unwrap()
}

#[test]
fn a_prores_4444_render_keeps_its_transparency_and_any_frame_is_reachable() {
    let dir = std::env::temp_dir().join("bobine-rgba-video-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let Some(file) = prores_4444(&dir) else {
        eprintln!("ffmpeg absent : test sauté");
        return;
    };
    let mut video = RgbaVideo::open(&file).unwrap();
    assert_eq!((video.width, video.height), (64, 32));

    let first = video.frame(0).unwrap();
    assert_eq!(pixel(&first, 4, 4)[3], 255);
    assert_eq!(
        pixel(&first, 60, 4),
        [0, 0, 0, 0],
        "transparent, prémultiplié"
    );

    // Saut en avant, retour en arrière, puis image suivante : le rouge suit l'index.
    let red = |f: &editor_media::RgbaFrame| i32::from(pixel(f, 4, 4)[0]);
    let seventh = video.frame(7).unwrap();
    assert!((red(&seventh) - 140).abs() <= 3, "{}", red(&seventh));
    let second = video.frame(2).unwrap();
    assert!((red(&second) - 40).abs() <= 3, "{}", red(&second));
    let third = video.frame(3).unwrap();
    assert!((red(&third) - 60).abs() <= 3, "{}", red(&third));

    // Au-delà de la fin : la dernière image.
    let past = video.frame(50).unwrap();
    assert!((red(&past) - 180).abs() <= 3, "{}", red(&past));
}
