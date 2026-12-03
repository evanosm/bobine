//! Scénarios du banc (`bench/duel/scenarios.json`) : lecture, projet de départ, skills.

use editor_ai::agent::SkillPrompt;
use editor_ai::assemble::sentence_bounds;
use editor_ai::transcript::Word;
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

/// Dossier des médias : `bench/` du dépôt, ou `DUEL_MEDIA_ROOT` (médias hors git).
pub fn media_root() -> PathBuf {
    std::env::var("DUEL_MEDIA_ROOT").map_or_else(|_| repo().join("bench"), PathBuf::from)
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
    /// Ce que sont les rushes, dit au juge (« rush brut non monté, une caméra fixe ») : il ne
    /// reproche à Bob que ce que le montage ajoute, coupe ou cadre.
    #[serde(default)]
    pub rushes: Option<String>,
    pub expect: Expect,
    /// Montage de référence fait à la main (`duel_reference`) : passages gardés des rushes.
    #[serde(default)]
    pub reference: Vec<crate::reference::Passage>,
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

/// Ce que la demande attend, dit au juge (durée, format) : plus aucune note du code (décision du
/// 2026-12-02 : seule la note du juge vidéo compte).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    /// Une proposition est attendue (les défauts déduits ne valent qu'avec elle).
    pub proposal: Option<bool>,
    /// Durée de chaque séquence visée [min, max] en secondes.
    pub duration_s: Option<[f64; 2]>,
    /// Durée MAXIMALE demandée (« 45 s maximum »).
    pub max_duration_s: Option<f64>,
    /// Durée demandée (« un extrait de 45 s »).
    pub requested_s: Option<f64>,
    /// Sortie verticale attendue. Par défaut (`with_defaults`) : vrai si un skill TikTok est
    /// coché et que la demande vise un réseau.
    pub vertical: Option<bool>,
    /// Sous-titres attendus. Par défaut (`with_defaults`) : vrai si un skill TikTok est coché et
    /// que la vidéo parle.
    pub captions: Option<bool>,
}

/// Un skill TikTok (`genez.tiktok`, `genez.tiktok-news`…) est coché.
pub fn tiktok_skill(skills: &[String]) -> bool {
    skills.iter().any(|s| s.starts_with("genez.tiktok"))
}

/// La demande vise un réseau social ou un format vertical.
pub fn aims_network(prompt: &str) -> bool {
    let lower = prompt.to_lowercase();
    [
        "tiktok",
        "reels",
        "reel ",
        "shorts",
        "short ",
        "instagram",
        "réseau",
        "story",
        "stories",
        "9:16",
        "vertical",
    ]
    .iter()
    .any(|w| lower.contains(w))
}

impl Expect {
    /// Attentes déduites de la demande et des skills cochés, là où le scénario ne dit rien
    /// (une valeur écrite dans `scenarios.json` l'emporte toujours) : avec un skill TikTok,
    /// des sous-titres si la vidéo parle (`speech`), et une sortie verticale si la demande
    /// vise un réseau. Rien sans proposition attendue.
    pub fn with_defaults(&self, prompt: &str, skills: &[String], speech: bool) -> Expect {
        let mut e = self.clone();
        if e.proposal != Some(true) || !tiktok_skill(skills) {
            return e;
        }
        if e.captions.is_none() && speech {
            e.captions = Some(true);
        }
        if e.vertical.is_none() && aims_network(prompt) {
            e.vertical = Some(true);
        }
        e
    }
}

