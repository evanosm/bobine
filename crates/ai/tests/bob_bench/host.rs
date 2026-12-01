//! Hôte de test du banc : ce que l'app donne à Bob, sans l'app ni le GPU. Transcripts et
//! sommaires lus à côté des médias, signaux et visages mesurés une fois par FFmpeg puis gardés
//! à côté du média (`<média>.signals.json`, `<média>.faces.json`, comme `perception_bench`).
//!
//! Rendu (`look_sequence`, autocritique visuelle, juge) : une APPROXIMATION du compositing de
//! l'export, assez pour juger un cadrage et la place des textes. Les clips vidéo et image sont
//! extraits par FFmpeg (temps du média par `Clip::source_time_at`), ajustés au cadre puis
//! placés par leur échelle et leur position ; les textes sont dessinés par `editor-graphics`
//! (le même moteur que l'app). Non rendus : recadrage, rotation, effets, masques, formes,
//! animations de lettres, mot actif des sous-titres, transitions.

use crate::scenario::{MediaFile, flicks_to_seconds, media_root};
use editor_ai::agent::{AgentHost, UiContext};
use editor_ai::faces::{self, Faces, Scanner};
use editor_ai::llm::ToolImage;
use editor_ai::outline::Outline;
use editor_ai::signals::{self, Signals};
use editor_ai::silences::{self, SilenceParams, SilencePlan, Span};
use editor_ai::transcript::Transcript;
use editor_core::Flicks;
use editor_core::ids::ClipId;
use editor_core::model::{ClipSource, MediaAsset, MediaInfo, MediaKind, Project};
use editor_graphics::{Renderer, TextRequest};
use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};

/// Un média du banc et ce qui en a été tiré (calculé au premier besoin, gardé pour les scénarios suivants).
pub struct BenchMedia {
    pub path: PathBuf,
    pub info: MediaInfo,
    pub transcript: Option<Transcript>,
    pub outline: Option<Outline>,
    signals: OnceCell<Option<Signals>>,
    faces: OnceCell<Option<Faces>>,
}

impl BenchMedia {
    pub fn load(file: &MediaFile, info: MediaInfo) -> Result<BenchMedia, String> {
        let root = media_root();
        let read = |rel: &Option<String>| -> Result<Option<String>, String> {
            match rel {
                Some(rel) => std::fs::read_to_string(root.join(rel))
                    .map(Some)
                    .map_err(|e| format!("{rel}: {e}")),
                None => Ok(None),
            }
        };
        let transcript: Option<Transcript> = read(&file.transcript)?
            .map(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
            .transpose()?;
        // Sommaire gardé seulement s'il est de la version courante, recalé sur le transcript
        // comme dans l'app (`outline::anchor`).
        let outline = read(&file.outline)?
            .and_then(|t| serde_json::from_str::<Outline>(&t).ok())
            .filter(|o| o.version == editor_ai::outline::VERSION)
            .zip(transcript.as_ref())
            .map(|(mut o, t)| {
                editor_ai::outline::anchor(&mut o, t);
                o
            });
        Ok(BenchMedia {
            path: root.join(&file.path),
            info,
            transcript,
            outline,
            signals: OnceCell::new(),
            faces: OnceCell::new(),
        })
    }

    fn signals(&self) -> Option<Signals> {
        self.signals
            .get_or_init(|| signals_of(&self.path, &self.info))
            .clone()
    }

    fn faces(&self) -> Option<Faces> {
        self.faces
            .get_or_init(|| faces_of(&self.path, &self.info))
            .clone()
    }
}

pub struct BenchHost<'a> {
    pub project: Project,
    pub media: &'a BTreeMap<String, BenchMedia>,
    /// `false` : le média n'est pas transcrit (ni transcript ni sommaire pour Bob).
    pub transcribed: bool,
    renderer: RefCell<Renderer>,
}

impl<'a> BenchHost<'a> {
    pub fn new(
        project: Project,
        media: &'a BTreeMap<String, BenchMedia>,
        transcribed: bool,
    ) -> Self {
        BenchHost {
            project,
            media,
            transcribed,
            renderer: RefCell::new(Renderer::new()),
        }
    }

    /// Images composées de la séquence active de `project` à ces instants, en JPEG.
    pub fn render(
        &self,
        project: &Project,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        times
            .iter()
            .map(|t| {
                let (w, h, rgba) = self.compose(project, *t, size)?;
                Ok(ToolImage::jpeg(w, h, &jpeg(w, h, &rgba)?))
            })
            .collect()
    }

