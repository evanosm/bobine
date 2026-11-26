//! Génère un proxy 720p (MJPEG ou ProRes 422 Proxy) et affiche le temps et la taille obtenus.
//!
//!   cargo run -p editor-media --release --example proxy_bench -- <source> <mjpeg|prores> <sortie.mov>
//!
//! Le décodage du proxy se mesure ensuite avec `decode_bench` (`--software` pour le MJPEG, comme
//! le lecteur), sous `/usr/bin/time -l` pour le temps CPU (bench/RESULTS.md, 0.3).

use editor_media::{DEFAULT_PROXY_HEIGHT, ProxyCodec, generate_proxy};
use std::path::PathBuf;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let usage = "usage : proxy_bench <source> <mjpeg|prores> <sortie.mov>";
    let mut args = std::env::args().skip(1);
    let source = PathBuf::from(args.next().ok_or(usage)?);
    let codec = match args.next().as_deref() {
        Some("mjpeg") => ProxyCodec::Mjpeg,
        Some("prores") => ProxyCodec::ProRes,
        _ => return Err(usage.into()),
    };
    let dest = PathBuf::from(args.next().ok_or(usage)?);
    let _ = std::fs::remove_file(&dest);

    let start = Instant::now();
    generate_proxy(
        &source,
        &dest,
        DEFAULT_PROXY_HEIGHT,
        codec,
        &mut |_| {},
        &|| false,
    )?;
    let seconds = start.elapsed().as_secs_f64();
    let size = std::fs::metadata(&dest)?.len() as f64 / (1024.0 * 1024.0);
    println!(
        "{codec:?} : {seconds:.1} s, {size:.1} Mo → {}",
        dest.display()
    );
    Ok(())
}
