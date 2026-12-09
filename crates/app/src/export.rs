//! Export (M4, knowledge/05) : snapshot de la séquence → rendu wgpu pleine résolution depuis
//! les ORIGINAUX → encodeur → mux. Le son est mixé hors temps réel par le même mixeur que la
//! lecture, puis normalisé si demandé (mesure sur une première passe, gain à la seconde).
//!
//! Ce fichier : le pipeline (`run`), les préréglages et l'export figé (`freeze`). Les exports
//! passent par la file d'attente (`export_queue.rs`), un thread par tâche, sur une copie du projet.

use crate::export_queue::ExportStatus;
use crate::export_settings::{
    self, ExportPreset, ExportSettings, Resolved, ScaleMode, SettingIssue, SubtitleMode,
    builtin_presets,
};
use crate::graphics_layers::{GraphicLayers, LayerSize, Upload};
use crate::mixer::{BLOCK_FRAMES, SequenceMix};
use crate::player::{adjustment_draw, layer_draw, retime_blend};
use crate::project;
use crate::timeline::Timeline;
use crate::video_pool::{FRAME_TOLERANCE, REVERSE_CHUNK, decode_chunk};
use editor_core::Flicks;
use editor_core::captions;
use editor_core::model::Project;
use editor_core::playback::{LayerContent, video_layers_measured};
use editor_core::subtitles;
use editor_media::{
    AudioEncodeConfig, ColorInfo, ColorMatrix, DecoderOptions, EncoderInfo, LoudnessMeter, Muxer,
    PixelLayout, RgbaImage, Transfer, VideoDecoder, VideoEncodeConfig, VideoFrame,
    available_video_encoders, decode_still_rgba, normalization_gain_db,
};
use editor_render::{
    LayerDraw, Matrix, OffscreenRenderer, TransferFn, YuvColor, YuvFrame, output_frame_scale,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tauri::AppHandle;

/// Plage exportée, en temps de séquence.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct ExportRange {
    pub start: Flicks,
    pub end: Flicks,
}

/// Un export figé au moment de l'ajout à la file : copie de la séquence (les originaux, pas de
/// proxys), réglages résolus et plage. Il ne référence JAMAIS le projet vivant.
pub struct FrozenExport {
    pub timeline: Timeline,
    pub settings: ExportSettings,
    pub resolved: Resolved,
    pub range: (Flicks, Flicks),
    /// Écrit à côté de la vidéo une fois l'export réussi.
    pub subtitles: Option<SubtitleFile>,
}

/// Le fichier de sous-titres écrit à côté de la vidéo (0.6.3).
pub struct SubtitleFile {
    pub format: subtitles::Format,
    pub text: String,
}

/// Applique le choix de sous-titres d'un export : sauf « incrustés », les pistes de sous-titres
/// quittent la copie qu'on rend (elles ne sont pas dessinées) ; en « fichier », renvoie le fichier,
/// calé sur la plage exportée (0 = début de la plage). Sans sous-titre, pas de fichier.
fn take_subtitles(
    timeline: &mut Timeline,
    mode: SubtitleMode,
    (start, end): (Flicks, Flicks),
) -> Option<SubtitleFile> {
    if mode == SubtitleMode::Burned {
        return None;
    }
    let mut cues = Vec::new();
    for track in timeline
        .sequence
        .tracks
        .iter()
        .filter(|t| captions::is_captions_track(t))
    {
        if !track.muted {
            cues.extend(subtitles::cues_of_track(track));
        }
    }
    timeline
        .sequence
        .tracks
        .retain(|t| !captions::is_captions_track(t));
    let format = match mode {
        SubtitleMode::Srt => subtitles::Format::Srt,
        SubtitleMode::Vtt => subtitles::Format::Vtt,
        _ => return None,
    };
    cues.sort_by_key(|c| (c.start, c.end));
    let cues = subtitles::crop_cues(cues, start, end);
    if cues.is_empty() {
        return None;
    }
    Some(SubtitleFile {
        format,
        text: subtitles::write(&cues, format),
    })
}

/// Fige l'export de la séquence active. Refuse un réglage impossible ou une plage vide.
pub fn freeze(
    project: &Project,
    settings: &ExportSettings,
    range: Option<ExportRange>,
    encoders: &[EncoderInfo],
) -> Result<FrozenExport, String> {
    let sequence = project.active().ok_or("no active sequence")?;
    if let Some(first) = export_settings::issues(settings, sequence, encoders).first() {
        return Err(format!("{}: {}", first.field, first.code));
    }
    let (start, end) = export_range(sequence, range);
    if end <= start {
        return Err("empty range".into());
    }
    let mut timeline =
        Timeline::from_project(project, &HashMap::new()).ok_or("no active sequence")?;
    let subtitles = take_subtitles(&mut timeline, settings.subtitles, (start, end));
    let resolved =
        export_settings::resolve(settings, sequence, (end - start).as_seconds_f64(), encoders);
    // L'export encode les réglages adaptés à l'encodeur Auto, ceux que `resolve` a chiffrés.
    let (settings, _) = export_settings::adapt_to_auto_encoder(settings, sequence, encoders);
    Ok(FrozenExport {
        timeline,
        settings,
        resolved,
        range: (start, end),
        subtitles,
    })
}

// --- Commandes IPC ------------------------------------------------------------------------

/// Encodeurs vidéo utilisables sur cette machine (testés une fois, environ une seconde).
#[tauri::command]
#[specta::specta]
pub async fn get_export_encoders() -> Vec<EncoderInfo> {
    tauri::async_runtime::spawn_blocking(available_video_encoders)
        .await
        .unwrap_or_default()
}

/// Ce que donneront ces réglages sur la séquence (résolution, cadence, taille estimée) et ce
/// qui est impossible (champs à griser, avec la raison).
#[derive(Debug, Clone, Serialize, Type)]
pub struct ExportPreview {
    pub resolved: Resolved,
    pub issues: Vec<SettingIssue>,
}

#[tauri::command]
#[specta::specta]
pub async fn preview_export(
    settings: ExportSettings,
    range: Option<ExportRange>,
    app: AppHandle,
) -> Result<ExportPreview, String> {
    let project = project::current_project(&app);
    let sequence = project.active().ok_or("no active sequence")?.clone();
    let encoders = tauri::async_runtime::spawn_blocking(available_video_encoders)
        .await
        .unwrap_or_default();
    let (start, end) = export_range(&sequence, range);
    Ok(ExportPreview {
        resolved: export_settings::resolve(
            &settings,
            &sequence,
            (end - start).as_seconds_f64(),
            &encoders,
        ),
        issues: export_settings::issues(&settings, &sequence, &encoders),
    })
}

/// Nom de fichier proposé pour l'export : modèle avec `{projet}`, `{sequence}`, `{preset}`,
/// `{date}` (knowledge/05), sans l'extension.
#[tauri::command]
#[specta::specta]
pub fn export_file_name(template: String, preset: String, app: AppHandle) -> String {
    let project = project::current_project(&app);
    let status = project::get_project_status(app.clone());
    let project_name = status
        .file
        .as_deref()
        .and_then(|f| Path::new(f).file_stem())
        .and_then(|s| s.to_str())
        .unwrap_or("Bobine")
        .to_owned();
    let sequence = project.active().map(|s| s.name.clone()).unwrap_or_default();
    export_settings::file_name(&template, &project_name, &sequence, &preset, &today())
}

/// Fichier produit par un export : un des formats que Bobine écrit, et qui existe encore.
/// L'UI ne peut donc pas faire ouvrir autre chose par ces deux commandes.
fn exported_file(path: &str) -> Result<PathBuf, String> {
    let file = PathBuf::from(path);
    let known = file.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["mp4", "mov", "wav", "mp3"]
            .iter()
            .any(|k| e.eq_ignore_ascii_case(k))
    });
    if known && file.is_file() {
        Ok(file)
    } else {
        Err("not_found".into())
    }
}

/// « Afficher dans le Finder » (fin d'export) : le dossier s'ouvre avec le fichier sélectionné.
#[tauri::command]
#[specta::specta]
pub fn reveal_export(path: String) -> Result<(), String> {
    let file = exported_file(&path)?;
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", file.display()))
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
            .arg("-R")
            .arg(&file)
            .spawn()
    } else {
        let dir = file.parent().map(PathBuf::from).unwrap_or_default();
        std::process::Command::new("xdg-open").arg(dir).spawn()
    };
    result.map(|_| ()).map_err(|e| e.to_string())
}

/// Date du jour `AAAA-MM-JJ` (UTC), sans dépendance de calendrier.
fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Jours depuis 1970 → (année, mois, jour). Algorithme de Howard Hinnant (domaine public).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

// --- Préréglages ---------------------------------------------------------------------------

