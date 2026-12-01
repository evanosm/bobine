//! Scénarios du banc (`bench/bob/scenarios.json`) : lecture, projet de départ, skills.

use editor_ai::agent::SkillPrompt;
use editor_core::command::{AddClip, Command, ImportMedia, ImportedAsset, SetMediaInfo};
use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId};
use editor_core::model::{MediaInfo, MediaKind, Project};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Origin, Rational, Transaction, apply_transaction};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

/// Racine du dépôt (le banc lit `bench/` et `extensions/skills/`).
pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Dossier des médias : `bench/` du dépôt, ou `BOB_BENCH_MEDIA_ROOT` (médias hors git).
pub fn media_root() -> PathBuf {
    std::env::var("BOB_BENCH_MEDIA_ROOT").map_or_else(|_| repo().join("bench"), PathBuf::from)
}

pub fn seconds_to_flicks(seconds: f64) -> Flicks {
    Flicks((seconds * FLICKS_PER_SECOND as f64).round() as i64)
}

pub fn flicks_to_seconds(f: Flicks) -> f64 {
    f.0 as f64 / FLICKS_PER_SECOND as f64
}

/// Le fichier entier.
#[derive(Debug, Deserialize)]
pub struct Bench {
    /// Médias par id : chemin depuis `bench/`, transcript (JSON de `Transcript`) et sommaire.
    pub media: BTreeMap<String, MediaFile>,
    pub scenarios: Vec<Scenario>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MediaFile {
    pub path: String,
    #[serde(default)]
    pub transcript: Option<String>,
    #[serde(default)]
    pub outline: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Scenario {
    pub id: String,
    /// Ce que l'utilisateur écrit à Bob.
    pub prompt: String,
    /// Skills cochés (dossiers de `extensions/skills/`).
    #[serde(default)]
    pub skills: Vec<String>,
    pub project: StartProject,
    pub expect: Expect,
}

/// Projet de départ : médias posés bout à bout sur la timeline, médias seulement importés.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct StartProject {
    #[serde(default)]
    pub timeline: Vec<Placed>,
    #[serde(default)]
    pub bin: Vec<String>,
    /// `false` : aucun transcript (ni sommaire) n'est donné à Bob, comme un média pas encore transcrit.
    #[serde(default = "yes")]
    pub transcribed: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct Placed {
    pub media: String,
    /// Début dans le média, en secondes (0 par défaut).
    #[serde(default)]
    pub in_s: f64,
    /// Durée, en secondes (tout le reste du média par défaut).
    #[serde(default)]
    pub dur_s: Option<f64>,
}

/// Attentes vérifiables. Une attente absente n'est pas notée.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    /// Une proposition est attendue (`true`) ou interdite (`false`, question pure).
    pub proposal: Option<bool>,
    /// Séquences créées par la proposition [min, max].
    pub new_sequences: Option<[usize; 2]>,
    /// Durée de chaque séquence visée [min, max] en secondes. Visées = les séquences créées,
    /// sinon la séquence active après la proposition.
    pub duration_s: Option<[f64; 2]>,
    /// Séquences visées en vertical (hauteur > largeur).
    pub vertical: Option<bool>,
    /// Sous-titres sur chaque séquence visée.
    pub captions: Option<bool>,
    /// Looks acceptés pour ces sous-titres (`presets/captions.json`).
    pub caption_looks: Option<Vec<String>>,
    /// Au moins tant de textes ajoutés hors sous-titres (titres).
    pub titles_min: Option<usize>,
    /// Un titre ajouté commence dans les N premières secondes d'une séquence visée.
    pub title_within_s: Option<f64>,
    /// Recadrage posé : séquence verticale et un clip vidéo décentré ou suivi (keyframes).
    pub reframed: Option<bool>,
    /// Au moins tant de clips image ou vidéo dans chaque séquence visée.
    pub visual_clips_min: Option<usize>,
    /// Un clip son (musique) dans chaque séquence visée.
    pub audio: Option<bool>,
    /// Aucune coupe dans un mot (`review::report`). Par défaut : vrai dès qu'il y a une proposition.
    pub no_cut_in_word: Option<bool>,
    /// Textes dans la zone sûre d'une vidéo verticale (15-75 % de la hauteur, hors 15 % de
    /// droite). Par défaut : vrai pour une séquence visée verticale.
    pub safe_zone: Option<bool>,
    /// Types de commandes interdits en plus de ceux de toujours (`ImportMedia`, `RemoveMedia`).
    #[serde(default)]
    pub forbidden: Vec<String>,
    /// La réponse contient l'un de ces textes (sans casse).
    pub reply_contains_any: Option<Vec<String>>,
    /// Appels au modèle au plus.
    pub max_steps: Option<u32>,
    /// Coût en dollars au plus.
    pub max_usd: Option<f64>,
}

pub fn load() -> Bench {
    let path = repo().join("bench/bob/scenarios.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path:?}: {e}"))
}

