//! Hôte de test du banc : ce que l'app donne à Bob, sans fenêtre. Transcripts et sommaires lus à
//! côté des médias, signaux et visages mesurés une fois par FFmpeg puis gardés à côté du média
//! (`<média>.signals.json`, `<média>.faces.json`, comme `perception_bench`).
//!
//! Rendu (`look_sequence`, `look_media`, autocritique visuelle) : les MÊMES fonctions que l'app
//! (`bobine::bench_render`, chemin de l'export : compositing hors écran d'`editor-render`,
//! médias originaux). Le banc voit donc ce que Bob voit dans l'app.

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
use editor_core::model::{MediaAsset, MediaInfo, MediaKind, Project};
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::io::Read;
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
        // Sommaire absent : fait au premier banc (`make_outlines`), jamais une erreur ici.
        let outline = read(&file.outline)
            .ok()
            .flatten()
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

    pub fn signals(&self) -> Option<Signals> {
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
    /// Modèle vidéo de Bob v2 (Gemini en direct), `None` : mode local seul.
    pub video: Option<&'a crate::judge::Judge>,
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
            video: None,
        }
    }

    fn media_of(&self, id: &str) -> Option<&BenchMedia> {
        self.media.get(id)
    }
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
    if !matches!(info.kind, MediaKind::Video | MediaKind::Image) {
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
        // Une photo : UNE image (le filtre `fps` n'en sort aucune d'une image seule).
        .arg(if info.kind == MediaKind::Image {
            format!("scale={w}:{h}")
        } else {
            format!("fps={},scale={w}:{h}", faces::RATE)
        })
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
        bobine::bench_render::render_sequence(project, times, size)
    }
    fn render_media(
        &self,
        media: &MediaAsset,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        bobine::bench_render::render_media(media, times, size)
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
    /// Médias libres : Openverse et Wikimedia Commons en direct (`stock.rs`), téléchargés dans
    /// `bench/duel/out/found-media` (hors git) par le MÊME code que l'app.
    fn ask_video(
        &self,
        ask: &editor_ai::video::VideoAsk,
    ) -> Result<editor_ai::video::VideoAnswer, String> {
        self.video_ask(ask)
    }
    fn note(&self, media: &str, key: &str) -> Option<String> {
        std::fs::read_to_string(self.note_path(media, key)?).ok()
    }
    fn keep_note(&self, media: &str, key: &str, text: &str) {
        if let Some(path) = self.note_path(media, key) {
            let _ = std::fs::write(path, text);
        }
    }
    fn find_media(
        &self,
        request: &editor_ai::found::FindRequest,
    ) -> Result<Vec<editor_ai::found::FoundMedia>, String> {
        crate::stock::search(request)
    }
    fn found_previews(&self, items: &[editor_ai::found::FoundMedia]) -> Vec<Option<ToolImage>> {
        bobine::found_media::previews_into(&found_dir(), items)
    }
    fn fetch_found(
        &self,
        item: &editor_ai::found::FoundMedia,
    ) -> Result<editor_ai::found::FetchedMedia, String> {
        bobine::found_media::fetch_into(&found_dir(), item)
    }
    fn found_credit(&self, fingerprint: &str) -> Option<editor_ai::found::FoundMedia> {
        editor_ai::found::read_credit(&found_dir(), fingerprint)
    }
}

/// Dossier des médias libres téléchargés par Bob pendant le banc (hors git).
fn found_dir() -> std::path::PathBuf {
    crate::scenario::repo().join("bench/duel/out/found-media")
}

/// Bob v2 dans le banc : le modèle vidéo en direct (`judge::Judge::ask`) et les notes gardées à
/// côté des médias (`<média>.<clé>.json`, hors git).
impl BenchHost<'_> {
    fn video_ask(
        &self,
        ask: &editor_ai::video::VideoAsk,
    ) -> Result<editor_ai::video::VideoAnswer, String> {
        use editor_ai::video::{VideoAnswer, VideoSource};
        let judge = self.video.ok_or(editor_ai::video::UNAVAILABLE)?;
        let dir = crate::scenario::repo().join("bench/duel/out/video");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join(format!("ask-{}.mp4", editor_core::ids::new_id()));
        let seconds = match &ask.source {
            VideoSource::Media { media, from, to } => {
                let m = self
                    .media_of(media)
                    .ok_or_else(|| format!("unknown media `{media}`"))?;
                let (a, b) = (flicks_to_seconds(*from), flicks_to_seconds(*to));
                // Proxy de visionnage : 480 px de haut, son mono, débit bas (comme l'app).
                let status = Process::new("ffmpeg")
                    .args([
                        "-v",
                        "error",
                        "-y",
                        "-ss",
                        &format!("{a:.3}"),
                        "-to",
                        &format!("{b:.3}"),
                        "-i",
                    ])
                    .arg(&m.path)
                    .args([
                        "-vf",
                        "scale=-2:480",
                        "-c:v",
                        "libx264",
                        "-preset",
                        "veryfast",
                        "-crf",
                        "32",
                    ])
                    .args(["-c:a", "aac", "-ac", "1", "-b:a", "48k"])
                    .arg(&file)
                    .status()
                    .map_err(|e| e.to_string())?;
                if !status.success() {
                    return Err("proxy encoding failed".into());
                }
                b - a
            }
            VideoSource::Render { project, from, to } => {
                let _ = from;
                let seconds = flicks_to_seconds(*to).min(180.0);
                bobine::bench_render::export_small(project, &file, 480, seconds)?;
                seconds
            }
        };
        let bytes = std::fs::read(&file).map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&file);
        let bytes = bytes?;
        let prompt = format!(
            "{}\nAnswer with JSON only, following this JSON Schema:\n{}",
            ask.prompt, ask.schema
        );
        let transport = editor_ai::llm::HttpTransport::new(std::time::Duration::from_secs(300));
        let (json, usd) = judge.ask(&transport, &bytes, &prompt, ask.fps, seconds)?;
        Ok(VideoAnswer { json, usd })
    }

    fn note_path(&self, media: &str, key: &str) -> Option<PathBuf> {
        let m = self.media_of(media)?;
        Some(m.path.with_extension(format!("{key}.json")))
    }
}