fn presets_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::paths::config_dir(app)?.join("export-presets.json"))
}

fn read_user_presets(app: &AppHandle) -> Vec<ExportPreset> {
    let Ok(path) = presets_path(app) else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    // Un fichier invalide n'empêche pas d'exporter : les préréglages fournis restent.
    serde_json::from_str(&text).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "préréglages utilisateur illisibles");
        Vec::new()
    })
}

fn write_user_presets(app: &AppHandle, presets: &[ExportPreset]) -> Result<(), String> {
    let path = presets_path(app)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(presets).map_err(|e| e.to_string())?;
    let temporary = path.with_extension("json.part");
    std::fs::write(&temporary, json).map_err(|e| e.to_string())?;
    std::fs::rename(&temporary, &path).map_err(|e| e.to_string())
}

/// Préréglages fournis, puis ceux de l'utilisateur.
#[tauri::command]
#[specta::specta]
pub fn list_export_presets(app: AppHandle) -> Vec<ExportPreset> {
    let mut list = builtin_presets();
    list.extend(read_user_presets(&app));
    list
}

/// Enregistre (ou remplace, même id) un préréglage utilisateur.
#[tauri::command]
#[specta::specta]
pub fn save_export_preset(
    preset: ExportPreset,
    app: AppHandle,
) -> Result<Vec<ExportPreset>, String> {
    let mut user = read_user_presets(&app);
    let mut preset = preset;
    preset.builtin = false;
    preset.version = export_settings::PRESET_VERSION;
    user.retain(|p| p.id != preset.id);
    user.push(preset);
    write_user_presets(&app, &user)?;
    Ok(list_export_presets(app))
}

#[tauri::command]
#[specta::specta]
pub fn delete_export_preset(id: String, app: AppHandle) -> Result<Vec<ExportPreset>, String> {
    let mut user = read_user_presets(&app);
    user.retain(|p| p.id != id);
    write_user_presets(&app, &user)?;
    Ok(list_export_presets(app))
}

// --- Pipeline ------------------------------------------------------------------------------

fn export_range(
    sequence: &editor_core::model::Sequence,
    range: Option<ExportRange>,
) -> (Flicks, Flicks) {
    let duration = sequence.duration();
    match range {
        Some(r) => (r.start.max(Flicks::ZERO), r.end.min(duration)),
        None => (Flicks::ZERO, duration),
    }
}

/// Couleurs d'une frame décodée → paramètres du shader (même conversion que la lecture).
pub fn yuv_color(color: &ColorInfo) -> YuvColor {
    YuvColor {
        full_range: color.full_range,
        matrix: match color.matrix {
            ColorMatrix::Bt601 => Matrix::Bt601,
            ColorMatrix::Bt709 => Matrix::Bt709,
            ColorMatrix::Bt2020 => Matrix::Bt2020,
        },
        transfer: match color.transfer {
            Transfer::Sdr => TransferFn::Sdr,
            Transfer::Pq => TransferFn::Pq,
            Transfer::Hlg => TransferFn::Hlg,
        },
    }
}

/// Lecture séquentielle d'un clip vidéo pendant l'export : chaque image demandée est la
/// dernière image du fichier commencée à cet instant. Jamais d'image manquante : on décode
/// jusqu'à elle (pas de frame noire, knowledge/05).
struct ClipSource {
    decoder: Option<VideoDecoder>,
    current: Option<VideoFrame>,
    upcoming: Option<VideoFrame>,
    ended: bool,
    still: Option<RgbaImage>,
    /// Clip lu à l'envers (E1) : morceau de média décodé vers l'avant, servi en reculant
    /// (même stratégie que le lecteur, `video_pool::decode_chunk`).
    reversed: bool,
    chunk: Vec<VideoFrame>,
    /// Instant de l'image déjà envoyée au compositing : la même image demandée de nouveau
    /// (vignettes Effets, plusieurs rendus du même instant) n'est pas renvoyée au GPU.
    uploaded: Option<Flicks>,
    /// Mélange d'images (0.6.5) : horodatage de l'image suivante déjà envoyée.
    uploaded_next: Option<Flicks>,
}

impl ClipSource {
    fn open(
        path: &Path,
        is_still: bool,
        keep_10bit: bool,
        reversed: bool,
        gpu_frames: bool,
    ) -> Result<ClipSource, String> {
        if is_still {
            return Ok(ClipSource {
                decoder: None,
                current: None,
                upcoming: None,
                ended: false,
                still: Some(decode_still_rgba(path).map_err(|e| e.to_string())?),
                reversed: false,
                chunk: Vec::new(),
                uploaded: None,
                uploaded_next: None,
            });
        }
        let mut decoder = VideoDecoder::open(
            path,
            DecoderOptions {
                hardware: true,
                keep_10bit,
            },
        )
        .map_err(|e| e.to_string())?;
        // Zéro-copie (0.3, macOS) : l'image reste dans son CVPixelBuffer jusqu'au compositing.
        // Pas en lecture inverse : le morceau de 0,4 s garderait des dizaines de tampons du décodeur.
        decoder.set_gpu_frames(gpu_frames && !reversed);
        Ok(ClipSource {
            decoder: Some(decoder),
            current: None,
            upcoming: None,
            ended: false,
            still: None,
            reversed,
            chunk: Vec::new(),
            uploaded: None,
            uploaded_next: None,
        })
    }

    fn frame_at(&mut self, time: Flicks) -> Result<Option<&VideoFrame>, String> {
        let Some(decoder) = self.decoder.as_mut() else {
            return Ok(None);
        };
        // Un petit écart d'arrondi (cadences différentes) ne doit pas faire sauter une image.
        // Même tolérance que le lecteur (`video_pool::FRAME_TOLERANCE`) : mêmes images.
        let tolerance = FRAME_TOLERANCE;
        if self.reversed {
            // Le morceau en mémoire couvre-t-il cet instant ? Sinon on décode celui qui finit à
            // `time` (0,4 s de média).
            let covered = self
                .chunk
                .first()
                .is_some_and(|f| f.pts <= time + tolerance)
                && self.chunk.last().is_some_and(|f| f.pts + tolerance >= time);
            if !covered {
                let from = (time - REVERSE_CHUNK).max(Flicks::ZERO);
                let to = time + tolerance + Flicks(1);
                self.chunk =
                    decode_chunk(decoder, from, to, &|| false).map_err(|e| e.to_string())?;
            }
            return Ok(self.chunk.iter().rev().find(|f| f.pts <= time + tolerance));
        }
        let backwards = self
            .current
            .as_ref()
            .is_some_and(|f| time + tolerance < f.pts);
        if self.current.is_none() || backwards {
            self.current = decoder.seek(time).map_err(|e| e.to_string())?;
            self.upcoming = None;
            self.ended = false;
        }
        loop {
            if self.upcoming.is_none() && !self.ended {
                self.upcoming = decoder.next_frame().map_err(|e| e.to_string())?;
                self.ended = self.upcoming.is_none();
            }
            match &self.upcoming {
                Some(next) if next.pts <= time + tolerance => self.current = self.upcoming.take(),
                _ => break,
            }
        }
        Ok(self.current.as_ref())
    }

    /// Mélange d'images (0.6.5) : l'image qui suit `current`, déjà lue par `frame_at` (vers
    /// l'avant seulement, comme au lecteur).
    fn next_frame(&self) -> Option<&VideoFrame> {
        if self.reversed {
            return None;
        }
        self.upcoming.as_ref()
    }
}

/// Rendu d'une image de l'export depuis les ORIGINAUX : décodeurs séquentiels par clip
/// dessins (texte) par `graphics_layers`, calques
/// par `layer_draw` (le même calcul que le viewer). Partagé avec les tests « export = preview ».
pub(crate) struct ExportFrames {
    sources: HashMap<String, ClipSource>,
    graphics: GraphicLayers,
    keep_10bit: bool,
    /// Zéro-copie (macOS) : les images VideoToolbox sont lues par le GPU de l'export sans
    /// passer par le CPU.
    zero_copy: bool,
}

/// Envoie une image décodée au compositing. Une image restée sur le GPU (zéro-copie) est
/// importée comme texture Metal ; si le compositing la refuse, elle est copiée sur le CPU
/// et passe par `upload_yuv` (mêmes pixels, testé).
fn upload_video_frame(
    compositor: &mut editor_render::Compositor,
    key: &str,
    frame: &VideoFrame,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if let Some(editor_media::GpuSurface::VideoToolbox(mac)) = &frame.surface {
        let color = yuv_color(&frame.color);
        let ten_bit = frame.layout == PixelLayout::P010;
        if compositor.upload_pixel_buffer(
            key,
            mac.pixel_buffer(),
            ten_bit,
            color,
            frame.rotation_degrees,
        ) {
            return Ok(());
        }
        let cpu = frame.clone().into_cpu().map_err(|e| e.to_string())?;
        return upload_video_frame(compositor, key, &cpu);
    }
    let yuv = YuvFrame {
        width: frame.width,
        height: frame.height,
        ten_bit: frame.layout == PixelLayout::P010,
        y: &frame.y,
        uv: &frame.uv,
    };
    compositor.upload_yuv(key, &yuv, yuv_color(&frame.color), frame.rotation_degrees);
    Ok(())
}

