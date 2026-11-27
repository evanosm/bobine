//! Images pour le programme natif d'un plugin (`media.frames`, lot P4) : l'app décode un média ou un
//! clip (le worker n'embarque pas FFmpeg et ne lit aucun fichier du projet), écrit les images brutes
//! dans le dossier de travail du plugin et renvoie leur chemin RELATIF à ce dossier.
//!
//! Fichiers : `frames-<n>.raw` (images bout à bout, ligne par ligne, 1 octet par pixel en `gray`,
//! 4 en `rgba`) et `frames-<n>.json` (count, width, height, format, fps, timestamps en secondes).
//!
//! `every_frame` (lot P5, Scaline) : CHAQUE image du média dont l'instant est dans `[from, to)`,
//! sans cadence imposée ; deux lots consécutifs (`to` de l'un = `from` du suivant) ne se
//! recouvrent pas et ne laissent aucun trou.
//! Un média est HOSTILE : ouvert seulement par `editor_media` (`input::open_input`), taille de sortie
//! et volume total bornés, aucune erreur ne remonte au plugin avec un chemin de fichier.

use crate::native_worker::{frames_allowed, frames_slot};
use editor_core::ids::{ClipId, MediaId};
use editor_core::model::{Clip, ClipSource, MediaKind};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Rational};
use editor_extensions::native::{NativeError, codes};
use editor_media::{DecoderOptions, RgbaImage, VideoDecoder, VideoFrame};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Plus grand côté d'une image envoyée à un worker.
pub const MAX_SIDE: u32 = 1920;
/// Cadence par défaut et maximale des images envoyées.
pub const DEFAULT_FPS: u32 = 8;
pub const MAX_FPS: u32 = 30;
/// Volume d'un lot d'images, et nombre d'images au plus.
pub const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_FRAMES: usize = 20_000;
/// Même tolérance que le lecteur et l'export pour choisir l'image d'un instant.
const TOLERANCE: Flicks = Flicks(FLICKS_PER_SECOND / 1000);
/// Lots gardés dans le dossier de travail : le nouveau et le précédent.
const KEPT_SETS: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FrameFormat {
    /// Luminance, 1 octet par pixel.
    Gray,
    /// Rouge, vert, bleu, alpha : 4 octets par pixel.
    Rgba,
}

impl FrameFormat {
    fn bytes_per_pixel(self) -> u64 {
        match self {
            FrameFormat::Gray => 1,
            FrameFormat::Rgba => 4,
        }
    }
}

/// Demande d'un plugin : un média (temps du média) OU un clip (temps depuis le début du clip).
/// `from` / `to` en secondes, tout le média ou tout le clip par défaut.
#[derive(Debug, Clone, Deserialize, Type)]
pub struct FramesRequest {
    #[serde(default)]
    pub media: Option<String>,
    #[serde(default)]
    pub clip: Option<String>,
    #[serde(default)]
    pub from: Option<f64>,
    #[serde(default)]
    pub to: Option<f64>,
    pub width: u32,
    pub height: u32,
    pub format: FrameFormat,
    #[serde(default)]
    pub fps: Option<u32>,
    /// Chaque image décodée du média dans `[from, to)` (avec `media` seulement) ; `fps` ignoré.
    #[serde(default)]
    pub every_frame: bool,
}

/// Ce qui a été écrit, chemins relatifs au dossier de travail du plugin.
#[derive(Debug, Clone, Serialize, Type)]
pub struct FramesResult {
    pub raw: String,
    pub header: String,
    pub count: u32,
    pub width: u32,
    pub height: u32,
}

/// En-tête `frames-<n>.json`, lu par le worker.
#[derive(Debug, Clone, Serialize)]
struct Header<'a> {
    raw: &'a str,
    count: u32,
    width: u32,
    height: u32,
    format: FrameFormat,
    /// Cadence demandée ; avec `every_frame`, cadence nominale du média arrondie.
    fps: u32,
    every_frame: bool,
    bytes_per_frame: u64,
    /// Instant de chaque image, en secondes (temps du média, ou depuis le début du clip).
    timestamps: Vec<f64>,
}