    /// Image RGBA (non prémultipliée, opaque) de la séquence active à `t`, le plus grand côté à `size`.
    fn compose(
        &self,
        project: &Project,
        t: Flicks,
        size: u32,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let seq = project.active().ok_or("no active sequence")?;
        let k = f64::from(size) / f64::from(seq.width.max(seq.height).max(1));
        let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(2);
        let (w, h) = (
            even(f64::from(seq.width) * k),
            even(f64::from(seq.height) * k),
        );
        let mut canvas = vec![0u8; (w * h * 4) as usize];
        for px in canvas.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        // `tracks[0]` est en haut de l'image : on peint de la dernière à la première.
        for track in seq.tracks.iter().rev() {
            if track.kind != editor_core::model::TrackKind::Video {
                continue;
            }
            for clip in track.clips.iter() {
                if !clip.enabled || t < clip.timeline_start || t >= clip.end() {
                    continue;
                }
                let local = t - clip.timeline_start;
                let opacity = clip.props.opacity.value_at(local).clamp(0.0, 1.0);
                if opacity < 0.01 {
                    continue;
                }
                let tr = &clip.props.transform;
                let scale = f64::from(tr.scale.value_at(local));
                let sxy = tr.scale_xy.value_at(local);
                let pos = tr.position.value_at(local);
                let cx = f64::from(w) / 2.0 + f64::from(pos.x) * k;
                let cy = f64::from(h) / 2.0 + f64::from(pos.y) * k;
                match &clip.source {
                    ClipSource::Media { id } => {
                        let Some(asset) = project.asset(id) else {
                            continue;
                        };
                        let Some(info) = asset.info.as_ref() else {
                            continue;
                        };
                        if info.kind == MediaKind::Audio || info.width == 0 {
                            continue;
                        }
                        // Média ajusté DANS le cadre à l'échelle 1, puis son échelle.
                        let fit = (f64::from(seq.width) / f64::from(info.width))
                            .min(f64::from(seq.height) / f64::from(info.height));
                        let dw = (f64::from(info.width) * fit * scale * f64::from(sxy.x) * k)
                            .clamp(2.0, f64::from(size) * 4.0);
                        let dh = (f64::from(info.height) * fit * scale * f64::from(sxy.y) * k)
                            .clamp(2.0, f64::from(size) * 4.0);
                        let at = if info.kind == MediaKind::Image {
                            0.0
                        } else {
                            flicks_to_seconds(clip.source_time_at(local))
                        };
                        let (fw, fh) = (even(dw), even(dh));
                        let frame = frame_rgba(Path::new(&asset.path), at, fw, fh)?;
                        let left = (cx - f64::from(fw) / 2.0).round() as i64;
                        let top = (cy - f64::from(fh) / 2.0).round() as i64;
                        blit(&mut canvas, w, h, &frame, fw, fh, left, top, opacity, false);
                    }
                    ClipSource::Text(text) => {
                        let raster = self.renderer.borrow_mut().render_text(&TextRequest {
                            text: &text.text,
                            style: &text.style,
                            looks: &[],
                            scale: (k * scale) as f32,
                            animators: &[],
                            extent: Default::default(),
                            path: None,
                        });
                        let left = (cx - f64::from(raster.width) / 2.0).round() as i64;
                        let top = (cy - f64::from(raster.height) / 2.0).round() as i64;
                        blit(
                            &mut canvas,
                            w,
                            h,
                            &raster.pixels,
                            raster.width,
                            raster.height,
                            left,
                            top,
                            opacity,
                            true,
                        );
                    }
                    // Formes, groupes, caméra, calques d'effets : non rendus (voir l'en-tête).
                    _ => {}
                }
            }
        }
        Ok((w, h, canvas))
    }

    fn media_of(&self, id: &str) -> Option<&BenchMedia> {
        self.media.get(id)
    }
}

/// Mesure d'un texte en pixels de séquence, par le moteur de l'app (pour la zone sûre).
pub fn measure_text(
    renderer: &mut Renderer,
    text: &editor_core::graphics::TextSource,
) -> (f32, f32) {
    renderer
        .render_text(&TextRequest {
            text: &text.text,
            style: &text.style,
            looks: &[],
            scale: 1.0,
            animators: &[],
            extent: Default::default(),
            path: None,
        })
        .size
}