pub fn load() -> Bench {
    let path = repo().join("bench/duel/scenarios.json");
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

/// Plage (début, durée en secondes) d'un extrait posé, recalée sur des phrases entières quand
/// le média est transcrit (le même `assemble::sentence_bounds` que l'outil `assemble` de Bob) :
/// un extrait coupé au milieu d'un mot faisait reprocher à Bob une coupe qu'il n'avait pas faite.
/// Sans durée, seul le début est recalé ; sans transcript, rien ne bouge.
pub fn sentence_extract(placed: &Placed, words: Option<&[Word]>) -> (f64, Option<f64>) {
    let Some(words) = words.filter(|w| !w.is_empty()) else {
        return (placed.in_s, placed.dur_s);
    };
    match placed.dur_s {
        Some(dur) => {
            let (from, to) = sentence_bounds(words, placed.in_s, placed.in_s + dur);
            (from, Some(to - from))
        }
        None if placed.in_s > 0.0 => {
            let (from, _) = sentence_bounds(words, placed.in_s, placed.in_s + 1.0);
            (from, None)
        }
        None => (0.0, None),
    }
}

/// Projet de départ d'un scénario : médias importés (avec leurs infos), clips posés bout à
/// bout (vidéo et image sur V1, son seul sur A1), comme un utilisateur qui vient d'importer.
/// `words` : les mots du transcript d'un média, pour caler les extraits sur des phrases.
pub fn build_project(
    start: &StartProject,
    infos: &BTreeMap<String, (PathBuf, MediaInfo)>,
    words: &dyn Fn(&str) -> Option<Vec<Word>>,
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
        let (in_s, dur_s) = sentence_extract(placed, words(&placed.media).as_deref());
        let duration = dur_s.map(seconds_to_flicks);
        let length = duration.unwrap_or_else(|| {
            if info.kind == MediaKind::Image {
                Flicks::from_seconds(5)
            } else {
                info.duration - seconds_to_flicks(in_s)
            }
        });
        commands.push(Command::AddClip(AddClip {
            id: ClipId(format!("c{i}")),
            media: MediaId(placed.media.clone()),
            track: TrackId(if audio_only { "s.a1" } else { "s.v1" }.into()),
            at,
            source_in: (in_s > 0.0).then(|| seconds_to_flicks(in_s)),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn words() -> Vec<Word> {
        let w = |text: &str, start: f64, end: f64| Word {
            text: text.into(),
            start,
            end,
            probability: 0.9,
        };
        vec![
            w("Bonjour", 0.0, 0.5),
            w("à", 0.6, 0.7),
            w("tous.", 0.8, 1.5),
            w("On", 2.0, 2.3),
            w("commence.", 2.4, 3.0),
            w("Voilà.", 3.5, 4.0),
        ]
    }

    fn placed(in_s: f64, dur_s: Option<f64>) -> Placed {
        Placed {
            media: "m".into(),
            in_s,
            dur_s,
        }
    }

    #[test]
    fn a_start_extract_is_snapped_on_whole_sentences() {
        // 0,2 à 2,45 s : commence dans « Bonjour », finit dans « commence. ».
        let (from, dur) = sentence_extract(&placed(0.2, Some(2.25)), Some(&words()));
        let to = from + dur.unwrap();
        assert!(from.abs() < 1e-9, "{from}");
        // Au bout de « commence. » (3,0 s) avec sa respiration, avant « Voilà. ».
        assert!((3.0..3.5).contains(&to), "{to}");
        // Sans transcript, rien ne bouge.
        assert_eq!(
            sentence_extract(&placed(0.2, Some(2.25)), None),
            (0.2, Some(2.25))
        );
    }

    #[test]
    fn a_tiktok_skill_asks_for_captions_on_speech_and_vertical_for_a_network() {
        let expect = Expect {
            proposal: Some(true),
            ..Expect::default()
        };
        let tiktok = vec!["genez.tiktok".to_string()];
        let e = expect.with_defaults("Fais un TikTok de 30 s.", &tiktok, true);
        assert_eq!((e.captions, e.vertical), (Some(true), Some(true)));
        // Pas de réseau dans la demande : pas de format imposé.
        let e = expect.with_defaults("Fais un extrait de 45 s.", &tiktok, true);
        assert_eq!((e.captions, e.vertical), (Some(true), None));
        // Photos sur une musique : pas de sous-titres attendus.
        let e = expect.with_defaults("Un edit en 9:16 sur la musique.", &tiktok, false);
        assert_eq!((e.captions, e.vertical), (None, Some(true)));
        // Sans skill TikTok, ou une valeur écrite dans le scénario : rien ne change.
        let e = expect.with_defaults("Fais un TikTok.", &["genez.podcast".into()], true);
        assert_eq!((e.captions, e.vertical), (None, None));
        let horizontal = Expect {
            vertical: Some(false),
            ..expect.clone()
        };
        let e = horizontal.with_defaults("Fais un TikTok.", &tiktok, true);
        assert_eq!(e.vertical, Some(false));
    }
}
