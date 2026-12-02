//! Visages d'un média (recadrage vertical, `editor_ai::faces`) mesurés dans un PROCESSUS ENFANT :
//! l'app se relance avec `--detect-faces <média> <sortie> <début> <fin> <avancement>` (comme
//! `encoder_probe.rs`). Le média (hostile) est décodé et YuNet tourne dans l'enfant : un plantage
//! de FFmpeg ou du modèle ne ferme pas Bobine, un enfant qui dépasse son délai est tué. Seule la
//! plage demandée est analysée (la matière des clips, 2026-12-01). L'enfant écrit son avancement
//! dans un petit fichier que le parent relit ; le parent relit le JSON écrit (taille plafonnée) et
//! le garde dans le cache des médias (`ai_tasks::faces_of`).

use editor_ai::faces::{Faces, RATE, Scanner, analysis_size};
use editor_core::Flicks;
use editor_core::time::FLICKS_PER_SECOND;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const ARG: &str = "--detect-faces";
/// Plafond du fichier relu (45 min à 5 i/s avec trois visages ≈ 6 Mo).
const MAX_JSON_BYTES: u64 = 64 * 1024 * 1024;
/// Une analyse à la fois (Bob et le geste de l'app peuvent la demander ensemble).
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Appelé par `main` avant tout : si l'app a été lancée pour analyser les visages d'un média,
/// l'analyse, écrit le résultat et renvoie le code de sortie (0 = écrit). `None` = lancement normal.
pub fn run_from_args() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(ARG) {
        return None;
    }
    let (Some(media), Some(out), Some(from), Some(to), Some(progress)) = (
        args.next(),
        args.next(),
        args.next().and_then(|v| v.parse().ok()),
        args.next().and_then(|v| v.parse().ok()),
        args.next(),
    ) else {
        return Some(2);
    };
    let range = (Flicks(from), Flicks(to));
    let written = scan(Path::new(&media), range, Path::new(&progress)).and_then(|faces| {
        let json = serde_json::to_vec(&faces).map_err(|e| e.to_string())?;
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

/// Dans l'enfant : décode la plage `range` du média, une image tous les 1/5 s, réduite à 320 px
/// en BGR, et la donne à YuNet. L'avancement (0 à 1) est écrit dans `progress`.
fn scan(path: &Path, range: (Flicks, Flicks), progress: &Path) -> Result<Faces, String> {
    let still = editor_media::probe(path)
        .map(|p| p.to_media_info().kind == editor_core::model::MediaKind::Image)
        .unwrap_or(false);
    if still {
        return scan_still(path);
    }
    let (from, to) = range;
    // Logiciel multi-thread, comme les signaux : plus rapide que VideoToolbox pour tout décoder.
    let options = editor_media::DecoderOptions {
        hardware: false,
        ..editor_media::DecoderOptions::default()
    };
    let mut decoder = editor_media::VideoDecoder::open(path, options).map_err(|e| e.to_string())?;
    let step = Flicks((FLICKS_PER_SECOND as f64 / RATE) as i64);
    let total = ((to - from).0 as f64 / step.0 as f64).max(1.0);
    let mut scanner: Option<(Scanner, u32, u32)> = None;
    // La première image est celle montrée à `from` ; les suivantes, la première à chaque pas.
    let mut shown = if from > Flicks::ZERO {
        decoder.seek(from).map_err(|e| e.to_string())?
    } else {
        None
    };
    let mut next: Option<Flicks> = None;
    let mut reported = Instant::now();
    loop {
        let frame = match shown.take() {
            Some(frame) => frame,
            None => match decoder
                .next_frame_from(next.unwrap_or(from))
                .map_err(|e| e.to_string())?
            {
                Some(frame) => frame,
                None => break,
            },
        };
        let due = next.unwrap_or(from);
        if due > to {
            break;
        }
        let frame = frame.into_cpu().map_err(|e| e.to_string())?;
        if scanner.is_none() {
            let (dw, dh) = display_size(&frame);
            let (w, h) = analysis_size(dw, dh);
            scanner = Some((Scanner::new(w, h, due.0)?, w, h));
        }
        let Some((scanner, w, h)) = scanner.as_mut() else {
            continue;
        };
        let bgr = shrink_bgr(&frame, *w, *h);
        // Une image par pas de temps, même si la vidéo saute (débit variable) ; la première
        // (montrée à `from`) compte au moins une fois.
        let mut at = due;
        loop {
            scanner.push(&bgr)?;
            at = at + step;
            if at > frame.pts.max(due) || at > to {
                break;
            }
        }
        next = Some(at);
        if reported.elapsed() > Duration::from_millis(300) {
            let done = (at - from).0 as f64 / step.0 as f64 / total;
            let _ = std::fs::write(progress, format!("{:.3}", done.clamp(0.0, 1.0)));
            reported = Instant::now();
        }
    }
    scanner
        .map(|(s, _, _)| s.finish())
        .ok_or_else(|| "no picture to analyse".to_string())
}

/// Photo : UNE image d'analyse au temps 0 (un clip de photo montre la même image partout, le
/// recadrage garde la dernière place connue).
fn scan_still(path: &Path) -> Result<Faces, String> {
    let image = editor_media::decode_still_rgba(path).map_err(|e| e.to_string())?;
    let (w, h) = analysis_size(image.width, image.height);
    let mut scanner = Scanner::new(w, h, 0)?;
    scanner.push(&rgba_to_bgr(&image, w, h))?;
    Ok(scanner.finish())
}

/// Image BGR `out_w` × `out_h` depuis une photo RGBA, pixel le plus proche.
fn rgba_to_bgr(image: &editor_media::RgbaImage, out_w: u32, out_h: u32) -> Vec<u8> {
    let (sw, sh) = (image.width.max(1) as usize, image.height.max(1) as usize);
    let (ow, oh) = (out_w as usize, out_h as usize);
    let mut out = Vec::with_capacity(ow * oh * 3);
    for y in 0..oh {
        let sy = (y * sh / oh).min(sh - 1);
        for x in 0..ow {
            let sx = (x * sw / ow).min(sw - 1);
            let i = (sy * sw + sx) * 4;
            out.extend_from_slice(&[image.data[i + 2], image.data[i + 1], image.data[i]]);
        }
    }
    out
}

/// Taille affichée (rotation des vidéos de téléphone appliquée).
pub(crate) fn display_size(frame: &editor_media::VideoFrame) -> (u32, u32) {
    if frame.rotation_degrees.rem_euclid(180) == 90 {
        (frame.height, frame.width)
    } else {
        (frame.width, frame.height)
    }
}

/// Image BGR `out_w` × `out_h` (taille affichée, rotation appliquée), pixel le plus proche,
/// couleurs BT.709 en plage limitée (assez juste pour trouver un visage).
fn shrink_bgr(frame: &editor_media::VideoFrame, out_w: u32, out_h: u32) -> Vec<u8> {
    let (sw, sh) = (frame.width.max(1) as usize, frame.height.max(1) as usize);
    let (dw, dh) = display_size(frame);
    let bytes = frame.layout.bytes_per_sample() as usize;
    let uv_row = frame.uv_row_bytes() as usize * bytes;
    // Échantillon 16 bits (P010) : l'octet de poids fort suffit.
    let sample =
        |plane: &[u8], at: usize| f32::from(plane.get(at + bytes - 1).copied().unwrap_or(128));
    let mut out = Vec::with_capacity(out_w as usize * out_h as usize * 3);
    for oy in 0..out_h as usize {
        for ox in 0..out_w as usize {
            // Point de l'image affichée, puis de l'image stockée (rotation horaire inverse).
            let dx = (ox * dw as usize / out_w as usize).min(dw as usize - 1);
            let dy = (oy * dh as usize / out_h as usize).min(dh as usize - 1);
            let (x, y) = match frame.rotation_degrees.rem_euclid(360) {
                90 => (dy, sh - 1 - dx),
                180 => (sw - 1 - dx, sh - 1 - dy),
                270 => (sw - 1 - dy, dx),
                _ => (dx, dy),
            };
            let luma = sample(&frame.y, (y * sw + x) * bytes) - 16.0;
            let chroma = (y / 2) * uv_row + (x / 2) * 2 * bytes;
            let u = sample(&frame.uv, chroma) - 128.0;
            let v = sample(&frame.uv, chroma + bytes) - 128.0;
            let r = 1.164 * luma + 1.793 * v;
            let g = 1.164 * luma - 0.213 * u - 0.533 * v;
            let b = 1.164 * luma + 2.112 * u;
            // `as u8` après `clamp` : valeur déjà entre 0 et 255.
            out.extend([b, g, r].map(|c| c.clamp(0.0, 255.0) as u8));
        }
    }
    out
}
/// Dans le parent : lance l'enfant sur la plage `range` de `media`, attend au plus `timeout`,
/// relit `out`. `on_progress` reçoit l'avancement (0 à 1) au fil de l'analyse.
pub fn detect_in_child(
    media: &Path,
    range: (Flicks, Flicks),
    out: &Path,
    timeout: Duration,
    on_progress: &mut dyn FnMut(f32),
) -> Result<Faces, String> {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let progress = out.with_extension("progress");
    let (from, to) = (range.0.0.to_string(), range.1.0.to_string());
    let json = run_child(
        &[
            ARG.as_ref(),
            media.as_os_str(),
            out.as_os_str(),
            from.as_ref(),
            to.as_ref(),
            progress.as_os_str(),
        ],
        out,
        timeout,
        MAX_JSON_BYTES,
        Some((&progress, on_progress)),
    )
    .map_err(|e| format!("face analysis {e}"))?;
    serde_json::from_slice(&json).map_err(|e| e.to_string())
}

/// Relance l'app avec `args`, attend au plus `timeout` (puis la tue), relit `out` (au plus
/// `max_bytes`) et l'efface. `progress` : fichier où l'enfant écrit son avancement (un nombre de 0
/// à 1), relu pendant l'attente et donné au rappel. Partagé par les visages et le suivi d'une zone
/// (`tracking.rs`).
pub(crate) fn run_child(
    args: &[&std::ffi::OsStr],
    out: &Path,
    timeout: Duration,
    max_bytes: u64,
    mut progress: Option<(&Path, &mut dyn FnMut(f32))>,
) -> Result<Vec<u8>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(out);
    let mut command = Command::new(exe);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        // Trait d'extension de Windows : drapeaux de création du processus.
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW : pas de console qui clignote pendant l'analyse.
        command.creation_flags(0x0800_0000);
    }
    if let Some((file, _)) = &progress {
        let _ = std::fs::remove_file(file);
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let started = Instant::now();
    let mut last = -1.0f32;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(50));
                // `as_mut` : emprunte le rappel sans sortir le couple de l'`Option`.
                if let Some((file, report)) = progress.as_mut()
                    && let Some(done) = std::fs::read_to_string(*file)
                        .ok()
                        .and_then(|text| text.trim().parse::<f32>().ok())
                    && done > last
                {
                    last = done;
                    report(done);
                }
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("took too long".into());
            }
        }
    };
    if !status.success() {
        return Err(format!("failed ({status})"));
    }
    let size = std::fs::metadata(out).map_err(|e| e.to_string())?.len();
    if size > max_bytes {
        return Err("result too large".into());
    }
    let read = std::fs::read(out).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(out);
    if let Some((file, _)) = &progress {
        let _ = std::fs::remove_file(file);
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_media::{ColorInfo, PixelLayout, VideoFrame};

    fn frame(width: u32, height: u32, rotation: i32) -> VideoFrame {
        // Luminance qui monte de gauche à droite, chrominance neutre.
        let y = (0..height)
            .flat_map(|_| (0..width).map(move |x| (16 + x * 200 / width) as u8))
            .collect();
        VideoFrame {
            pts: Flicks(0),
            width,
            height,
            layout: PixelLayout::Nv12,
            y,
            uv: vec![128; (width.div_ceil(2) * 2 * height.div_ceil(2)) as usize],
            color: ColorInfo::default(),
            rotation_degrees: rotation,
            surface: None,
        }
    }

    #[test]
    fn a_shrunk_frame_is_gray_where_the_chroma_is_neutral() {
        let bgr = shrink_bgr(&frame(64, 36, 0), 32, 18);
        assert_eq!(bgr.len(), 32 * 18 * 3);
        assert!(
            bgr.as_chunks::<3>()
                .0
                .iter()
                .all(|p| p[0] == p[1] && p[1] == p[2])
        );
        // Sombre à gauche, clair à droite.
        assert!(bgr[0] < bgr[31 * 3]);
    }

    #[test]
    fn a_phone_video_is_turned_upright_before_the_analysis() {
        // Stockée 64 × 36, tournée de 90° : affichée 36 × 64, le gradient va de haut en bas.
        let f = frame(64, 36, 90);
        assert_eq!(display_size(&f), (36, 64));
        let bgr = shrink_bgr(&f, 18, 32);
        let top = bgr[0];
        let bottom = bgr[(31 * 18) * 3];
        assert!(top < bottom, "{top} {bottom}");
    }
}