/// Pose `src` (RGBA) sur `dst` à (left, top), dosé par `opacity`. `premultiplied` : alpha déjà
/// multiplié (rendu de `editor-graphics`).
#[allow(clippy::too_many_arguments)] // une fonction de dessin à plat, lue d'un coup
fn blit(
    dst: &mut [u8],
    dw: u32,
    dh: u32,
    src: &[u8],
    sw: u32,
    sh: u32,
    left: i64,
    top: i64,
    opacity: f32,
    premultiplied: bool,
) {
    for y in 0..i64::from(sh) {
        let dy = top + y;
        if dy < 0 || dy >= i64::from(dh) {
            continue;
        }
        for x in 0..i64::from(sw) {
            let dx = left + x;
            if dx < 0 || dx >= i64::from(dw) {
                continue;
            }
            let s = ((y * i64::from(sw) + x) * 4) as usize;
            let d = ((dy * i64::from(dw) + dx) * 4) as usize;
            let a = f32::from(src[s + 3]) / 255.0 * opacity;
            for c in 0..3 {
                let color = f32::from(src[s + c]);
                // Prémultiplié : la couleur porte déjà l'alpha ; on ne dose que par l'opacité.
                let top_color = if premultiplied {
                    color * opacity
                } else {
                    color * a
                };
                let mixed = top_color + f32::from(dst[d + c]) * (1.0 - a);
                dst[d + c] = mixed.clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Une image d'un fichier à `seconds`, en RGBA `w` × `h` (déformée si le rapport diffère : on
/// passe toujours la taille ajustée au rapport du média).
fn frame_rgba(path: &Path, seconds: f64, w: u32, h: u32) -> Result<Vec<u8>, String> {
    let out = Process::new("ffmpeg")
        .args(["-v", "error", "-ss", &format!("{seconds:.3}"), "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", &format!("scale={w}:{h}")])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if out.stdout.len() != (w * h * 4) as usize {
        return Err(format!(
            "ffmpeg {path:?} à {seconds:.1} s : {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

/// JPEG d'une image RGBA (l'app passe par `editor_media::jpeg_from_rgba` : ~30 à 60 Ko à 512 px).
pub fn jpeg(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut child = Process::new("ffmpeg")
        .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(format!("{w}x{h}"))
        .args([
            "-i",
            "-",
            "-frames:v",
            "1",
            "-q:v",
            "4",
            "-f",
            "image2pipe",
            "-vcodec",
            "mjpeg",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    // Écrit l'image dans un fil à part : sinon les deux tuyaux peuvent se bloquer l'un l'autre.
    let mut stdin = child.stdin.take().ok_or("ffmpeg stdin")?;
    let input = rgba.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let mut out = Vec::new();
    child
        .stdout
        .take()
        .ok_or("ffmpeg stdout")?
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    let _ = writer.join();
    child.wait().map_err(|e| e.to_string())?;
    if out.is_empty() {
        return Err("ffmpeg: empty jpeg".into());
    }
    Ok(out)
}

/// Images réduites en niveaux de gris et son 16 kHz mono (comme `perception_bench`), puis
/// signaux gardés à côté du média.
fn signals_of(path: &Path, info: &MediaInfo) -> Option<Signals> {
    if info.kind == MediaKind::Image {
        return None;
    }
    let saved = path.with_extension("signals.json");
    if let Ok(text) = std::fs::read_to_string(&saved)
        && let Ok(s) = serde_json::from_str::<Signals>(&text)
        && s.version == signals::VERSION
    {
        return Some(s);
    }
    println!("_mesure des signaux de {} (une fois)…_", path.display());
    let size = (signals::FRAME_WIDTH * signals::FRAME_HEIGHT) as usize;
    let frames: Vec<Vec<u8>> = if info.kind == MediaKind::Video {
        let video = Process::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-an", "-vf"])
            .arg(format!(
                "fps={},scale={}:{},format=gray",
                signals::FRAME_RATE,
                signals::FRAME_WIDTH,
                signals::FRAME_HEIGHT
            ))
            .args(["-f", "rawvideo", "-"])
            .output()
            .ok()?;
        video
            .stdout
            .chunks_exact(size)
            .map(<[u8]>::to_vec)
            .collect()
    } else {
        Vec::new()
    };
    let audio = Process::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-f", "s16le", "-"])
        .output()
        .ok()?;
    let samples: Vec<f32> = audio
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
        .collect();
    let s = signals::measure(&frames, &samples, 16_000);
    let _ = std::fs::write(&saved, serde_json::to_string(&s).unwrap_or_default());
    Some(s)
}

/// Visages par YuNet (`faces::Scanner`), une image tous les 1/5 s lue par FFmpeg au fil de
/// l'eau (45 min de podcast en BGR tiendraient mal en mémoire). Dans l'app, ce calcul tourne
/// dans un processus enfant ; ici, le banc est déjà un processus de test.
fn faces_of(path: &Path, info: &MediaInfo) -> Option<Faces> {
    if info.kind != MediaKind::Video {
        return None;
    }
    let saved = path.with_extension("faces.json");
    if let Ok(text) = std::fs::read_to_string(&saved)
        && let Ok(f) = serde_json::from_str::<Faces>(&text)
        && f.version == faces::VERSION
    {
        return Some(f);
    }
    println!(
        "_analyse des visages de {} (une fois, quelques minutes)…_",
        path.display()
    );
    let (w, h) = faces::analysis_size(info.width, info.height);
    let mut child = Process::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-an", "-vf"])
        .arg(format!("fps={},scale={w}:{h}", faces::RATE))
        .args(["-pix_fmt", "bgr24", "-f", "rawvideo", "-"])
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let mut scanner = Scanner::new(w, h, 0).ok()?;
    let mut frame = vec![0u8; (w * h * 3) as usize];
    while stdout.read_exact(&mut frame).is_ok() {
        if scanner.push(&frame).is_err() {
            scanner.skip();
        }
    }
    let _ = child.wait();
    let f = scanner.finish();
    let _ = std::fs::write(&saved, serde_json::to_string(&f).unwrap_or_default());
    Some(f)
}

impl AgentHost for BenchHost<'_> {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext {
            language: "fr".into(),
            ..UiContext::default()
        }
    }
    fn transcript(&self, media: &str) -> Option<Transcript> {
        if !self.transcribed {
            return None;
        }
        self.media_of(media)?.transcript.clone()
    }
    /// Silences = trous entre les mots du transcript (l'app les mesure à la VAD) ; sans
    /// transcription, la parole sans les mots (comme la VAD seule : pas d'hésitations).
    fn silences(&self, clips: &[ClipId], params: &SilenceParams) -> Result<SilencePlan, String> {
        let sequence = self.project.active().ok_or("no active sequence")?;
        let spans_for = |clip: &editor_core::model::Clip| -> Vec<Span> {
            let Some(media) = clip.media().and_then(|m| self.media_of(&m.0)) else {
                return vec![];
            };
            let Some(t) = &media.transcript else {
                return vec![];
            };
            let words = t.words();
            let speech = silences::MediaSpeech {
                duration: flicks_to_seconds(media.info.duration),
                speech: words.iter().map(|w| Span::new(w.start, w.end)).collect(),
                words: self.transcribed.then(|| words.clone()),
            };
            silences::spans_to_remove(&speech, params)
        };
        Ok(silences::plan(
            sequence,
            clips,
            &spans_for,
            params.mode,
            "sil-bench",
        ))
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
    fn render_sequence(
        &self,
        project: &Project,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        self.render(project, times, size)
    }
    fn render_media(
        &self,
        media: &MediaAsset,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        let info = media.info.as_ref().ok_or("media not probed")?;
        if info.kind == MediaKind::Audio {
            return Err("audio only".into());
        }
        let k = f64::from(size) / f64::from(info.width.max(info.height).max(1));
        let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(2);
        let (w, h) = (
            even(f64::from(info.width) * k),
            even(f64::from(info.height) * k),
        );
        let times: Vec<Flicks> = if info.kind == MediaKind::Image {
            vec![Flicks::ZERO]
        } else {
            times.to_vec()
        };
        times
            .iter()
            .map(|t| {
                let rgba = frame_rgba(Path::new(&media.path), flicks_to_seconds(*t), w, h)?;
                Ok(ToolImage::jpeg(w, h, &jpeg(w, h, &rgba)?))
            })
            .collect()
    }
    fn outline(&self, media: &str) -> Option<Outline> {
        if !self.transcribed {
            return None;
        }
        self.media_of(media)?.outline.clone()
    }
    fn signals(&self, media: &str) -> Option<Signals> {
        self.media_of(media)?.signals()
    }
    /// Le banc mesure les visages du média ENTIER une fois (cache à côté du média) : la plage
    /// demandée par l'app (0.8.3) n'est pas utile ici, le recadrage lit les instants qu'il veut.
    fn faces(&self, media: &str, _range: (Flicks, Flicks)) -> Result<Faces, String> {
        self.media_of(media)
            .and_then(|m| m.faces())
            .ok_or_else(|| format!("no face analysis for media `{media}`"))
    }
}