impl ExportFrames {
    pub(crate) fn new(keep_10bit: bool) -> ExportFrames {
        ExportFrames {
            sources: HashMap::new(),
            graphics: GraphicLayers::new(),
            keep_10bit,
            zero_copy: crate::video_pool::zero_copy_enabled(),
        }
    }

    /// Force ou coupe le zéro-copie (comparaison des deux chemins, mesures).
    #[cfg(test)]
    pub(crate) fn with_zero_copy(mut self, zero_copy: bool) -> ExportFrames {
        self.zero_copy = zero_copy;
        self
    }

    /// Envoie au compositing de `renderer` les images des calques à `time` et renvoie les
    /// calques à dessiner (du dessous vers le dessus).
    pub(crate) fn draws(
        &mut self,
        timeline: &Timeline,
        time: Flicks,
        renderer: &mut OffscreenRenderer,
    ) -> Result<Vec<LayerDraw>, String> {
        self.draws_with_media_at(timeline, time, time, renderer)
    }

    /// Comme `draws`, mais les images des médias sont celles de `media_at` : placement, effets et
    /// keyframes suivent `time`, l'image vidéo reste (boucles des vignettes Effets : le zoom bouge
    /// sur une image fixe, sans décoder une image de plus).
    pub(crate) fn draws_with_media_at(
        &mut self,
        timeline: &Timeline,
        time: Flicks,
        media_at: Flicks,
        renderer: &mut OffscreenRenderer,
    ) -> Result<Vec<LayerDraw>, String> {
        let sequence = &timeline.sequence;
        // Autolayout (0.6-G) : mêmes mesures que le lecteur (`GraphicLayers::measure`).
        let mut layers =
            video_layers_measured(sequence, time, &mut self.graphics.measure(timeline));
        if media_at != time {
            let held =
                video_layers_measured(sequence, media_at, &mut self.graphics.measure(timeline));
            for layer in &mut layers {
                let held_time =
                    held.iter()
                        .find(|h| h.clip == layer.clip)
                        .and_then(|h| match h.content {
                            LayerContent::Media { source_time, .. } => Some(source_time),
                            _ => None,
                        });
                if let (LayerContent::Media { source_time, .. }, Some(held_time)) =
                    (&mut layer.content, held_time)
                {
                    *source_time = held_time;
                }
            }
        }
        // Libère les décodeurs des clips qui ne sont plus à l'image.
        self.sources
            .retain(|key, _| layers.iter().any(|l| &l.clip.0 == key));
        self.graphics
            .retain(|key| layers.iter().any(|l| l.clip.0 == key));
        let mut draws = Vec::new();
        for layer in &layers {
            if layer.is_adjustment() {
                draws.push(adjustment_draw(layer));
                continue;
            }
            // Texte : le même code que le viewer (`graphics_layers`).
            if GraphicLayers::handles(layer, timeline) {
                let mut sink = CompositorUpload(renderer.compositor());
                if let Some(size) = self.graphics.prepare(layer, timeline, &mut sink) {
                    draws.push(layer_draw(layer, size));
                }
                continue;
            }
            let Some(media) = layer.media() else {
                continue;
            };
            let Some(source) = timeline.source(media) else {
                continue;
            };
            let LayerContent::Media { source_time, .. } = &layer.content else {
                continue;
            };
            let key = layer.clip.0.clone();
            if !self.sources.contains_key(&key) {
                let is_still = timeline.is_still(media);
                let reversed = sequence
                    .tracks
                    .iter()
                    .flat_map(|t| t.clips.iter())
                    .any(|c| c.id == layer.clip && c.props.reversed);
                self.sources.insert(
                    key.clone(),
                    ClipSource::open(
                        &source.path,
                        is_still,
                        self.keep_10bit,
                        reversed,
                        self.zero_copy,
                    )?,
                );
            }
            let Some(clip) = self.sources.get_mut(&key) else {
                continue;
            };
            let compositor = renderer.compositor();
            if let Some(image) = &clip.still {
                if !compositor.has_layer(&key) {
                    compositor.upload_rgba(&key, image.width, image.height, &image.data);
                }
            } else {
                // Lu avant `frame_at`, qui emprunte `clip` tant que l'image sert.
                let uploaded = clip.uploaded;
                let mut sent = None;
                if let Some(frame) = clip.frame_at(*source_time)? {
                    if uploaded != Some(frame.pts) || !compositor.has_layer(&key) {
                        upload_video_frame(compositor, &key, frame)?;
                    }
                    sent = Some(frame.pts);
                }
                clip.uploaded = sent.or(uploaded);
            }
            // Mélange d'images (0.6.5) : l'image suivante, déjà décodée par `frame_at`, et son
            // poids, par le même calcul que le lecteur.
            let mut blend = None;
            let next_key = editor_render::next_layer_key(&key);
            let pair = clip.uploaded.zip(clip.next_frame());
            if let Some((shown, next)) = pair
                && let Some(weight) = retime_blend(layer, shown, next.pts)
            {
                if clip.uploaded_next != Some(next.pts) || !compositor.has_layer(&next_key) {
                    upload_video_frame(compositor, &next_key, next)?;
                }
                clip.uploaded_next = Some(next.pts);
                blend = Some(weight);
            }
            let size = LayerSize::Source(source.info.width, source.info.height);
            draws.push(LayerDraw {
                blend,
                ..layer_draw(layer, size)
            });
        }
        // Masques (0.6) : le même code que le lecteur.
        let canvas = (sequence.width, sequence.height);
        self.graphics.prepare_masks(
            &layers,
            &mut draws,
            canvas,
            &mut CompositorUpload(renderer.compositor()),
        );
        renderer
            .compositor()
            .retain_layers(|key| layers.iter().any(|l| l.clip.0 == key));
        Ok(draws)
    }
}

