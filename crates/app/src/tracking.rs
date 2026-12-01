//! Suivi d'une zone (`editor_ai::track`) dans un PROCESSUS ENFANT, comme les visages
//! (`faces.rs`) : l'app se relance avec `--track-region <média> <demande> <sortie>`. Le média
//! (hostile) est décodé dans l'enfant : un plantage de FFmpeg ne ferme pas Bobine, un enfant qui
//! dépasse son délai est tué. Le parent relit le JSON écrit (taille plafonnée). Pas de cache :
//! chaque demande suit une zone différente.

use crate::faces::{display_size, run_child};
use editor_ai::track::{Gray, RATE, Request, Track, VERSION, analysis_size, follow, frame_times};
use editor_core::Flicks;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

const ARG: &str = "--track-region";
/// Plafond de la demande et du résultat relus (1 800 zones ≈ 200 Ko).
const MAX_REQUEST_BYTES: u64 = 64 * 1024;
const MAX_JSON_BYTES: u64 = 8 * 1024 * 1024;
/// Un suivi à la fois (chacun garde jusqu'à ~100 Mo d'images).
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Appelé par `main` avant tout : si l'app a été lancée pour suivre une zone, la suit, écrit le
/// résultat et renvoie le code de sortie (0 = écrit). `None` = lancement normal.
pub fn run_from_args() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(ARG) {
        return None;
    }
    let (Some(media), Some(request), Some(out)) = (args.next(), args.next(), args.next()) else {
        return Some(2);
    };
    let written = read_request(Path::new(&request))
        .and_then(|request| track(Path::new(&media), &request))
        .and_then(|track| {
            let json = serde_json::to_vec(&track).map_err(|e| e.to_string())?;
            std::fs::write(&out, json).map_err(|e| e.to_string())
        });
    Some(match written {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    })
}

fn read_request(path: &Path) -> Result<Request, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_REQUEST_BYTES {
        return Err("request too large".into());
    }
    serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

/// Dans l'enfant : décode les instants de la demande (`frame_times`), chacun réduit en niveaux de
/// gris, puis suit la zone.
fn track(path: &Path, request: &Request) -> Result<Track, String> {
    let (start, count, at) = frame_times(request);
    let step = Flicks((editor_core::time::FLICKS_PER_SECOND as f64 / RATE).round() as i64);
    let mut decoder =
        editor_media::VideoDecoder::open(path, editor_media::DecoderOptions::default())
            .map_err(|e| e.to_string())?;
    let mut frames: Vec<Gray> = Vec::with_capacity(count);
    let mut due = start;
    // L'image montrée à un instant = la dernière dont le temps ne le dépasse pas.
    let mut shown = decoder.seek(start).map_err(|e| e.to_string())?;
    while frames.len() < count {
        let next = decoder.next_frame().map_err(|e| e.to_string())?;
        let Some(current) = shown.take() else { break };
        // Les instants couverts par `current` : jusqu'au temps de l'image suivante.
        let until = next.as_ref().map(|f| f.pts);
        if until.is_none_or(|t| t > due) {
            let gray = shrink_gray(&current.into_cpu().map_err(|e| e.to_string())?);
            while frames.len() < count && until.is_none_or(|t| t > due) {
                frames.push(gray.clone());
                due = due + step;
            }
        }
        shown = next;
    }
    if frames.len() <= at {
        return Err("the media ends before the given instant".into());
    }
    let (first, points, before, after) = follow(&frames, at, request.region)?;
    Ok(Track {
        version: VERSION,
        rate: RATE,
        start: start.0 + first as i64 * step.0,
        points,
        before,
        after,
    })
}

