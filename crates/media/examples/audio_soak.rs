//! Décode le son d'un fichier en boucle pendant N secondes (test d'endurance mémoire).
//!
//!   cargo run -p editor-media --release --example audio_soak -- <fichier> [secondes]
//!
//! À surveiller dans le Gestionnaire des tâches : la mémoire doit rester stable.

use editor_core::Flicks;
use editor_media::AudioDecoder;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = PathBuf::from(
        args.next()
            .ok_or("usage : audio_soak <fichier> [secondes]")?,
    );
    let seconds: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(20);
    let mut decoder = AudioDecoder::open(&path, 0, 48_000, 2)?;
    let start = Instant::now();
    let mut loops = 0;
    while start.elapsed() < Duration::from_secs(seconds) {
        match decoder.next_chunk()? {
            Some(_) => {}
            None => {
                decoder.seek(Flicks::ZERO)?;
                loops += 1;
            }
        }
    }
    println!("{loops} passages complets en {seconds} s");
    Ok(())
}