fn invalid(message: impl Into<String>) -> NativeError {
    NativeError::new(codes::INVALID_PARAMS, message)
}

/// Correspondance entre le temps de la demande et le temps du média.
#[derive(Debug, Clone)]
enum TimeMap {
    Media,
    Clip(Box<Clip>),
}

impl TimeMap {
    fn to_source(&self, t: Flicks) -> Flicks {
        match self {
            TimeMap::Media => t,
            TimeMap::Clip(clip) => clip.source_time_at(t),
        }
    }
    fn to_request(&self, t: Flicks) -> Flicks {
        match self {
            TimeMap::Media => t,
            TimeMap::Clip(clip) => clip.local_at_source(t),
        }
    }
}

/// Secondes reçues d'un plugin → `Flicks` (le temps de l'app n'est jamais un flottant).
fn seconds(value: f64) -> Result<Flicks, NativeError> {
    if !value.is_finite() || !(0.0..=1e6).contains(&value) {
        return Err(invalid("from and to are seconds between 0 and 1e6"));
    }
    Ok(Flicks((value * FLICKS_PER_SECOND as f64).round() as i64))
}

/// Intervalle demandé `[from, to)`, ramené dans `[0, length]`, non vide.
fn span(
    from: Option<f64>,
    to: Option<f64>,
    length: Flicks,
) -> Result<(Flicks, Flicks), NativeError> {
    let start = from
        .map(seconds)
        .transpose()?
        .unwrap_or(Flicks::ZERO)
        .min(length);
    let end = to.map(seconds).transpose()?.unwrap_or(length).min(length);
    if end <= start {
        return Err(invalid("empty time range"));
    }
    Ok((start, end))
}

/// Instants des images, dans le temps de la demande : `start + k / fps` tant que `< end`.
fn targets(start: Flicks, end: Flicks, fps: u32) -> Vec<Flicks> {
    let mut out = Vec::new();
    let fps = i64::from(fps.max(1));
    let mut k = 0i64;
    loop {
        let t = Flicks(start.0 + k * FLICKS_PER_SECOND / fps);
        if t >= end || out.len() >= MAX_FRAMES {
            return out;
        }
        out.push(t);
        k += 1;
    }
}

/// Taille de sortie : l'image affichée tient dans `max_w` × `max_h` (et `MAX_SIDE`), proportions
/// gardées, jamais agrandie.
fn output_size(shown_w: u32, shown_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let (shown_w, shown_h) = (u64::from(shown_w.max(1)), u64::from(shown_h.max(1)));
    let max_w = u64::from(max_w.clamp(1, MAX_SIDE)).min(shown_w);
    let max_h = u64::from(max_h.clamp(1, MAX_SIDE)).min(shown_h);
    // Le côté le plus contraint décide : comparer les rapports sans flottant.
    if max_w * shown_h <= max_h * shown_w {
        let h = (max_w * shown_h / shown_w).max(1);
        (max_w as u32, h as u32)
    } else {
        let w = (max_h * shown_w / shown_h).max(1);
        (w as u32, max_h as u32)
    }
}

fn check_budget(
    count: usize,
    width: u32,
    height: u32,
    format: FrameFormat,
) -> Result<(), NativeError> {
    let total = count as u64 * u64::from(width) * u64::from(height) * format.bytes_per_pixel();
    if count >= MAX_FRAMES || total > MAX_TOTAL_BYTES {
        return Err(NativeError::new(
            "too_many_frames",
            format!(
                "{count} frames of {width}x{height} exceed {} MB or {MAX_FRAMES} frames: ask for a shorter range, a lower fps or a smaller size",
                MAX_TOTAL_BYTES / (1024 * 1024)
            ),
        ));
    }
    Ok(())
}

