//! Décode un fichier aussi vite que possible et affiche le débit obtenu.
//!
//!   cargo run -p editor-media --release --example decode_bench -- <fichier> [--software]
//!
//! Sert à vérifier, avant tout affichage, que le décodage tient la cadence (budget M0).

use editor_media::{DecoderOptions, VideoDecoder, probe};
use std::path::PathBuf;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = PathBuf::from(
        args.next()
            .ok_or("usage : decode_bench <fichier> [--software]")?,
    );
    let hardware = !args.any(|a| a == "--software");

    let info = probe(&path)?;
    println!("probe : {info:#?}");

    let mut decoder = VideoDecoder::open(
        &path,
        DecoderOptions {
            hardware,
            ..DecoderOptions::default()
        },
    )?;
    println!(
        "accélération : {}",
        decoder.hw_accel().unwrap_or("logiciel")
    );

    let start = Instant::now();
    let mut frames = 0u64;
    let mut last_pts = None;
    let mut on_gpu = 0u64;
    while let Some(frame) = decoder.next_frame()? {
        frames += 1;
        last_pts = Some(frame.pts);
        on_gpu += u64::from(decoder.decoded_on_gpu());
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "{frames} frames en {elapsed:.2} s → {:.1} fps (dernier pts {:.3} s)",
        frames as f64 / elapsed,
        last_pts.map_or(0.0, |p| p.as_seconds_f64())
    );
    // `hw_accel` dit qu'un périphérique est attaché ; ceci dit si le codec l'a vraiment utilisé.
    println!("images sorties du décodeur matériel : {on_gpu} / {frames}");
    if let Some(video) = info.video {
        let target = video.fps.as_f64();
        let verdict = if frames as f64 / elapsed >= target {
            "OK"
        } else {
            "TROP LENT"
        };
        println!("cadence source {target:.3} fps : {verdict}");
    }
    Ok(())
}
