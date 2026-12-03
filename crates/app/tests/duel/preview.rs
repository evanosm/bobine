//! Aperçu VIDÉO du résultat d'un scénario, pour le juge Gemini et pour l'œil de l'utilisateur
//! (`bench/duel/out/<date>-<heure>-<commit>-<scénario>.mp4`, hors git).
//!
//! C'est l'EXPORT de l'app (`bobine::bench_render::export_small` : `export::freeze` puis
//! `export::run`, préréglage YouTube 1080p réduit à `HEIGHT` px de haut, 30 i/s au plus) : même
//! compositing que l'export (transform, recadrage, rotation, keyframes, formes, mot actif des
//! sous-titres, effets, transitions, masques, caméra, format de la séquence) et même mixeur
//! (volumes, fondus, ducking, nettoyage de la voix, son normalisé à -14 LUFS). Les séquences
//! visées (créées, sinon l'active) sont exportées l'une après l'autre puis mises bout à bout
//! jusqu'à `MAX_SECONDS` ; seule cette mise bout à bout passe par la commande `ffmpeg`.

use crate::scenario::flicks_to_seconds;
use editor_core::model::{Project, Sequence, TrackKind};
use std::path::{Path, PathBuf};
use std::process::Command as Process;

/// Hauteur de l'image de l'aperçu (une séquence verticale sort en 304 × 540).
pub const HEIGHT: u32 = 540;
/// Durée totale plafonnée (toutes séquences confondues) : le juge paie chaque seconde.
pub const MAX_SECONDS: f64 = 90.0;

/// Ce que l'aperçu contient, pour le prompt du juge et le rapport.
pub struct Preview {
    pub path: PathBuf,
    pub seconds: f64,
    /// Séquences montrées : nom, début dans l'aperçu, durée montrée, durée réelle (s).
    pub sequences: Vec<(String, f64, f64, f64)>,
    /// Format de chaque séquence montrée (largeur, hauteur de la séquence).
    pub formats: Vec<(u32, u32)>,
    /// Coupes entre plans (début d'un clip vidéo de média), en secondes de l'aperçu.
    pub cuts: Vec<f64>,
}