/// Le pipeline complet. `report` reçoit l'avancement ; renvoie une erreur lisible (ou
/// « cancelled »). Sans dépendance à Tauri : testé directement (voir les tests).
pub fn run(
    timeline: &Timeline,
    settings: &ExportSettings,
    resolved: &Resolved,
    (start, end): (Flicks, Flicks),
    path: &Path,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(ExportStatus),
) -> Result<(), String> {
    let cancelled = || cancel.load(Ordering::SeqCst);
    let timeline = Arc::new(timeline.clone());
    let audio = &settings.audio;
    let total_samples =
        ((end - start).as_seconds_f64() * f64::from(audio.sample_rate)).round() as u64;

    // 1. Mesure de loudness (première passe), si la normalisation est demandée.
    let mut master_gain = 1.0f32;
    if let Some(target) = audio.loudness {
        let mut mix = SequenceMix::new(audio.sample_rate, audio.channels);
        mix.set_timeline(Arc::clone(&timeline));
        mix.seek(start);
        let mut meter =
            LoudnessMeter::new(audio.sample_rate, audio.channels).map_err(|e| e.to_string())?;
        let mut done = 0u64;
        let mut last_emit = Instant::now();
        while done < total_samples {
            if cancelled() {
                return Err("cancelled".into());
            }
            let block = mix.next_block();
            let frames = (BLOCK_FRAMES as u64).min(total_samples - done) as usize;
            meter
                .add(&block[..frames * usize::from(audio.channels)])
                .map_err(|e| e.to_string())?;
            done += frames as u64;
            if last_emit.elapsed().as_millis() > 200 {
                report(ExportStatus::Measuring {
                    progress: done as f32 / total_samples.max(1) as f32,
                });
                last_emit = Instant::now();
            }
        }
        let measured = meter.result();
        if let Some(db) = normalization_gain_db(
            &measured,
            f64::from(target.target_lufs),
            f64::from(target.true_peak_dbtp),
        ) {
            master_gain = 10f32.powf(db as f32 / 20.0);
            tracing::info!(?measured, gain_db = db, "normalisation de loudness");
        }
    }

    // 2. Encodeurs et rendu.
    let video_settings = settings
        .video
        .as_ref()
        .filter(|_| settings.container.has_video());
    let video_config = match video_settings {
        Some(v) => Some(VideoEncodeConfig {
            encoder: resolved.encoder.clone().ok_or("no encoder")?,
            width: resolved.width,
            height: resolved.height,
            fps: resolved.fps,
            ten_bit: v.ten_bit || v.codec == editor_media::VideoCodec::Prores,
            rate_control: v.rate_control,
            bitrate: u64::from(resolved.video_kbps) * 1000,
            max_bitrate: v.max_bitrate_kbps.map(|k| u64::from(k) * 1000),
            quality: v.quality,
            gop: (v.keyframe_seconds * resolved.fps.num as f32 / resolved.fps.den as f32)
                .round()
                .max(1.0) as u32,
            b_frames: v.b_frames,
            profile: v.profile.clone(),
        }),
        None => None,
    };
    let audio_config = AudioEncodeConfig {
        codec: audio.codec,
        sample_rate: audio.sample_rate,
        channels: audio.channels,
        bitrate: u64::from(audio.bitrate_kbps) * 1000,
    };

    // Rendu 16 bits seulement pour une sortie 10 bits (sinon 8 bits suffit, plus rapide).
    let sixteen_bit = video_config.as_ref().is_some_and(|v| v.ten_bit);
    // Conversion de couleurs, encodage et mux dans un autre thread : pendant qu'une image
    // s'encode, la suivante est décodée et rendue (environ deux fois plus rapide).
    let mut muxer = MuxWorker::start(
        path.to_owned(),
        settings.container,
        video_config.clone(),
        Some(audio_config),
        sixteen_bit,
    )?;
    let mut renderer = match &video_config {
        Some(v) => Some(
            OffscreenRenderer::new(v.width, v.height, sixteen_bit).map_err(|e| e.to_string())?,
        ),
        None => None,
    };
    let keep_10bit = renderer
        .as_mut()
        .is_some_and(|r| r.compositor().supports_10bit());

    let mut mix = SequenceMix::new(audio.sample_rate, audio.channels);
    mix.set_timeline(Arc::clone(&timeline));
    mix.seek(start);
    mix.set_master_gain(master_gain);
    let mut sound = AudioWriter {
        mix,
        channels: usize::from(audio.channels),
        written: 0,
        total: total_samples,
    };

    let fps = resolved.fps;
    let sequence = &timeline.sequence;
    let frame_count = if video_config.is_some() {
        ((end - start).as_seconds_f64() * f64::from(fps.num) / f64::from(fps.den)).round() as i64
    } else {
        0
    };
    let scale_mode = match video_settings.map(|v| v.scale_mode) {
        Some(ScaleMode::Fit) => editor_render::ScaleMode::Fit,
        Some(ScaleMode::Stretch) => editor_render::ScaleMode::Stretch,
        _ => editor_render::ScaleMode::Fill,
    };
    let frame_scale = output_frame_scale(
        (sequence.width, sequence.height),
        (resolved.width, resolved.height),
        scale_mode,
    );
    // Compositions HyperFrames (0.9) : rendues avant la première image.
    if video_config.is_some() {
        crate::compositions::ensure_all(&timeline, &cancelled, &mut |progress| {
            report(ExportStatus::Preparing { progress });
        })?;
    }
    let mut frames = ExportFrames::new(keep_10bit);
    let started = Instant::now();
    let mut last_emit = Instant::now();

    for index in 0..frame_count {
        if cancelled() {
            return Err("cancelled".into());
        }
        let time = start + Flicks::from_frame(index, fps);
        if let Some(renderer) = renderer.as_mut() {
            let draws = frames.draws(&timeline, time, renderer)?;
            let pixels = renderer
                .render((sequence.width, sequence.height), frame_scale, &draws)
                .map_err(|e| e.to_string())?;
            muxer.write_video(pixels.to_vec())?;
        }
        // Le son jusqu'à la fin de cette image : les deux flux avancent ensemble.
        let until = (((index + 1) as f64) * f64::from(fps.den) / f64::from(fps.num)
            * f64::from(audio.sample_rate))
        .round() as u64;
        sound.write_until(&mut muxer, until)?;

        if last_emit.elapsed().as_millis() > 200 {
            let progress = (index + 1) as f32 / frame_count as f32;
            let elapsed = started.elapsed().as_secs_f64();
            let rate = (index + 1) as f64 / elapsed.max(1e-3);
            report(ExportStatus::Encoding {
                progress,
                eta_seconds: Some((frame_count - index - 1) as f64 / rate.max(1e-3)),
                fps: rate,
            });
            last_emit = Instant::now();
        }
    }

    // Audio seul (ou reste du son après la dernière image).
    let mut last_emit = Instant::now();
    while sound.written < sound.total {
        if cancelled() {
            return Err("cancelled".into());
        }
        let next = sound.written + u64::from(audio.sample_rate);
        sound.write_until(&mut muxer, next)?;
        if last_emit.elapsed().as_millis() > 200 {
            report(ExportStatus::Encoding {
                progress: sound.written as f32 / sound.total.max(1) as f32,
                eta_seconds: None,
                fps: 0.0,
            });
            last_emit = Instant::now();
        }
    }
    muxer.finish()
}

/// Le rendu hors écran comme destination des calques dessinés (V3).
struct CompositorUpload<'a>(&'a mut editor_render::Compositor);

impl Upload for CompositorUpload<'_> {
    fn premultiplied(&mut self, key: &str, width: u32, height: u32, pixels: &[u8]) {
        self.0.upload_rgba_premultiplied(key, width, height, pixels);
    }

    fn has(&self, key: &str) -> bool {
        self.0.has_layer(key)
    }
    fn mask(&mut self, key: &str, width: u32, height: u32, alpha: &[u8]) {
        self.0.upload_mask(key, width, height, alpha);
    }
    fn has_mask(&self, key: &str) -> bool {
        self.0.has_mask(key)
    }
}

enum MuxJob {
    Video(Vec<u8>),
    Audio(Vec<f32>),
}

/// Le `Muxer` dans son propre thread. File courte (3 images) : la mémoire reste bornée et le
/// rendu ne prend jamais beaucoup d'avance sur l'encodeur.
pub(crate) struct MuxWorker {
    tx: Option<std::sync::mpsc::SyncSender<MuxJob>>,
    handle: Option<std::thread::JoinHandle<Result<(), String>>>,
}

impl MuxWorker {
    /// Le `Muxer` est créé DANS le thread : il garde des pointeurs FFmpeg qui ne peuvent pas
    /// changer de thread. L'erreur d'ouverture éventuelle est renvoyée ici.
    pub(crate) fn start(
        path: PathBuf,
        container: editor_media::Container,
        video: Option<VideoEncodeConfig>,
        audio: Option<AudioEncodeConfig>,
        sixteen_bit: bool,
    ) -> Result<MuxWorker, String> {
        let (tx, rx) = std::sync::mpsc::sync_channel::<MuxJob>(3);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
        let handle = std::thread::Builder::new()
            .name("export-mux".into())
            .spawn(move || {
                let mut muxer =
                    match Muxer::create(&path, container, video.as_ref(), audio.as_ref()) {
                        Ok(m) => {
                            let _ = ready_tx.send(Ok(()));
                            m
                        }
                        Err(e) => {
                            let _ = ready_tx.send(Err(e.to_string()));
                            return Err(e.to_string());
                        }
                    };
                // `for job in rx` s'arrête quand l'émetteur est fermé (fin de l'export).
                for job in rx {
                    match job {
                        MuxJob::Video(pixels) => muxer.write_video(&pixels, sixteen_bit),
                        MuxJob::Audio(samples) => muxer.write_audio(&samples),
                    }
                    .map_err(|e| e.to_string())?;
                }
                muxer.finish().map_err(|e| e.to_string())
            })
            .map_err(|e| e.to_string())?;
        ready_rx
            .recv()
            .map_err(|_| "encoder thread stopped".to_owned())??;
        Ok(MuxWorker {
            tx: Some(tx),
            handle: Some(handle),
        })
    }

    fn send(&mut self, job: MuxJob) -> Result<(), String> {
        let sent = self.tx.as_ref().is_some_and(|tx| tx.send(job).is_ok());
        if sent {
            Ok(())
        } else {
            // Le thread s'est arrêté sur une erreur : on la récupère.
            Err(self
                .join()
                .err()
                .unwrap_or_else(|| "encoder stopped".into()))
        }
    }

    pub(crate) fn write_video(&mut self, pixels: Vec<u8>) -> Result<(), String> {
        self.send(MuxJob::Video(pixels))
    }

    fn write_audio(&mut self, samples: Vec<f32>) -> Result<(), String> {
        self.send(MuxJob::Audio(samples))
    }

    fn join(&mut self) -> Result<(), String> {
        self.tx = None;
        match self.handle.take() {
            Some(handle) => handle
                .join()
                .map_err(|_| "encoder thread panicked".to_owned())?,
            None => Err("encoder thread could not start".into()),
        }
    }

    /// Termine le fichier (encodeurs vidés, index écrit) et renvoie l'erreur éventuelle.
    pub(crate) fn finish(mut self) -> Result<(), String> {
        self.join()
    }
}

