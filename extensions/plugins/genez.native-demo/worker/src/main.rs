//! Programme natif du plugin d'exemple `genez.native-demo` (protocole 1 des workers, lot P4 de Bobine).
//!
//! Bobine le lance avec `--bobine-worker 1`, dans son dossier de travail (`BOBINE_WORK_DIR`), et lui
//! écrit une requête JSON par ligne sur stdin ; il répond une ligne JSON par requête sur stdout :
//! - `ping` → `"pong"` ;
//! - `luma` `{ "header": "frames-1.json" }` → `{ "luma": 0.42, "frames": 24, "min": …, "max": … }`,
//!   moyenne de luminosité (0 à 1) des images écrites par l'app (`media.frames`), avec progression.
//!
//! Il ne lit QUE son dossier de travail et s'arrête quand stdin se ferme. stderr va au journal de Bobine.

use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("--bobine-worker") {
        eprintln!("à lancer par Bobine (--bobine-worker 1)");
        std::process::exit(2);
    }
    let work_dir = match std::env::var_os("BOBINE_WORK_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => {
            eprintln!("BOBINE_WORK_DIR manquant");
            std::process::exit(2);
        }
    };
    eprintln!(
        "native-demo prêt (protocole {})",
        args.get(2).map(String::as_str).unwrap_or("?")
    );

    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            eprintln!("requête illisible ignorée");
            continue;
        };
        let id = request["id"].clone();
        let reply = match request["method"].as_str().unwrap_or("") {
            "ping" => json!({ "id": id, "result": "pong" }),
            "luma" => match luma(&work_dir, &request["params"], &mut |value| {
                let _ = writeln!(
                    out,
                    "{}",
                    json!({ "progress": { "id": id, "value": value } })
                );
                let _ = out.flush();
            }) {
                Ok(result) => json!({ "id": id, "result": result }),
                Err((code, message)) => {
                    json!({ "id": id, "error": { "code": code, "message": message } })
                }
            },
            other => json!({ "id": id, "error": { "code": "unknown_method", "message": other } }),
        };
        if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
            break;
        }
    }
}

type Failure = (&'static str, String);

/// Un nom de fichier simple du dossier de travail (ni dossier, ni `..`).
fn work_file(work_dir: &Path, name: &str) -> Result<PathBuf, Failure> {
    let plain = !name.is_empty()
        && name.len() <= 100
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !name.starts_with('.');
    if plain {
        Ok(work_dir.join(name))
    } else {
        Err((
            "bad_params",
            format!("not a file of the work folder: {name}"),
        ))
    }
}

/// Moyenne de luminosité des images d'un lot (`frames-<n>.json` + `.raw`).
fn luma(work_dir: &Path, params: &Value, progress: &mut dyn FnMut(f64)) -> Result<Value, Failure> {
    let name = params["header"]
        .as_str()
        .ok_or(("bad_params", "header is missing".to_owned()))?;
    let text =
        std::fs::read_to_string(work_file(work_dir, name)?).map_err(|e| ("io", e.to_string()))?;
    let header: Value = serde_json::from_str(&text).map_err(|e| ("bad_header", e.to_string()))?;
    let count = header["count"].as_u64().unwrap_or(0);
    let per_frame = header["bytes_per_frame"].as_u64().unwrap_or(0) as usize;
    let rgba = header["format"].as_str() == Some("rgba");
    let raw = header["raw"]
        .as_str()
        .ok_or(("bad_header", "raw is missing".to_owned()))?;
    if count == 0 || per_frame == 0 {
        return Err(("bad_header", "no frames".to_owned()));
    }
    let mut file =
        std::fs::File::open(work_file(work_dir, raw)?).map_err(|e| ("io", e.to_string()))?;
    let mut frame = vec![0u8; per_frame];
    let (mut sum, mut min, mut max) = (0.0f64, f64::MAX, 0.0f64);
    for index in 0..count {
        file.read_exact(&mut frame)
            .map_err(|e| ("io", e.to_string()))?;
        let mean = if rgba {
            let pixels = frame.chunks(4);
            let n = pixels.len().max(1) as f64;
            pixels
                .map(|p| {
                    0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])
                })
                .sum::<f64>()
                / n
        } else {
            frame.iter().map(|&v| f64::from(v)).sum::<f64>() / frame.len() as f64
        } / 255.0;
        sum += mean;
        min = min.min(mean);
        max = max.max(mean);
        progress((index + 1) as f64 / count as f64);
    }
    Ok(json!({ "luma": sum / count as f64, "frames": count, "min": min, "max": max }))
}