/// Séquences montrées et coupes entre plans, sans rien rendre : chaque séquence visée jusqu'à
/// `MAX_SECONDS` au total.
pub fn plan(targets: &[&Sequence]) -> Preview {
    let mut sequences = Vec::new();
    let mut formats = Vec::new();
    let mut cuts = Vec::new();
    let mut offset = 0.0;
    for (i, seq) in targets.iter().enumerate() {
        let real = flicks_to_seconds(seq.duration());
        // Part égale du reste pour chaque séquence à venir : le juge voit les 5 séquences
        // demandées, pas les 2 premières entières (banc 0.8.3 : « seules deux séquences »).
        let share = (MAX_SECONDS - offset) / (targets.len() - i) as f64;
        let shown = real.min(share);
        if shown <= 0.0 {
            break;
        }
        for track in seq.tracks.iter().filter(|t| t.kind == TrackKind::Video) {
            for clip in track
                .clips
                .iter()
                .filter(|c| c.enabled && c.media().is_some())
            {
                let at = flicks_to_seconds(clip.timeline_start);
                if at > 0.01 && at < shown {
                    cuts.push(offset + at);
                }
            }
        }
        sequences.push((seq.name.clone(), offset, shown, real));
        formats.push((seq.width, seq.height));
        offset += shown;
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    Preview {
        path: PathBuf::new(),
        seconds: offset,
        sequences,
        formats,
        cuts,
    }
}

/// Exporte les séquences visées de `after` et les met bout à bout dans `path` (MP4).
pub fn make(after: &Project, targets: &[&Sequence], path: &Path) -> Result<Preview, String> {
    let mut preview = plan(targets);
    if preview.seconds < 0.25 {
        return Err("empty sequence".into());
    }
    let mut parts = Vec::new();
    for (i, (seq, (_, _, shown, _))) in targets.iter().zip(&preview.sequences).enumerate() {
        let mut view = after.clone();
        view.active_sequence = seq.id.clone();
        let part = path.with_extension(format!("part{i}.mp4"));
        bobine::bench_render::export_small(&view, &part, HEIGHT, *shown)
            .map_err(|e| format!("export de « {} » : {e}", seq.name))?;
        parts.push(part);
    }
    let joined = join(&parts, path);
    for part in &parts {
        let _ = std::fs::remove_file(part);
    }
    joined?;
    preview.path = path.to_path_buf();
    Ok(preview)
}

/// Une seule partie : renommée. Plusieurs : mises bout à bout, chacune ajustée (bandes noires)
/// dans le cadre de la première, réencodées par la commande `ffmpeg` (libx264).
fn join(parts: &[PathBuf], path: &Path) -> Result<(), String> {
    if let [only] = parts {
        return std::fs::rename(only, path).map_err(|e| e.to_string());
    }
    let first = parts.first().ok_or("no part")?;
    let (w, h) = video_size(first)?;
    let mut cmd = Process::new("ffmpeg");
    cmd.args(["-v", "error", "-y"]);
    let mut filter = String::new();
    for (i, part) in parts.iter().enumerate() {
        cmd.arg("-i").arg(part);
        filter += &format!(
            "[{i}:v]scale={w}:{h}:force_original_aspect_ratio=decrease,\
             pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=30[v{i}];"
        );
    }
    for i in 0..parts.len() {
        filter += &format!("[v{i}][{i}:a]");
    }
    filter += &format!("concat=n={}:v=1:a=1[v][a]", parts.len());
    let out = cmd
        .args(["-filter_complex", &filter, "-map", "[v]", "-map", "[a]"])
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "28"])
        .args(["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "128k"])
        .args(["-movflags", "+faststart"])
        .arg(path)
        .output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "ffmpeg: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Largeur et hauteur de la vidéo d'un fichier (ffprobe).
pub fn video_size(path: &Path) -> Result<(u32, u32), String> {
    let out = Process::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=width,height", "-of", "csv=p=0:s=x"])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (w, h) = text
        .trim()
        .split_once('x')
        .ok_or_else(|| format!("ffprobe {path:?} : « {} »", text.trim()))?;
    Ok((
        w.parse().map_err(|_| "width")?,
        h.parse().map_err(|_| "height")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::{Placed, StartProject, build_project, probe};
    use editor_core::{Origin, Transaction, apply_transaction};
    use serde_json::json;
    use std::collections::BTreeMap;

    /// Image de l'aperçu à `seconds`, en niveaux de gris (largeur, hauteur, pixels).
    fn gray_frame(path: &Path, seconds: f64) -> (u32, u32, Vec<u8>) {
        let (w, h) = video_size(path).unwrap();
        let out = Process::new("ffmpeg")
            .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .output()
            .unwrap();
        assert_eq!(out.stdout.len(), (w * h) as usize);
        (w, h, out.stdout)
    }

    /// Moyenne de la bande du haut (5 % de la hauteur).
    fn top_band(frame: &(u32, u32, Vec<u8>)) -> f64 {
        let (w, h, px) = frame;
        let rows = (h / 20).max(1) as usize;
        let band = &px[..rows * *w as usize];
        band.iter().map(|v| f64::from(*v)).sum::<f64>() / band.len() as f64
    }

    /// Une mire 16:9 de 2 s avec un son, posée dans une séquence VERTICALE : l'aperçu est
    /// l'export de l'app (304 × 540, son compris) et suit l'échelle du clip (bandes noires
    /// à l'échelle 1, cadre rempli à l'échelle 3), ce que l'ancien aperçu approché ignorait
    /// du format et du recadrage.
    #[test]
    fn the_preview_is_the_app_export_in_the_sequence_format_with_the_clip_transform() {
        let dir = std::env::temp_dir().join(format!("bob-bench-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let media = dir.join("mire.mp4");
        let made = Process::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=640x360:rate=30:duration=2")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
            .args(["-c:v", "mpeg4", "-q:v", "4", "-c:a", "aac", "-shortest"])
            .arg(&media)
            .status()
            .unwrap();
        assert!(made.success());
        let mut infos = BTreeMap::new();
        infos.insert("m".to_string(), (media.clone(), probe(&media).unwrap()));
        let start = StartProject {
            timeline: vec![Placed {
                media: "m".into(),
                in_s: 0.0,
                dur_s: None,
            }],
            ..StartProject::default()
        };
        let project = build_project(&start, &infos, &|_| None).unwrap();
        let vertical = |scale: f64| {
            let commands = serde_json::from_value(json!([
                {"type": "SetSequenceSettings", "width": 1080, "height": 1920, "auto_settings": false},
                {"type": "SetClipProp", "clip": "c0", "prop": "scale", "value": scale}
            ]))
            .unwrap();
            let tx = Transaction {
                label: "9:16".into(),
                origin: Origin::User,
                commands,
            };
            apply_transaction(&project, &tx).unwrap().project
        };
        let render = |p: &Project, name: &str| {
            let path = dir.join(name);
            let preview = make(p, &[p.active().unwrap()], &path).unwrap();
            assert!((preview.seconds - 2.0).abs() < 0.05, "{}", preview.seconds);
            assert_eq!(preview.formats, [(1080, 1920)]);
            path
        };
        let fit = render(&vertical(1.0), "fit.mp4");
        let fill = render(&vertical(3.0), "fill.mp4");
        assert_eq!(video_size(&fit).unwrap(), (304, 540));
        let audio = Process::new("ffprobe")
            .args(["-v", "error", "-select_streams", "a", "-show_entries"])
            .args(["stream=codec_name", "-of", "csv=p=0"])
            .arg(&fit)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&audio.stdout).trim(), "aac");
        let bands = top_band(&gray_frame(&fit, 1.0));
        let filled = top_band(&gray_frame(&fill, 1.0));
        assert!(bands < 20.0, "bande du haut noire à l'échelle 1 : {bands}");
        assert!(filled > 40.0, "cadre rempli à l'échelle 3 : {filled}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