/// Le son de l'export, écrit au fil des images pour que les deux flux avancent ensemble.
struct AudioWriter {
    mix: SequenceMix,
    channels: usize,
    /// Échantillons (par canal) déjà écrits, et à écrire en tout : durée exacte de la plage.
    written: u64,
    total: u64,
}

impl AudioWriter {
    fn write_until(&mut self, muxer: &mut MuxWorker, until: u64) -> Result<(), String> {
        let until = until.min(self.total);
        while self.written < until {
            let block = self.mix.next_block();
            // Le dernier bloc est coupé : la durée du son est celle de la plage, à l'échantillon.
            let frames = (BLOCK_FRAMES as u64).min(self.total - self.written) as usize;
            muxer.write_audio(block[..frames * self.channels].to_vec())?;
            self.written += frames as u64;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::civil_from_days;

    #[test]
    fn days_since_1970_become_a_calendar_date() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_775), (2026, 11, 18));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }
}

#[cfg(test)]
mod freeze_tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use crate::import::import_and_append;
    use editor_core::command::RenameSequence;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::model::{MediaInfo, MediaKind};
    use editor_core::{Command, Editor, Origin, Rational, Transaction};

    fn audio_settings() -> ExportSettings {
        builtin_presets()
            .into_iter()
            .find(|p| p.id == "builtin:audio")
            .unwrap()
            .settings
    }

    fn clip(seconds: i64) -> MediaInfo {
        MediaInfo {
            kind: MediaKind::Video,
            duration: Flicks::from_seconds(seconds),
            width: 1920,
            height: 1080,
            fps: Rational::new_unchecked(30, 1),
            audio_streams: 1,
        }
    }

    /// Un projet de 5 s avec deux sous-titres (1 s à 2 s, 3 s à 4 s) sur une piste de sous-titres.
    fn project_with_subtitles() -> Project {
        use editor_core::captions::CaptionSource;
        use editor_core::command::{AddCaptions, CaptionItem};
        use editor_core::ids::TrackId;
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let add = import_and_append(editor.project(), "/a.mp4", "fa", clip(5));
        editor.dispatch(&add).unwrap();
        let item = |text: &str, at: i64| CaptionItem {
            text: text.into(),
            at: Flicks::from_seconds(at),
            duration: Flicks::from_seconds(1),
            caption: CaptionSource {
                media: None,
                source_start: Flicks::ZERO,
                source_end: Flicks::from_seconds(1),
                words: editor_core::captions::even_words(1, Flicks::from_seconds(1)),
                highlight: None,
            },
        };
        let captions = Transaction {
            label: "sous-titres".into(),
            origin: Origin::User,
            commands: vec![Command::AddCaptions(AddCaptions {
                track: TrackId::new("sub"),
                name: None,
                id_prefix: "c".into(),
                items: vec![item("un", 1), item("deux", 3)],
                style: None,
                position: None,
            })],
        };
        editor.dispatch(&captions).unwrap();
        editor.project().clone()
    }

    #[test]
    fn des_sous_titres_incrustes_restent_dans_l_image_et_sans_fichier() {
        let project = project_with_subtitles();
        let frozen = freeze(&project, &audio_settings(), None, &[]).unwrap();
        assert!(frozen.subtitles.is_none());
        assert!(
            frozen
                .timeline
                .sequence
                .tracks
                .iter()
                .any(captions::is_captions_track)
        );
    }

    #[test]
    fn un_fichier_srt_retire_la_piste_de_l_image_et_ecrit_les_entrees() {
        let project = project_with_subtitles();
        let mut settings = audio_settings();
        settings.subtitles = SubtitleMode::Srt;
        let frozen = freeze(&project, &settings, None, &[]).unwrap();
        assert!(
            !frozen
                .timeline
                .sequence
                .tracks
                .iter()
                .any(captions::is_captions_track)
        );
        let file = frozen.subtitles.unwrap();
        assert_eq!(file.format, subtitles::Format::Srt);
        assert!(file.text.contains("00:00:01,000 --> 00:00:02,000\nun\n"));
        assert!(
            file.text
                .contains("2\n00:00:03,000 --> 00:00:04,000\ndeux\n")
        );
    }

    #[test]
    fn le_fichier_vtt_d_une_plage_est_ramene_a_zero() {
        let project = project_with_subtitles();
        let mut settings = audio_settings();
        settings.subtitles = SubtitleMode::Vtt;
        let range = ExportRange {
            start: Flicks::from_seconds(2),
            end: Flicks::from_seconds(5),
        };
        let file = freeze(&project, &settings, Some(range), &[])
            .unwrap()
            .subtitles
            .unwrap();
        assert!(
            file.text
                .starts_with("WEBVTT\n\n00:00:01.000 --> 00:00:02.000\ndeux\n")
        );
        assert!(!file.text.contains("un\n"));
    }

    #[test]
    fn sans_sous_titres_dans_l_export_ni_image_ni_fichier() {
        let project = project_with_subtitles();
        let mut settings = audio_settings();
        settings.subtitles = SubtitleMode::None;
        let frozen = freeze(&project, &settings, None, &[]).unwrap();
        assert!(frozen.subtitles.is_none());
        assert!(
            !frozen
                .timeline
                .sequence
                .tracks
                .iter()
                .any(captions::is_captions_track)
        );
    }

    #[test]
    fn un_export_fige_ne_suit_pas_les_modifications_du_projet() {
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let add = import_and_append(editor.project(), "/a.mp4", "fa", clip(3));
        editor.dispatch(&add).unwrap();
        let frozen = freeze(editor.project(), &audio_settings(), None, &[]).unwrap();
        assert_eq!(frozen.range.1, Flicks::from_seconds(3));

        // Le montage continue : un deuxième plan et un nouveau nom de séquence.
        let more = import_and_append(editor.project(), "/b.mp4", "fb", clip(4));
        editor.dispatch(&more).unwrap();
        let rename = Transaction {
            label: "renommer".into(),
            origin: Origin::User,
            commands: vec![Command::RenameSequence(RenameSequence {
                sequence: SequenceId::new("s"),
                name: "Autre nom".into(),
            })],
        };
        editor.dispatch(&rename).unwrap();

        assert_eq!(
            editor.project().active().unwrap().duration(),
            Flicks::from_seconds(7)
        );
        assert_eq!(frozen.timeline.sequence.duration(), Flicks::from_seconds(3));
        assert_ne!(frozen.timeline.sequence.name, "Autre nom");
        assert_eq!(frozen.range.1, Flicks::from_seconds(3));
    }

    #[test]
    fn un_export_youtube_fige_avec_openh264_seul_encode_les_reglages_adaptes() {
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let add = import_and_append(editor.project(), "/a.mp4", "fa", clip(3));
        editor.dispatch(&add).unwrap();
        let youtube = builtin_presets()
            .into_iter()
            .find(|p| p.id == "builtin:youtube-1080p")
            .unwrap()
            .settings;
        let openh264: Vec<EncoderInfo> = editor_media::known_encoders()
            .into_iter()
            .filter(|e| e.name == "libopenh264")
            .collect();
        let frozen = freeze(editor.project(), &youtube, None, &openh264).unwrap();
        let video = frozen.settings.video.unwrap();
        assert_eq!(video.b_frames, 0);
        assert_eq!(video.rate_control, editor_media::RateControl::Cbr);
        assert_eq!(frozen.resolved.encoder.as_deref(), Some("libopenh264"));
        assert_eq!(
            frozen.resolved.adapted,
            vec!["video.b_frames", "video.rate_control"]
        );
    }

    #[test]
    fn une_sequence_vide_ne_peut_pas_etre_figee() {
        let project = Project::new(ProjectId::new("p"), SequenceId::new("s"));
        let result = freeze(&project, &audio_settings(), None, &[]);
        assert_eq!(result.err().as_deref(), Some("empty range"));
    }
}
/// Export de bout en bout sur un vrai fichier de `bench/media` (générés par `just media`) :
/// durée exacte, pas d'image noire au début ni à la fin, son de la même durée que l'image,
/// loudness normalisée. Ignoré si le fichier de test manque.
#[cfg(test)]
mod end_to_end {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use crate::export_settings::builtin_presets;
    use editor_core::Editor;
    use editor_core::command::{AddClip, ImportMedia, ImportedAsset, SetMediaInfo};
    use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId};
    use editor_core::model::Project;
    use editor_core::{Command, Origin, Transaction};
    use editor_media::{AudioDecoder, VideoDecoder};

    fn media(name: &str) -> Option<PathBuf> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../bench/media")
            .join(name);
        path.exists().then_some(path)
    }

    /// Projet : `seconds` secondes du fichier, posées à 0.
    fn timeline_with(path: &Path, seconds: i64) -> Timeline {
        timeline_from(path, Flicks::ZERO, seconds)
    }

    /// Projet : `seconds` secondes du fichier à partir de `source_in`, posées à 0.
    fn timeline_from(path: &Path, source_in: Flicks, seconds: i64) -> Timeline {
        let info = editor_media::probe(path).unwrap().to_media_info();
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let tx = Transaction {
            label: "test".into(),
            origin: Origin::User,
            commands: vec![
                Command::ImportMedia(ImportMedia {
                    assets: vec![ImportedAsset {
                        id: MediaId::new("m"),
                        path: path.display().to_string(),
                        fingerprint: "fp".into(),
                    }],
                }),
                Command::SetMediaInfo(SetMediaInfo {
                    media: MediaId::new("m"),
                    info,
                }),
                Command::AddClip(AddClip {
                    id: ClipId::new("c"),
                    media: MediaId::new("m"),
                    track: TrackId::new("s.v1"),
                    at: Flicks::ZERO,
                    source_in: Some(source_in),
                    duration: Some(Flicks::from_seconds(seconds)),
                    mode: None,
                }),
            ],
        };
        editor.dispatch(&tx).unwrap();
        Timeline::from_project(editor.project(), &HashMap::new()).unwrap()
    }

    /// Luminance moyenne (0-255) d'une image NV12.
    fn mean_luma(frame: &VideoFrame) -> f64 {
        frame.y.iter().map(|&v| f64::from(v)).sum::<f64>() / frame.y.len().max(1) as f64
    }

    #[test]
    fn a_youtube_export_has_the_exact_length_no_black_frames_and_normalized_sound() {
        // Un test GPU à la fois (voir `GPU_TESTS`).
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(source) = media("test-1080p60-h264.mp4") else {
            eprintln!("bench/media absent : test ignoré (lancer `just media`)");
            return;
        };
        let timeline = timeline_with(&source, 3);
        let settings = builtin_presets()
            .into_iter()
            .find(|p| p.id == "builtin:youtube-1080p")
            .unwrap()
            .settings;
        let encoders = available_video_encoders();
        let duration = timeline.sequence.duration();
        let resolved = export_settings::resolve(
            &settings,
            &timeline.sequence,
            duration.as_seconds_f64(),
            &encoders,
        );
        eprintln!(
            "DBG encoder={:?} rc={:?}",
            resolved.encoder,
            settings.video.as_ref().map(|v| format!("{:?}", v))
        );
        let out = std::env::temp_dir().join("bobine-export-test.mp4");
        let cancel = AtomicBool::new(false);
        run(
            &timeline,
            &settings,
            &resolved,
            (Flicks::ZERO, duration),
            &out,
            &cancel,
            &mut |_| {},
        )
        .unwrap();

        // Image : 3 s à 60 i/s = 180 images, la première et la dernière ne sont pas noires.
        let mut decoder = VideoDecoder::open(
            &out,
            DecoderOptions {
                hardware: false,
                keep_10bit: false,
            },
        )
        .unwrap();
        let mut frames = Vec::new();
        while let Some(frame) = decoder.next_frame().unwrap() {
            frames.push((frame.pts, mean_luma(&frame)));
        }
        assert_eq!(frames.len(), 180);
        assert_eq!((decoder.width(), decoder.height()), (1920, 1080));
        assert!(frames[0].1 > 30.0, "première image noire ({})", frames[0].1);
        assert!(
            frames[179].1 > 30.0,
            "dernière image noire ({})",
            frames[179].1
        );

        // Son : même durée que l'image (à une image près), normalisé vers −14 LUFS.
        let mut audio = AudioDecoder::open(&out, 0, 48_000, 2).unwrap();
        let mut meter = LoudnessMeter::new(48_000, 2).unwrap();
        let mut samples = 0usize;
        while let Some(chunk) = audio.next_chunk().unwrap() {
            samples += chunk.samples.len() / 2;
            meter.add(&chunk.samples).unwrap();
        }
        let audio_seconds = samples as f64 / 48_000.0;
        assert!(
            (audio_seconds - 3.0).abs() < 1.0 / 60.0 + 0.03,
            "son de {audio_seconds} s"
        );
        if let Some(lufs) = meter.result().integrated_lufs {
            assert!(
                (lufs + 14.0).abs() < 1.5
                    || meter.result().true_peak_dbtp.is_some_and(|p| p > -2.0),
                "loudness {lufs} LUFS"
            );
        }
    }

    /// Critère de knowledge/05 : 1 min en 1080p plus vite que le temps réel avec un encodeur
    /// matériel. Long (une minute de vidéo) : lancé à la main, `cargo test -p bobine
    /// --release export_speed -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn export_speed_one_minute_1080p() {
        // Un test GPU à la fois (voir `GPU_TESTS`).
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(source) = media("test-4k30-h264.mp4") else {
            return;
        };
        let timeline = timeline_with(&source, 60);
        let settings = builtin_presets()
            .into_iter()
            .find(|p| p.id == "builtin:youtube-1080p")
            .unwrap()
            .settings;
        let encoders = available_video_encoders();
        let duration = timeline.sequence.duration();
        let resolved = export_settings::resolve(
            &settings,
            &timeline.sequence,
            duration.as_seconds_f64(),
            &encoders,
        );
        let out = std::env::temp_dir().join("bobine-export-speed.mp4");
        let started = Instant::now();
        run(
            &timeline,
            &settings,
            &resolved,
            (Flicks::ZERO, duration),
            &out,
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap();
        let seconds = started.elapsed().as_secs_f64();
        eprintln!(
            "export 60 s 4K → 1080p ({:?}) : {seconds:.1} s, ×{:.2} temps réel",
            resolved.encoder,
            60.0 / seconds
        );
        assert!(
            seconds < 60.0,
            "plus lent que le temps réel : {seconds:.1} s"
        );
    }

    /// Pixels composés par un export à ces instants, avec ou sans zéro-copie.
    fn compose_at(
        timeline: &Timeline,
        zero_copy: bool,
        ten_bit: bool,
        times: &[Flicks],
    ) -> Option<Vec<Vec<u8>>> {
        let size = (timeline.sequence.width, timeline.sequence.height);
        let mut renderer = OffscreenRenderer::new(size.0, size.1, ten_bit).ok()?;
        let keep_10bit = renderer.compositor().supports_10bit();
        let mut frames = ExportFrames::new(keep_10bit).with_zero_copy(zero_copy);
        let mut out = Vec::new();
        for &time in times {
            let draws = frames.draws(timeline, time, &mut renderer).unwrap();
            out.push(renderer.render(size, [1.0, 1.0], &draws).unwrap().to_vec());
        }
        Some(out)
    }

    /// Zéro-copie à l'export (0.3, macOS) : le GPU de l'export lit les `CVPixelBuffer` de
    /// VideoToolbox sans copie CPU et compose EXACTEMENT les mêmes octets que le chemin CPU,
    /// en 8 bits (H.264) comme en 10 bits (HEVC HLG, rendu 16 bits), saut inclus.
    #[test]
    fn export_zero_copy_composes_the_same_bytes_as_the_cpu_path() {
        // Un test GPU à la fois (voir `GPU_TESTS`).
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        if !cfg!(target_os = "macos") {
            return;
        }
        let fps = editor_core::Rational::new_unchecked(30, 1);
        let times = [0, 1, 2, 3, 40].map(|i| Flicks::from_frame(i, fps));
        for (name, ten_bit) in [
            ("test-1080p60-h264.mp4", false),
            ("test-iphone-hevc10-hlg.mov", true),
        ] {
            let Some(source) = media(name) else {
                eprintln!("{name} absent : test ignoré (lancer `just media`)");
                continue;
            };
            let timeline = timeline_with(&source, 3);
            let Some(cpu) = compose_at(&timeline, false, ten_bit, &times) else {
                eprintln!("pas de GPU : test ignoré");
                return;
            };
            let gpu = compose_at(&timeline, true, ten_bit, &times).unwrap();
            for (i, (a, b)) in cpu.iter().zip(&gpu).enumerate() {
                let differing = a.iter().zip(b).filter(|(x, y)| x != y).count();
                assert_eq!(differing, 0, "{name}, image {i} : {differing} octets");
                assert!(a.iter().any(|&v| v > 0), "{name} : image noire");
            }
        }
    }

    /// Étapes d'un export 4K sans l'encodage : décodage + envoi au GPU (`draws`), puis compositing
    /// et relecture (`render`), par image, zéro-copie ou non (`BOBINE_ZERO_COPY=0`) :
    /// `cargo test -p bobine --release export_stages_4k -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn export_stages_4k() {
        // Un test GPU à la fois (voir `GPU_TESTS`).
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let name = std::env::var("BOBINE_BENCH_MEDIA").unwrap_or("test-4k30-h264.mp4".into());
        let Some(source) = media(&name) else {
            return;
        };
        let timeline = timeline_with(&source, 8);
        let (w, h) = (3840, 2160);
        let ten_bit = name.contains("hevc10");
        let mut renderer = OffscreenRenderer::new(w, h, ten_bit).unwrap();
        let keep_10bit = renderer.compositor().supports_10bit();
        let mut frames = ExportFrames::new(keep_10bit);
        let fps = timeline.sequence.fps;
        let scale = output_frame_scale(
            (timeline.sequence.width, timeline.sequence.height),
            (w, h),
            editor_render::ScaleMode::Fill,
        );
        let (mut decode, mut render) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        let count = 150;
        for i in 0..count {
            let time = Flicks::from_frame(i, fps);
            let t = Instant::now();
            let draws = frames.draws(&timeline, time, &mut renderer).unwrap();
            decode += t.elapsed();
            let t = Instant::now();
            let size = (timeline.sequence.width, timeline.sequence.height);
            renderer.render(size, scale, &draws).unwrap();
            render += t.elapsed();
        }
        let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0 / count as f64;
        eprintln!(
            "{name} zéro-copie {} : décodage + envoi {:.1} ms, compositing + relecture {:.1} ms par image",
            crate::video_pool::zero_copy_enabled(),
            ms(decode),
            ms(render)
        );
    }

    /// Vitesse d'un export 4K de source 4K, zéro-copie ou non (`BOBINE_ZERO_COPY=0`) :
    /// `cargo test -p bobine --release export_speed_4k -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn export_speed_4k() {
        // Un test GPU à la fois (voir `GPU_TESTS`).
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let name = std::env::var("BOBINE_BENCH_MEDIA").unwrap_or("test-4k30-h264.mp4".into());
        let Some(source) = media(&name) else {
            return;
        };
        let timeline = timeline_with(&source, 8);
        let mut settings = builtin_presets()
            .into_iter()
            .find(|p| p.id == "builtin:youtube-1080p")
            .unwrap()
            .settings;
        if let Some(video) = settings.video.as_mut() {
            video.width = Some(3840);
            video.height = Some(2160);
        }
        let encoders = available_video_encoders();
        let duration = timeline.sequence.duration();
        let resolved = export_settings::resolve(
            &settings,
            &timeline.sequence,
            duration.as_seconds_f64(),
            &encoders,
        );
        let out = std::env::temp_dir().join("bobine-export-4k.mp4");
        let started = Instant::now();
        run(
            &timeline,
            &settings,
            &resolved,
            (Flicks::ZERO, duration),
            &out,
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap();
        let seconds = started.elapsed().as_secs_f64();
        eprintln!(
            "export 8 s {name} → {}×{} ({:?}), zéro-copie {} : {seconds:.2} s, {:.1} images/s",
            resolved.width,
            resolved.height,
            resolved.encoder,
            crate::video_pool::zero_copy_enabled(),
            8.0 * f64::from(resolved.fps.num) / f64::from(resolved.fps.den) / seconds
        );
    }

    /// Synchro A/V conservée (knowledge/05) : le clip de synchro (flash blanc + bip chaque
    /// seconde), pris à partir de 0,5 s pour ne pas tomber juste sur le début du fichier.
    /// Le premier flash et le premier bip de l'export tombent à moins d'une image l'un de l'autre.
    #[test]
    fn the_flash_and_the_beep_stay_in_sync_after_export() {
        // Un test GPU à la fois (voir `GPU_TESTS`).
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(source) = media("test-sync.mp4") else {
            return;
        };
        let half = Flicks(Flicks::from_seconds(1).0 / 2);
        let timeline = timeline_from(&source, half, 3);
        let settings = builtin_presets()
            .into_iter()
            .find(|p| p.id == "builtin:youtube-1080p")
            .unwrap()
            .settings;
        let encoders = available_video_encoders();
        let duration = timeline.sequence.duration();
        let resolved = export_settings::resolve(
            &settings,
            &timeline.sequence,
            duration.as_seconds_f64(),
            &encoders,
        );
        let out = std::env::temp_dir().join("bobine-export-sync.mp4");
        run(
            &timeline,
            &settings,
            &resolved,
            (Flicks::ZERO, duration),
            &out,
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap();

        let mut decoder = VideoDecoder::open(
            &out,
            DecoderOptions {
                hardware: false,
                keep_10bit: false,
            },
        )
        .unwrap();
        let mut flash = None;
        while let Some(frame) = decoder.next_frame().unwrap() {
            if mean_luma(&frame) > 128.0 {
                flash = Some(frame.pts.as_seconds_f64());
                break;
            }
        }
        let mut audio = AudioDecoder::open(&out, 0, 48_000, 2).unwrap();
        let mut beep = None;
        let mut index = 0usize;
        'outer: while let Some(chunk) = audio.next_chunk().unwrap() {
            for frame in chunk.samples.as_chunks::<2>().0 {
                if frame[0].abs() > 0.05 {
                    beep = Some(index as f64 / 48_000.0);
                    break 'outer;
                }
                index += 1;
            }
        }
        let (flash, beep) = (flash.unwrap(), beep.unwrap());
        // Le flash de 1 s du fichier tombe à 0,5 s dans l'export.
        assert!((flash - 0.5).abs() < 0.04, "flash à {flash} s");
        assert!(
            (flash - beep).abs() < 1.0 / 30.0,
            "flash {flash} s, bip {beep} s"
        );
    }
}