/// Images au plus dans un lot de cette taille (même plafond que `check_budget`).
fn max_frames(width: u32, height: u32, format: FrameFormat) -> usize {
    let frame = u64::from(width) * u64::from(height) * format.bytes_per_pixel();
    let by_bytes = MAX_TOTAL_BYTES / frame.max(1);
    usize::try_from(by_bytes)
        .unwrap_or(usize::MAX)
        .min(MAX_FRAMES - 1)
}

/// Cadence nominale arrondie à l'image près (en-tête d'un lot `every_frame`), au moins 1.
fn nominal_fps(fps: Rational) -> u32 {
    let den = fps.den.max(1);
    (fps.num.saturating_add(den / 2) / den).max(1)
}

/// Luminance BT.709 d'un pixel RGBA, en entiers.
fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((54 * u32::from(r) + 183 * u32::from(g) + 19 * u32::from(b) + 128) >> 8) as u8
}

fn pixels(image: &RgbaImage, format: FrameFormat) -> Vec<u8> {
    match format {
        FrameFormat::Rgba => image.data.clone(),
        FrameFormat::Gray => image
            .data
            // `as_chunks::<4>` découpe en tableaux de 4 octets (un pixel), le reste éventuel est ignoré.
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[r, g, b, _]| luma(*r, *g, *b))
            .collect(),
    }
}

/// Ce qu'il faut décoder, tiré du projet.
struct Source {
    path: PathBuf,
    kind: MediaKind,
    shown_w: u32,
    shown_h: u32,
    /// Cadence nominale du média (budget de `every_frame`).
    fps: Rational,
    map: TimeMap,
    start: Flicks,
    end: Flicks,
}

fn resolve(app: &AppHandle, request: &FramesRequest) -> Result<Source, NativeError> {
    let project = crate::project::current_project(app);
    let (media_id, map, length) = match (&request.media, &request.clip) {
        (Some(media), None) => (MediaId::new(media.clone()), TimeMap::Media, None),
        (None, Some(clip_id)) => {
            let wanted = ClipId::new(clip_id.clone());
            let clip = project
                .sequences
                .iter()
                .flat_map(|s| s.tracks.iter())
                .flat_map(|t| t.clips.iter())
                .find(|c| c.id == wanted)
                .cloned()
                .ok_or_else(|| invalid("unknown clip"))?;
            let ClipSource::Media { id } = &clip.source else {
                return Err(invalid("this clip shows no media"));
            };
            let id = id.clone();
            let duration = clip.duration;
            (id, TimeMap::Clip(Box::new(clip)), Some(duration))
        }
        _ => return Err(invalid("give either media or clip")),
    };
    let asset = project
        .asset(&media_id)
        .ok_or_else(|| invalid("unknown media"))?;
    let info = asset
        .info
        .clone()
        .ok_or_else(|| NativeError::new("not_ready", "the media is still being analysed"))?;
    if !info.has_video() {
        return Err(NativeError::new("no_video", "this media has no image"));
    }
    let length = match (length, info.kind) {
        (Some(clip), _) => clip,
        // Une image fixe n'a pas de durée : une seule image.
        (None, MediaKind::Image) => Flicks(FLICKS_PER_SECOND),
        (None, _) => info.duration,
    };
    let (start, end) = span(request.from, request.to, length)?;
    Ok(Source {
        path: PathBuf::from(&asset.path),
        kind: info.kind,
        shown_w: info.width,
        shown_h: info.height,
        fps: info.fps,
        map,
        start,
        end,
    })
}

/// Erreur de décodage pour le plugin : jamais le chemin du fichier (il est dans le journal).
fn decode_failed(error: impl std::fmt::Display) -> NativeError {
    tracing::warn!(%error, "images pour un plugin : décodage en échec");
    NativeError::new("decode_failed", "the media could not be decoded")
}