/// Le skill tel que l'app le donne à Bob : nom français du manifeste, consignes de `skill.md`.
pub fn skill(id: &str) -> Result<SkillPrompt, String> {
    let dir = repo().join("extensions/skills").join(id);
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("bobine.json")).map_err(|e| format!("{id}: {e}"))?,
    )
    .map_err(|e| format!("{id}: {e}"))?;
    let file = manifest["skill"].as_str().unwrap_or("skill.md");
    let instructions =
        std::fs::read_to_string(dir.join(file)).map_err(|e| format!("{id}/{file}: {e}"))?;
    Ok(SkillPrompt {
        name: manifest["name"]["fr"].as_str().unwrap_or(id).to_string(),
        instructions,
    })
}

/// Codecs d'images fixes (comme `editor_media::probe`).
const STILL_CODECS: [&str; 5] = ["png", "mjpeg", "bmp", "tiff", "webp"];

/// `MediaInfo` d'un fichier, par ffprobe (l'app passe par `editor_media::probe`).
pub fn probe(path: &Path) -> Result<MediaInfo, String> {
    let out = Process::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe: {e}"))?;
    let json: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("ffprobe {path:?}: {e}"))?;
    let streams = json["streams"].as_array().cloned().unwrap_or_default();
    // Une pochette d'album (MP3) n'est pas une vidéo.
    let video = streams.iter().find(|s| {
        s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64() != Some(1)
    });
    let audio_streams = streams
        .iter()
        .filter(|s| s["codec_type"] == "audio")
        .count() as u32;
    let duration: f64 = json["format"]["duration"]
        .as_str()
        .and_then(|d| d.parse().ok())
        .unwrap_or(0.0);
    let kind = match video {
        Some(v) if STILL_CODECS.contains(&v["codec_name"].as_str().unwrap_or("")) => {
            MediaKind::Image
        }
        Some(_) => MediaKind::Video,
        None => MediaKind::Audio,
    };
    let fps = video
        .and_then(|v| v["r_frame_rate"].as_str())
        .and_then(|r| {
            let (n, d) = r.split_once('/')?;
            Some(Rational::new_unchecked(n.parse().ok()?, d.parse().ok()?))
        })
        .filter(|_| kind == MediaKind::Video)
        .unwrap_or(Rational::new_unchecked(30, 1));
    let size = |key: &str| video.and_then(|v| v[key].as_u64()).unwrap_or(0) as u32;
    Ok(MediaInfo {
        kind,
        duration: if kind == MediaKind::Image {
            Flicks::ZERO
        } else {
            seconds_to_flicks(duration)
        },
        width: size("width"),
        height: size("height"),
        fps,
        audio_streams,
    })
}

/// Projet de départ d'un scénario : médias importés (avec leurs infos), clips posés bout à
/// bout (vidéo et image sur V1, son seul sur A1), comme un utilisateur qui vient d'importer.
pub fn build_project(
    start: &StartProject,
    infos: &BTreeMap<String, (PathBuf, MediaInfo)>,
) -> Result<Project, String> {
    let empty = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let mut wanted: Vec<&String> = Vec::new();
    for id in start.timeline.iter().map(|p| &p.media).chain(&start.bin) {
        if !wanted.contains(&id) {
            wanted.push(id);
        }
    }
    let mut commands = Vec::new();
    for id in &wanted {
        let (path, info) = infos.get(*id).ok_or(format!("média inconnu : {id}"))?;
        commands.push(Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: MediaId((*id).clone()),
                path: path.display().to_string(),
                fingerprint: (*id).clone(),
            }],
        }));
        commands.push(Command::SetMediaInfo(SetMediaInfo {
            media: MediaId((*id).clone()),
            info: info.clone(),
        }));
    }
    let (mut video_at, mut audio_at) = (Flicks::ZERO, Flicks::ZERO);
    for (i, placed) in start.timeline.iter().enumerate() {
        let (_, info) = &infos[&placed.media];
        let audio_only = info.kind == MediaKind::Audio;
        let at = if audio_only { audio_at } else { video_at };
        let duration = placed.dur_s.map(seconds_to_flicks);
        let length = duration.unwrap_or_else(|| {
            if info.kind == MediaKind::Image {
                Flicks::from_seconds(5)
            } else {
                info.duration - seconds_to_flicks(placed.in_s)
            }
        });
        commands.push(Command::AddClip(AddClip {
            id: ClipId(format!("c{i}")),
            media: MediaId(placed.media.clone()),
            track: TrackId(if audio_only { "s.a1" } else { "s.v1" }.into()),
            at,
            source_in: (placed.in_s > 0.0).then(|| seconds_to_flicks(placed.in_s)),
            duration,
            mode: None,
        }));
        if audio_only {
            audio_at = at + length;
        } else {
            video_at = at + length;
        }
    }
    if commands.is_empty() {
        return Ok(empty);
    }
    let tx = Transaction {
        label: "bench".into(),
        origin: Origin::User,
        commands,
    };
    apply_transaction(&empty, &tx)
        .map(|r| r.project)
        .map_err(|e| e.to_string())
}