/// V4 : l'export montre exactement ce que montre la lecture pour les fondus, les transitions,
/// la vitesse et le recadrage (GPU réel, comme en V3).
/// Lecture : le pool de décodeurs du viewer (frames horodatées en temps de timeline).
/// Export : les décodeurs séquentiels de l'export (`ExportFrames`). Mêmes calques, même
/// compositing : les pixels doivent être identiques.
#[cfg(test)]
mod v4_render_tests {
    use super::*;
    use crate::video_pool::{ClipFrame, VideoPool};
    use editor_core::Editor;
    use editor_core::command::*;
    use editor_core::crop::CropPatch;
    use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId, TransitionId};
    use editor_core::model::Project;
    use editor_core::transitions::{TransitionDirection, TransitionKind};
    use editor_core::{Command, Origin, Transaction};
    use std::time::Duration;

    fn media(name: &str) -> Option<PathBuf> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../bench/media")
            .join(name);
        path.exists().then_some(path)
    }

    fn seconds(s: f64) -> Flicks {
        Flicks((s * editor_core::time::FLICKS_PER_SECOND as f64).round() as i64)
    }

    /// a (fondu d'entrée) ─ fondu enchaîné ─ b (ralenti, recadré)
    /// ─ balayage ─ c.
    fn timeline(path: &Path) -> Timeline {
        let info = editor_media::probe(path).unwrap().to_media_info();
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let clip = |id: &str, at: f64, from: f64, length: f64| {
            Command::AddClip(AddClip {
                id: ClipId::new(id),
                media: MediaId::new("m"),
                track: TrackId::new("s.v1"),
                at: seconds(at),
                source_in: Some(seconds(from)),
                duration: Some(seconds(length)),
                mode: None,
            })
        };
        let transition = |id: &str, from: &str, kind| {
            Command::AddTransition(AddTransition {
                id: TransitionId::new(id),
                clip: ClipId::new(from),
                kind,
                duration: Some(seconds(0.5)),
                direction: Some(TransitionDirection::Left),
                easing: None,
                with_audio: None,
            })
        };
        let steps = vec![
            vec![
                Command::ImportMedia(ImportMedia {
                    assets: vec![ImportedAsset {
                        id: MediaId::new("m"),
                        path: path.display().to_string(),
                        fingerprint: "fp".into(),
                    }],
                }),
                Command::SetMediaInfo(SetMediaInfo {
                    media: MediaId::new("m"),
                    info,
                }),
                clip("a", 0.0, 1.0, 1.0),
                clip("b", 1.0, 4.0, 1.0),
                Command::SetClipFade(SetClipFade {
                    clips: vec![ClipId::new("a")],
                    fade_in: Some(FadeChange {
                        duration: seconds(0.5),
                        curve: None,
                    }),
                    fade_out: None,
                }),
            ],
            vec![Command::SetClipSpeed(SetClipSpeed {
                clips: vec![ClipId::new("b")],
                rate: 0.5,
                ripple: true,
            })],
            vec![
                Command::SetCrop(SetCrop {
                    clips: vec![ClipId::new("b")],
                    crop: CropPatch {
                        left: Some(0.1),
                        bottom: Some(0.2),
                        radius: Some(0.3),
                        ..Default::default()
                    },
                }),
                Command::SetClipProp(SetClipProp {
                    clip: ClipId::new("b"),
                    prop: editor_core::model::PropPath::Scale,
                    value: editor_core::model::PropValue::Number(0.6),
                }),
                transition("t1", "a", TransitionKind::Crossfade),
            ],
        ];
        for commands in steps {
            editor
                .dispatch(&Transaction {
                    label: "test".into(),
                    origin: Origin::User,
                    commands,
                })
                .unwrap();
        }
        // c juste après b (dont le ralenti a changé la durée), puis un balayage.
        let b_end = editor
            .project()
            .active()
            .and_then(|s| {
                s.tracks[0]
                    .clips
                    .iter()
                    .find(|c| c.id.0 == "b")
                    .map(|c| c.end())
            })
            .unwrap();
        editor
            .dispatch(&Transaction {
                label: "test".into(),
                origin: Origin::User,
                commands: vec![
                    Command::AddClip(AddClip {
                        id: ClipId::new("c"),
                        media: MediaId::new("m"),
                        track: TrackId::new("s.v1"),
                        at: b_end,
                        source_in: Some(seconds(7.0)),
                        duration: Some(seconds(1.0)),
                        mode: None,
                    }),
                    transition("t2", "b", TransitionKind::Wipe),
                ],
            })
            .unwrap();
        Timeline::from_project(editor.project(), &HashMap::new()).unwrap()
    }

    /// Lecture : seek du pool à `time`, attente de la frame exacte de chaque calque, compositing.
    fn playback_frame(
        pool: &mut VideoPool,
        renderer: &mut OffscreenRenderer,
        timeline: &Timeline,
        time: Flicks,
    ) -> Vec<u8> {
        let layers = editor_core::playback::video_layers_at(&timeline.sequence, time);
        pool.seek(timeline, time, true);
        let mut uploaded: Vec<String> = Vec::new();
        let started = Instant::now();
        while uploaded.len() < layers.len() && started.elapsed() < Duration::from_secs(20) {
            for layer in &layers {
                let pulled = pool.pull(&layer.clip, time);
                if let Some(ClipFrame::Video { frame, .. }) = pulled.frame {
                    let yuv = YuvFrame {
                        width: frame.width,
                        height: frame.height,
                        ten_bit: frame.layout == PixelLayout::P010,
                        y: &frame.y,
                        uv: &frame.uv,
                    };
                    renderer.compositor().upload_yuv(
                        &layer.clip.0,
                        &yuv,
                        yuv_color(&frame.color),
                        frame.rotation_degrees,
                    );
                    if !uploaded.contains(&layer.clip.0) {
                        uploaded.push(layer.clip.0.clone());
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(uploaded.len(), layers.len(), "frames manquantes à {time:?}");
        let draws: Vec<LayerDraw> = layers
            .iter()
            .map(|layer| {
                let info = &timeline.source(layer.media().unwrap()).unwrap().info;
                layer_draw(layer, LayerSize::Source(info.width, info.height))
            })
            .collect();
        let size = (timeline.sequence.width, timeline.sequence.height);
        renderer.render(size, [1.0, 1.0], &draws).unwrap().to_vec()
    }

    #[test]
    fn fades_transitions_and_slow_motion_render_the_same_in_playback_and_export() {
        // Un test GPU à la fois (voir `GPU_TESTS`).
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(path) = media("test-1080p60-noaudio.mp4") else {
            eprintln!("bench/media absent (just media) : test ignoré");
            return;
        };
        let Ok(mut played) = OffscreenRenderer::new(480, 270, false) else {
            eprintln!("pas de GPU : test ignoré");
            return;
        };
        let mut exported = OffscreenRenderer::new(480, 270, false).unwrap();
        let timeline = timeline(&path);
        let c = timeline.sequence.tracks[0]
            .clips
            .iter()
            .find(|c| c.id.0 == "c")
            .unwrap()
            .clone();
        let mut pool = VideoPool::new(false, 64 * 1024 * 1024);
        let mut frames = ExportFrames::new(false);
        // Fondu d'entrée, fondu enchaîné (avant et après la coupe), milieu du ralenti,
        // balayage, clip suivant (en ordre croissant, comme un export).
        let times = [
            seconds(0.2),
            seconds(0.9),
            seconds(1.1),
            seconds(2.0),
            c.timeline_start - seconds(0.1),
            c.timeline_start + seconds(0.1),
            c.timeline_start + seconds(0.6),
        ];
        for time in times {
            let layers = editor_core::playback::video_layers_at(&timeline.sequence, time);
            assert!(!layers.is_empty());
            let expected = {
                let draws = frames.draws(&timeline, time, &mut exported).unwrap();
                let size = (timeline.sequence.width, timeline.sequence.height);
                exported.render(size, [1.0, 1.0], &draws).unwrap().to_vec()
            };
            let got = playback_frame(&mut pool, &mut played, &timeline, time);
            assert_eq!(got.len(), expected.len());
            let worst = got
                .iter()
                .zip(&expected)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            assert!(
                worst <= 1,
                "{time:?} : écart de {worst} entre lecture et export"
            );
            // Pas une image noire.
            let lit = got.chunks(4).filter(|p| p[0] > 30 || p[1] > 30).count();
            assert!(lit > 1000, "{time:?} : image presque noire ({lit})");
        }
    }

    /// E1 : une rampe (préréglage Impact) puis le même passage lu à l'envers.
    fn ramp_and_reverse(path: &Path) -> Timeline {
        let info = editor_media::probe(path).unwrap().to_media_info();
        let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
        let clip = |id: &str, at: Flicks| {
            Command::AddClip(AddClip {
                id: ClipId::new(id),
                media: MediaId::new("m"),
                track: TrackId::new("s.v1"),
                at,
                source_in: Some(seconds(2.0)),
                duration: Some(seconds(2.0)),
                mode: None,
            })
        };
        let dispatch = |editor: &mut Editor, commands: Vec<Command>| {
            editor
                .dispatch(&Transaction {
                    label: "test".into(),
                    origin: Origin::User,
                    commands,
                })
                .unwrap();
        };
        dispatch(
            &mut editor,
            vec![
                Command::ImportMedia(ImportMedia {
                    assets: vec![ImportedAsset {
                        id: MediaId::new("m"),
                        path: path.display().to_string(),
                        fingerprint: "fp".into(),
                    }],
                }),
                Command::SetMediaInfo(SetMediaInfo {
                    media: MediaId::new("m"),
                    info,
                }),
                clip("ramp", Flicks::ZERO),
                Command::SetSpeedCurve(SetSpeedCurve {
                    clips: vec![ClipId::new("ramp")],
                    preset: Some(editor_core::speed::SpeedPreset::Impact),
                    keyframes: None,
                    sound: None,
                    ripple: true,
                    keep_duration: false,
                }),
            ],
        );
        let end = editor.project().active().unwrap().tracks[0].clips[0].end();
        dispatch(
            &mut editor,
            vec![
                clip("back", end),
                Command::ReverseClip(ReverseClip {
                    clips: vec![ClipId::new("back")],
                    reversed: true,
                }),
            ],
        );
        Timeline::from_project(editor.project(), &HashMap::new()).unwrap()
    }

    #[test]
    fn a_speed_ramp_and_a_reversed_clip_render_the_same_in_playback_and_export() {
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(path) = media("test-1080p60-noaudio.mp4") else {
            eprintln!("bench/media absent (just media) : test ignoré");
            return;
        };
        let Ok(mut played) = OffscreenRenderer::new(480, 270, false) else {
            eprintln!("pas de GPU : test ignoré");
            return;
        };
        let mut exported = OffscreenRenderer::new(480, 270, false).unwrap();
        let timeline = ramp_and_reverse(&path);
        let back = timeline.sequence.tracks[0].clips[1].clone();
        let mut pool = VideoPool::new(false, 64 * 1024 * 1024);
        let mut frames = ExportFrames::new(false);
        // Rampe : rapide, ralenti du milieu, rapide ; puis le clip inversé, dans l'ordre.
        let mut times: Vec<Flicks> = (1..8)
            .map(|i| Flicks(back.timeline_start.0 * i / 8))
            .collect();
        times.extend((1..4).map(|i| back.timeline_start + Flicks(back.duration.0 * i / 4)));
        for time in times {
            let expected = {
                let draws = frames.draws(&timeline, time, &mut exported).unwrap();
                let size = (timeline.sequence.width, timeline.sequence.height);
                exported.render(size, [1.0, 1.0], &draws).unwrap().to_vec()
            };
            let got = playback_frame(&mut pool, &mut played, &timeline, time);
            let worst = got
                .iter()
                .zip(&expected)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            assert!(
                worst <= 1,
                "{time:?} : écart de {worst} entre lecture et export"
            );
        }
    }
}