/// Décode les images demandées et les écrit dans `out` ; renvoie leurs instants (temps du média).
fn decode_into(
    source: &Source,
    times: &[Flicks],
    size: (u32, u32),
    format: FrameFormat,
    out: &mut impl Write,
) -> Result<Vec<Flicks>, NativeError> {
    let (width, height) = size;
    if source.kind == MediaKind::Image {
        let image = editor_media::decode_still_rgba(&source.path).map_err(decode_failed)?;
        let scaled = editor_media::scale_rgba(&image, width, height);
        out.write_all(&pixels(&scaled, format))
            .map_err(write_failed)?;
        return Ok(vec![Flicks::ZERO]);
    }
    let targets: Vec<Flicks> = times.iter().map(|&t| source.map.to_source(t)).collect();
    let Some(&first) = targets.first() else {
        return Ok(Vec::new());
    };
    // Décodeur matériel si possible (repli logiciel automatique), 8 bits : de l'analyse, pas de l'export.
    let mut decoder = VideoDecoder::open(
        &source.path,
        DecoderOptions {
            hardware: true,
            keep_10bit: false,
        },
    )
    .map_err(decode_failed)?;
    // Un seul décodeur, une seule recherche, puis on avance image par image (jamais de relance).
    let mut pending: Option<VideoFrame> = decoder.seek(first).map_err(decode_failed)?;
    let mut next = 0usize;
    let mut stamps = Vec::new();
    while next < targets.len() {
        let frame = match pending.take() {
            Some(frame) => frame,
            None => match decoder.next_frame().map_err(decode_failed)? {
                Some(frame) => frame,
                None => break,
            },
        };
        if frame.pts + TOLERANCE < targets[next] {
            continue;
        }
        // Une image GPU (zéro-copie) n'a pas ses plans en mémoire : `into_cpu` les copie.
        let frame = frame.into_cpu().map_err(decode_failed)?;
        let image = editor_media::frame_to_rgba(&frame, width, height);
        out.write_all(&pixels(&image, format))
            .map_err(write_failed)?;
        stamps.push(frame.pts);
        // Une image source sert au plus une fois, même si la cadence demandée est plus haute.
        while next < targets.len() && targets[next] <= frame.pts + TOLERANCE {
            next += 1;
        }
    }
    Ok(stamps)
}

/// Nombre d'images d'un média à cadence `fps` dans `[start, end)`, estimé AVANT de décoder
/// (une de plus que la division, par prudence : le budget ne doit jamais être sous-estimé).
fn every_frame_count(start: Flicks, end: Flicks, fps: Rational) -> usize {
    let frames = Flicks(end.0 - start.0).to_frame_floor(fps).max(0) + 1;
    usize::try_from(frames).unwrap_or(usize::MAX)
}

/// Une image appartient au lot si son instant est dans `[start, end)` : un lot qui commence là
/// où le précédent finit ne la reprend pas.
fn in_range(pts: Flicks, start: Flicks, end: Flicks) -> bool {
    pts >= start && pts < end
}

/// Décode CHAQUE image de `[source.start, source.end)` (temps du média) et l'écrit dans `out` ;
/// au-delà de `max_frames` images (cadence variable plus haute que la nominale), refus.
fn decode_every_frame(
    source: &Source,
    size: (u32, u32),
    format: FrameFormat,
    max_frames: usize,
    out: &mut impl Write,
) -> Result<Vec<Flicks>, NativeError> {
    let (width, height) = size;
    if source.kind == MediaKind::Image {
        return decode_into(source, &[source.start], size, format, out);
    }
    let mut decoder = VideoDecoder::open(
        &source.path,
        DecoderOptions {
            hardware: true,
            keep_10bit: false,
        },
    )
    .map_err(decode_failed)?;
    // `seek` rend l'image affichée à `start`, qui peut commencer avant : elle est alors ignorée.
    let mut pending: Option<VideoFrame> = decoder.seek(source.start).map_err(decode_failed)?;
    let mut stamps = Vec::new();
    loop {
        let frame = match pending.take() {
            Some(frame) => frame,
            None => match decoder.next_frame().map_err(decode_failed)? {
                Some(frame) => frame,
                None => break,
            },
        };
        if frame.pts >= source.end {
            break;
        }
        if !in_range(frame.pts, source.start, source.end) {
            continue;
        }
        if stamps.len() >= max_frames {
            return Err(NativeError::new(
                "too_many_frames",
                "this range holds more images than its frame rate says: ask for a shorter range",
            ));
        }
        let frame = frame.into_cpu().map_err(decode_failed)?;
        let image = editor_media::frame_to_rgba(&frame, width, height);
        out.write_all(&pixels(&image, format))
            .map_err(write_failed)?;
        stamps.push(frame.pts);
    }
    Ok(stamps)
}