/// Image en niveaux de gris (luminance) à la taille d'analyse, rotation des vidéos de téléphone
/// appliquée, chaque pixel moyenné sur 4 × 4 points de son bloc (sans crénelage).
fn shrink_gray(frame: &editor_media::VideoFrame) -> Gray {
    let (sw, sh) = (frame.width.max(1) as usize, frame.height.max(1) as usize);
    let (dw, dh) = display_size(frame);
    let (ow, oh) = analysis_size(dw, dh);
    let (ow, oh, dw, dh) = (ow as usize, oh as usize, dw as usize, dh as usize);
    let bytes = frame.layout.bytes_per_sample() as usize;
    // Échantillon 16 bits (P010) : l'octet de poids fort suffit.
    let luma = |x: usize, y: usize| -> u32 {
        u32::from(
            frame
                .y
                .get((y * sw + x) * bytes + bytes - 1)
                .copied()
                .unwrap_or(0),
        )
    };
    let mut pixels = Vec::with_capacity(ow * oh);
    for oy in 0..oh {
        for ox in 0..ow {
            let mut sum = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    // Point de l'image affichée, puis de l'image stockée (rotation inverse).
                    let dx = ((ox * 4 + sx) * dw / (ow * 4)).min(dw - 1);
                    let dy = ((oy * 4 + sy) * dh / (oh * 4)).min(dh - 1);
                    let (x, y) = match frame.rotation_degrees.rem_euclid(360) {
                        90 => (dy, sh - 1 - dx),
                        180 => (sw - 1 - dx, sh - 1 - dy),
                        270 => (sw - 1 - dy, dx),
                        _ => (dx, dy),
                    };
                    sum += luma(x.min(sw - 1), y.min(sh - 1));
                }
            }
            // Moyenne de 16 valeurs de 0 à 255 : tient dans un octet.
            pixels.push((sum / 16) as u8);
        }
    }
    Gray {
        width: ow,
        height: oh,
        pixels,
    }
}

/// Dans le parent : écrit la demande dans `dir`, lance l'enfant sur `media`, relit la zone suivie.
pub fn track_in_child(media: &Path, request: &Request, dir: &Path) -> Result<Track, String> {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let asked = dir.join("track-request.json");
    let out = dir.join("track-result.json");
    std::fs::write(
        &asked,
        serde_json::to_vec(request).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    // Délai : une minute, plus deux secondes par seconde de média analysée, un quart d'heure au plus.
    let (_, count, _) = frame_times(request);
    let seconds = 60 + (2.0 * count as f64 / RATE) as u64;
    let timeout = Duration::from_secs(seconds.min(900));
    let read = run_child(
        &[
            ARG.as_ref(),
            media.as_os_str(),
            asked.as_os_str(),
            out.as_os_str(),
        ],
        &out,
        timeout,
        MAX_JSON_BYTES,
        None,
    );
    let _ = std::fs::remove_file(&asked);
    let json = read.map_err(|e| format!("tracking {e}"))?;
    serde_json::from_slice(&json).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_media::{ColorInfo, PixelLayout, VideoFrame};

    #[test]
    fn a_phone_video_is_turned_upright_and_averaged_before_tracking() {
        // Stockée 640 × 360 (luminance qui monte de gauche à droite), tournée de 90° : affichée
        // 360 × 640, réduite à 180 × 320, le dégradé va de haut en bas.
        let (width, height) = (640u32, 360u32);
        let y = (0..height)
            .flat_map(|_| (0..width).map(move |x| (16 + x * 200 / width) as u8))
            .collect();
        let frame = VideoFrame {
            pts: Flicks(0),
            width,
            height,
            layout: PixelLayout::Nv12,
            y,
            uv: vec![128; (width.div_ceil(2) * 2 * height.div_ceil(2)) as usize],
            color: ColorInfo::default(),
            rotation_degrees: 90,
            surface: None,
        };
        let gray = shrink_gray(&frame);
        assert_eq!((gray.width, gray.height), (180, 320));
        let top = gray.pixels[0];
        let bottom = gray.pixels[319 * 180];
        assert!(top < bottom, "{top} {bottom}");
        // Une ligne est uniforme (le dégradé est vertical une fois tourné).
        assert_eq!(gray.pixels[0], gray.pixels[179]);
    }
}