/// Écriture en échec : `disk_full` si le disque est plein (le plugin peut le dire clairement).
pub fn write_failed(error: std::io::Error) -> NativeError {
    if crate::disk_space::is_full(&error) {
        tracing::warn!(%error, "images pour un plugin : disque plein");
        return NativeError::new(codes::DISK_FULL, "not enough disk space");
    }
    NativeError::new("write_failed", error.to_string())
}

/// Retire les lots d'images trop anciens du dossier de travail (garde `KEPT_SETS` lots).
fn prune(dir: &Path, number: u32) {
    let Some(oldest_kept) = number.checked_sub(KEPT_SETS - 1) else {
        return;
    };
    for old in 1..oldest_kept {
        for ext in ["raw", "json"] {
            let path = dir.join(format!("frames-{old}.{ext}"));
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

fn extract(
    app: &AppHandle,
    id: &str,
    request: &FramesRequest,
) -> Result<FramesResult, NativeError> {
    frames_allowed(app, id)?;
    if request.every_frame && request.clip.is_some() {
        return Err(invalid("every_frame works with media, not clip"));
    }
    // `every_frame` ignore la cadence demandée (elle n'est donc pas vérifiée).
    let asked_fps = if request.every_frame {
        DEFAULT_FPS
    } else {
        request.fps.unwrap_or(DEFAULT_FPS)
    };
    if !(1..=MAX_FPS).contains(&asked_fps) {
        return Err(invalid(format!("fps between 1 and {MAX_FPS}")));
    }
    if request.width == 0 || request.height == 0 {
        return Err(invalid("width and height must be positive"));
    }
    let source = resolve(app, request)?;
    let (width, height) = output_size(
        source.shown_w,
        source.shown_h,
        request.width,
        request.height,
    );
    let every_frame = request.every_frame && source.kind != MediaKind::Image;
    let times = if source.kind == MediaKind::Image {
        vec![source.start]
    } else if every_frame {
        Vec::new()
    } else {
        targets(source.start, source.end, asked_fps)
    };
    // Budget vérifié AVANT de décoder ; avec `every_frame`, estimé depuis la cadence du média.
    let expected = if every_frame {
        every_frame_count(source.start, source.end, source.fps)
    } else {
        times.len()
    };
    check_budget(expected, width, height, request.format)?;
    let fps = if every_frame {
        nominal_fps(source.fps)
    } else {
        asked_fps
    };

    let (dir, number) = frames_slot(app, id)?;
    prune(&dir, number);
    let raw = format!("frames-{number}.raw");
    let header_name = format!("frames-{number}.json");
    let file = std::fs::File::create(dir.join(&raw)).map_err(write_failed)?;
    let mut out = std::io::BufWriter::new(file);
    let size = (width, height);
    let decoded = if every_frame {
        let max = max_frames(width, height, request.format);
        decode_every_frame(&source, size, request.format, max, &mut out)
    } else {
        decode_into(&source, &times, size, request.format, &mut out)
    };
    let stamps = match decoded {
        Ok(stamps) => stamps,
        Err(e) => {
            drop(out);
            let _ = std::fs::remove_file(dir.join(&raw));
            return Err(e);
        }
    };
    out.flush().map_err(write_failed)?;
    if stamps.is_empty() {
        let _ = std::fs::remove_file(dir.join(&raw));
        return Err(NativeError::new("no_frames", "no image in this range"));
    }
    let header = Header {
        raw: &raw,
        count: stamps.len() as u32,
        width,
        height,
        format: request.format,
        fps,
        every_frame,
        bytes_per_frame: u64::from(width) * u64::from(height) * request.format.bytes_per_pixel(),
        timestamps: stamps
            .iter()
            .map(|&t| source.map.to_request(t).as_seconds_f64())
            .collect(),
    };
    let json =
        serde_json::to_vec(&header).map_err(|e| NativeError::new("write_failed", e.to_string()))?;
    std::fs::write(dir.join(&header_name), json).map_err(write_failed)?;
    let count = header.count;
    tracing::info!(extension = %id, count, width, height, format = ?request.format, "images écrites pour un plugin");
    Ok(FramesResult {
        raw,
        header: header_name,
        count,
        width,
        height,
    })
}

/// Décode des images d'un média ou d'un clip pour le programme natif d'un plugin (`media.frames`).
#[tauri::command]
#[specta::specta]
pub async fn extension_media_frames(
    id: String,
    request: FramesRequest,
    app: AppHandle,
) -> Result<FramesResult, NativeError> {
    tauri::async_runtime::spawn_blocking(move || extract(&app, &id, &request))
        .await
        .map_err(|e| NativeError::new("decode_failed", e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = FLICKS_PER_SECOND;

    #[test]
    fn images_are_taken_at_the_requested_rate_inside_the_range() {
        assert_eq!(
            targets(Flicks(S), Flicks(2 * S), 4),
            vec![
                Flicks(S),
                Flicks(S + S / 4),
                Flicks(S + S / 2),
                Flicks(S + 3 * S / 4)
            ]
        );
        assert!(targets(Flicks(S), Flicks(S), 8).is_empty());
    }

    #[test]
    fn the_range_defaults_to_everything_and_stays_inside_it() {
        assert_eq!(
            span(None, None, Flicks(3 * S)),
            Ok((Flicks::ZERO, Flicks(3 * S)))
        );
        assert_eq!(
            span(Some(1.0), Some(99.0), Flicks(3 * S)),
            Ok((Flicks(S), Flicks(3 * S)))
        );
        assert!(span(Some(2.0), Some(1.0), Flicks(3 * S)).is_err());
        assert!(span(Some(f64::NAN), None, Flicks(3 * S)).is_err());
        assert!(span(Some(-1.0), None, Flicks(3 * S)).is_err());
    }

    #[test]
    fn the_output_fits_the_box_keeps_its_ratio_and_never_grows() {
        assert_eq!(output_size(1920, 1080, 320, 320), (320, 180));
        assert_eq!(output_size(1080, 1920, 320, 320), (180, 320));
        assert_eq!(output_size(640, 360, 4000, 4000), (640, 360));
        assert_eq!(output_size(7680, 4320, 4000, 4000), (1920, 1080));
    }

    #[test]
    fn a_request_over_the_budget_is_refused_before_decoding() {
        assert!(check_budget(10, 320, 180, FrameFormat::Gray).is_ok());
        let error = check_budget(100, 1920, 1080, FrameFormat::Rgba).expect_err("trop gros");
        assert_eq!(error.code, "too_many_frames");
        assert!(check_budget(MAX_FRAMES, 1, 1, FrameFormat::Gray).is_err());
    }

    #[test]
    fn gray_is_the_luminance_of_each_pixel() {
        assert_eq!(luma(0, 0, 0), 0);
        assert_eq!(luma(255, 255, 255), 255);
        let image = RgbaImage {
            width: 2,
            height: 1,
            data: vec![255, 255, 255, 255, 0, 0, 0, 255],
        };
        assert_eq!(pixels(&image, FrameFormat::Gray), vec![255, 0]);
        assert_eq!(pixels(&image, FrameFormat::Rgba).len(), 8);
    }

    #[test]
    fn every_frame_budget_is_estimated_from_the_media_frame_rate() {
        let fps30 = Rational::new_unchecked(30, 1);
        assert_eq!(every_frame_count(Flicks::ZERO, Flicks(S), fps30), 31);
        let ntsc = Rational::new_unchecked(30000, 1001);
        assert_eq!(every_frame_count(Flicks(S), Flicks(2 * S), ntsc), 30);
        // 10 min de 4K en RGBA : refusé avant de décoder.
        let count = every_frame_count(Flicks::ZERO, Flicks(600 * S), fps30);
        assert!(check_budget(count, 1920, 1080, FrameFormat::Rgba).is_err());
        assert_eq!(nominal_fps(ntsc), 30);
        assert_eq!(nominal_fps(Rational::new_unchecked(24000, 1001)), 24);
    }

    #[test]
    fn consecutive_every_frame_batches_neither_overlap_nor_leave_a_gap() {
        // Images à 29,97 i/s : chaque instant tombe dans exactement un lot `[k, k+1)` s.
        let ntsc = Rational::new_unchecked(30000, 1001);
        for n in 0..300 {
            let pts = Flicks::from_frame(n, ntsc);
            let owners = (0..11)
                .filter(|k| in_range(pts, Flicks(k * S), Flicks((k + 1) * S)))
                .count();
            assert_eq!(owners, 1, "image {n}");
        }
    }

    fn fixture_source(name: &str, start: Flicks, end: Flicks) -> Source {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../media/tests/fixtures")
            .join(name);
        let info = editor_media::probe(&path).expect("probe").to_media_info();
        Source {
            path,
            kind: info.kind,
            shown_w: info.width,
            shown_h: info.height,
            fps: info.fps,
            map: TimeMap::Media,
            start,
            end,
        }
    }

    #[test]
    fn every_frame_batches_decode_each_image_of_the_media_exactly_once() {
        // 3 s à 30 i/s, en trois lots d'une seconde puis en un seul lot.
        let name = "camera-1080p-h264-aac.mp4";
        let mut batched = Vec::new();
        for k in 0..3 {
            let source = fixture_source(name, Flicks(k * S), Flicks((k + 1) * S));
            let mut out = Vec::new();
            let stamps = decode_every_frame(&source, (32, 18), FrameFormat::Gray, 1000, &mut out)
                .expect("décodage");
            assert_eq!(out.len(), stamps.len() * 32 * 18);
            assert!(
                stamps
                    .iter()
                    .all(|&t| in_range(t, source.start, source.end))
            );
            batched.extend(stamps);
        }
        let whole = fixture_source(name, Flicks::ZERO, Flicks(3 * S));
        let mut out = Vec::new();
        let all = decode_every_frame(&whole, (32, 18), FrameFormat::Gray, 1000, &mut out)
            .expect("décodage");
        assert_eq!(all.len(), 90);
        assert_eq!(batched, all);
        // Au-delà du plafond d'images, le lot est refusé.
        let error = decode_every_frame(&whole, (32, 18), FrameFormat::Gray, 10, &mut Vec::new())
            .expect_err("trop d'images");
        assert_eq!(error.code, "too_many_frames");
    }

    #[test]
    fn only_the_last_two_sets_of_images_are_kept() {
        let dir = std::env::temp_dir().join(format!("bobine-frames-prune-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dossier");
        for n in 1..=3 {
            std::fs::write(dir.join(format!("frames-{n}.raw")), b"x").expect("écrit");
        }
        prune(&dir, 4);
        assert!(!dir.join("frames-1.raw").exists() && !dir.join("frames-2.raw").exists());
        assert!(dir.join("frames-3.raw").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
