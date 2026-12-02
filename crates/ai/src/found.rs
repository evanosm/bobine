//! Médias libres trouvés en ligne (2026-12-01, décision de l'utilisateur) : `find_media` cherche
//! des photos, vidéos et sons dont la licence permet la réutilisation (Openverse, Wikimedia
//! Commons, Pexels, Pixabay), par l'API du site (`GET /api/media/search` : les clés Pexels et
//! Pixabay restent sur le serveur) ; `use_media` télécharge un résultat et le pose sur la timeline.
//!
//! Jamais une URL arbitraire : seuls les hôtes de fichiers des sources (`ALLOWED_HOSTS`), en
//! https, taille plafonnée, type vérifié aux premiers octets. L'import est construit ici, en
//! commandes typées, comme `place_sound` : `validate_proposal` refuse toujours l'`ImportMedia`
//! écrit par Bob. Licence, auteur et page source suivent le fichier (crédit à citer).

use crate::llm::ToolDef;
use editor_core::Flicks;
use editor_core::command::{
    AddClip, AddTrack, Command, ImportMedia, ImportedAsset, SetClipProp, SetMediaInfo,
};
use editor_core::ids::{ClipId, MediaId, TrackId};
use editor_core::model::{MediaInfo, MediaKind, Project, PropPath, PropValue, TrackKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Outil de recherche (lecture).
pub const FIND_MEDIA: &str = "find_media";
/// Outil qui télécharge un résultat et le pose (proposition).
pub const USE_MEDIA: &str = "use_media";
/// Préfixe des ids de média d'un fichier trouvé en ligne (`web-<id du résultat>`).
pub const MEDIA_PREFIX: &str = "web-";
/// Pistes créées pour les médias trouvés.
const VIDEO_TRACK: &str = "Médias trouvés";
const AUDIO_TRACK: &str = "Sons trouvés";
/// Résultats montrés à Bob (un extrait d'une ligne chacun).
const MAX_SHOWN: usize = 12;
/// Aperçus regardés au plus en un appel.
pub const MAX_PREVIEWS: usize = 6;
/// Résultats gardés en mémoire pour `use_media` (toutes recherches confondues).
const REMEMBERED: usize = 300;
/// Redirections suivies au plus (chacune vérifiée).
const MAX_REDIRECTS: usize = 3;
/// Volume d'un son de vidéo trouvée qu'on ne veut pas entendre (le clip son reste là).
const MUTED_DB: f32 = -60.0;

/// Hôtes d'où un fichier ou un aperçu peut venir : ceux des sources, rien d'autre.
pub const ALLOWED_HOSTS: [&str; 9] = [
    "api.openverse.org",
    "live.staticflickr.com",
    "cdn.freesound.org",
    "upload.wikimedia.org",
    // Aperçus (vignettes) de Wikimedia Commons.
    "thumb.wikimedia.org",
    "images.pexels.com",
    "videos.pexels.com",
    "cdn.pixabay.com",
    "pixabay.com",
];

/// Licences acceptées : (code de l'API, nom affiché, crédit obligatoire).
const LICENSES: [(&str, &str, bool); 6] = [
    ("cc0", "CC0", false),
    ("pdm", "Public domain", false),
    ("cc-by", "CC BY", true),
    ("cc-by-sa", "CC BY-SA", true),
    ("pexels", "Pexels License", false),
    ("pixabay", "Pixabay Content License", false),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FoundKind {
    Photo,
    Video,
    Audio,
}

impl FoundKind {
    pub fn parse(text: &str) -> Option<FoundKind> {
        match text {
            "photo" | "image" => Some(FoundKind::Photo),
            "video" => Some(FoundKind::Video),
            "audio" | "sound" | "music" => Some(FoundKind::Audio),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            FoundKind::Photo => "photo",
            FoundKind::Video => "video",
            FoundKind::Audio => "audio",
        }
    }

    /// Taille maximale d'un fichier téléchargé (octets).
    pub fn max_bytes(self) -> u64 {
        match self {
            FoundKind::Photo => 30 * 1024 * 1024,
            FoundKind::Video => 300 * 1024 * 1024,
            FoundKind::Audio => 60 * 1024 * 1024,
        }
    }
}

/// Un résultat de `GET /api/media/search`, normalisé par le serveur (et revérifié ici).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundMedia {
    /// `<source>-<kind>-<id>` : lettres, chiffres, `-`, `_`.
    pub id: String,
    pub kind: FoundKind,
    /// `openverse`, `wikimedia`, `pexels`, `pixabay`.
    pub source: String,
    #[serde(default)]
    pub title: String,
    pub preview_url: String,
    pub file_url: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub duration_s: Option<f64>,
    /// Code de `LICENSES`.
    pub license: String,
    #[serde(default)]
    pub license_url: Option<String>,
    #[serde(default)]
    pub author: String,
    /// Page de l'œuvre chez la source (le lien du crédit).
    pub page_url: String,
}

impl FoundMedia {
    /// Nom affiché de la licence.
    pub fn license_name(&self) -> &'static str {
        LICENSES
            .iter()
            .find(|(code, _, _)| *code == self.license)
            .map_or("?", |(_, name, _)| name)
    }

    /// Le crédit à citer : « titre, auteur, licence, page ».
    pub fn credit(&self) -> String {
        let mut parts = Vec::new();
        if !self.title.trim().is_empty() {
            parts.push(format!("« {} »", short(&self.title, 80)));
        }
        if !self.author.trim().is_empty() {
            parts.push(short(&self.author, 60));
        }
        parts.push(self.license_name().to_string());
        parts.push(self.page_url.clone());
        parts.join(", ")
    }
}

fn short(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= max {
        return text;
    }
    let cut: String = text.chars().take(max).collect();
    format!("{cut}…")
}

/// L'URL est-elle permise ? https, hôte de la liste, sans port ni identifiants.
pub fn check_url(url: &str) -> Result<(), String> {
    let Some(rest) = url.strip_prefix("https://") else {
        return Err("only https links of the media sources are allowed".into());
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].to_ascii_lowercase();
    if host.contains(['@', ':', '\\']) || !ALLOWED_HOSTS.contains(&host.as_str()) {
        return Err(format!("host `{host}` is not a media source"));
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("invalid link".into());
    }
    Ok(())
}

fn id_is_safe(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Les résultats de la réponse de l'API, revérifiés : sorte demandée, licence connue, liens des
/// sources seulement, id sûr. Un résultat douteux est écarté, jamais corrigé.
pub fn parse_results(body: &Value, kind: FoundKind) -> Vec<FoundMedia> {
    let Some(items) = body.get("results").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| serde_json::from_value::<FoundMedia>(item.clone()).ok())
        .filter(|m| {
            m.kind == kind
                && id_is_safe(&m.id)
                && LICENSES.iter().any(|(code, _, _)| *code == m.license)
                && check_url(&m.file_url).is_ok()
                && check_url(&m.preview_url).is_ok()
                && m.page_url.starts_with("https://")
        })
        .collect()
}

// --- Mémoire des résultats ---------------------------------------------------------------

/// Derniers résultats vus, pour que `use_media` ne prenne qu'un id (jamais une URL de Bob).
static FOUND: Mutex<Vec<FoundMedia>> = Mutex::new(Vec::new());
/// Compteur des fichiers partiels.
static DOWNLOADS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Garde ces résultats (les plus récents d'abord retrouvés).
pub fn remember(items: &[FoundMedia]) {
    let mut found = FOUND.lock().unwrap_or_else(|p| p.into_inner());
    found.retain(|old| !items.iter().any(|new| new.id == old.id));
    found.extend(items.iter().cloned());
    let extra = found.len().saturating_sub(REMEMBERED);
    found.drain(..extra);
}

/// Un résultat vu par `find_media` (par son id).
pub fn recall(id: &str) -> Option<FoundMedia> {
    let found = FOUND.lock().unwrap_or_else(|p| p.into_inner());
    found.iter().rev().find(|m| m.id == id).cloned()
}

// --- Outils -------------------------------------------------------------------------------

pub fn find_definition() -> ToolDef {
    ToolDef {
        name: FIND_MEDIA.into(),
        description: "Free-to-reuse photos, videos or sounds from the web (query in English, \
            `orientation` landscape|portrait|square). `look`: previews."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "query": {"type": "string"},
                "kind": {"type": "string", "enum": ["photo", "video", "audio"]},
                "orientation": {"type": "string"},
                "look": {"type": "boolean"}
            },
            "required": ["query", "kind"]
        }),
    }
}

pub fn use_definition() -> ToolDef {
    ToolDef {
        name: USE_MEDIA.into(),
        description: "Downloads a `find_media` result: its media id (`web-…`) for your proposal. \
            MCP: `at_f` places it (`in_f`, `dur_f`; `sound: true` keeps a video's sound)."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string"},
                "id": {"type": "string"},
                "at_f": {"type": "integer"},
                "dur_f": {"type": "integer"},
                "in_f": {"type": "integer"},
                "sound": {"type": "boolean"},
                "gain_db": {"type": "number"}
            },
            "required": ["label", "id"]
        }),
    }
}

/// La demande de `find_media`.
pub struct FindRequest {
    pub query: String,
    pub kind: FoundKind,
    pub orientation: Option<String>,
    pub look: bool,
}

pub fn parse_find(input: &Value) -> Result<FindRequest, String> {
    let query = input
        .get("query")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .ok_or("`query` is required")?;
    if query.chars().count() > 100 {
        return Err("`query`: 100 characters at most".into());
    }
    let kind = input
        .get("kind")
        .and_then(Value::as_str)
        .and_then(FoundKind::parse)
        .ok_or("`kind` is photo, video or audio")?;
    let orientation = match input.get("orientation").and_then(Value::as_str) {
        None => None,
        Some(o @ ("landscape" | "portrait" | "square")) => Some(o.to_string()),
        Some(_) => return Err("`orientation` is landscape, portrait or square".into()),
    };
    Ok(FindRequest {
        query: query.to_string(),
        kind,
        orientation,
        look: input.get("look").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// Le texte rendu à Bob : une ligne par résultat.
pub fn describe(items: &[FoundMedia], previewed: &[&str]) -> String {
    if items.is_empty() {
        return "No free-to-reuse result: try other words (in English).".into();
    }
    let mut out = String::from("id | kind size | title | license | author\n");
    for m in items.iter().take(MAX_SHOWN) {
        let size = match (m.kind, m.duration_s) {
            (FoundKind::Audio, Some(d)) => format!("{d:.0}s"),
            (FoundKind::Video, Some(d)) => format!("{}x{} {d:.0}s", m.width, m.height),
            _ => format!("{}x{}", m.width, m.height),
        };
        out += &format!(
            "{} | {} {size} | {} | {} | {}\n",
            m.id,
            m.kind.as_str(),
            short(&m.title, 50),
            m.license_name(),
            short(&m.author, 30)
        );
    }
    if !previewed.is_empty() {
        out += &format!("Previews, in this order: {}\n", previewed.join(", "));
    }
    out += "Credit the author in your answer when the license is CC BY or CC BY-SA.";
    out
}

/// Le fichier téléchargé, sondé par l'hôte.
#[derive(Debug, Clone, PartialEq)]
pub struct FetchedMedia {
    pub path: String,
    pub fingerprint: String,
    pub info: MediaInfo,
}

/// Les commandes de `use_media`, et le texte rendu à Bob (avec le crédit).
pub fn build(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    item: &FoundMedia,
    fetched: &FetchedMedia,
) -> Result<(Vec<Command>, String), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let fps = sequence.fps;
    let frame = |key: &str| input.get(key).and_then(Value::as_i64);
    let at = frame("at_f").ok_or("`at_f` (timeline frame) is required")?;
    let info = &fetched.info;
    let media = MediaId::new(format!("{MEDIA_PREFIX}{}", item.id));

    let mut commands = Vec::new();
    if !project.media.iter().any(|m| m.id == media) {
        commands.push(Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: media.clone(),
                path: fetched.path.clone(),
                fingerprint: fetched.fingerprint.clone(),
            }],
        }));
        commands.push(Command::SetMediaInfo(SetMediaInfo {
            media: media.clone(),
            info: info.clone(),
        }));
    }

    let kind = if info.has_video() {
        TrackKind::Video
    } else {
        TrackKind::Audio
    };
    let track = match input.get("track").and_then(Value::as_str) {
        Some(id) => {
            let track = sequence
                .tracks
                .iter()
                .find(|t| t.id.0 == id)
                .ok_or_else(|| format!("unknown track `{id}`"))?;
            if track.kind != kind {
                return Err(format!("track `{id}` is not a {kind:?} track"));
            }
            track.id.clone()
        }
        None => {
            let name = if kind == TrackKind::Video {
                VIDEO_TRACK
            } else {
                AUDIO_TRACK
            };
            let suffix = if kind == TrackKind::Video {
                "webv"
            } else {
                "weba"
            };
            let id = TrackId::new(format!("{id_prefix}-{suffix}"));
            commands.push(Command::AddTrack(AddTrack {
                id: id.clone(),
                kind,
                // Une image posée par-dessus le montage : piste du haut (0.6.3, `layering`).
                index: (kind == TrackKind::Video).then_some(0),
                name: Some(name.into()),
            }));
            id
        }
    };
    // Le son d'une vidéo trouvée a besoin d'une piste son libre à cet endroit.
    let video_sound = info.kind == MediaKind::Video && info.audio_streams > 0;
    if video_sound {
        commands.push(Command::AddTrack(AddTrack {
            id: TrackId::new(format!("{id_prefix}-weba")),
            kind: TrackKind::Audio,
            index: None,
            name: Some(AUDIO_TRACK.into()),
        }));
    }

    let source_in = Flicks::from_frame(frame("in_f").unwrap_or(0).max(0), fps);
    let duration = match frame("dur_f") {
        Some(d) if d > 0 => {
            let wanted = Flicks::from_frame(d, fps);
            if info.kind == MediaKind::Image {
                Some(wanted)
            } else {
                Some(Flicks(wanted.0.min(info.duration.0 - source_in.0)))
            }
        }
        Some(_) => return Err("`dur_f` must be at least 1".into()),
        None => None,
    };
    let clip = ClipId::new(format!("{id_prefix}-web"));
    commands.push(Command::AddClip(AddClip {
        id: clip.clone(),
        media,
        track,
        at: Flicks::from_frame(at.max(0), fps),
        source_in: (source_in.0 > 0).then_some(source_in),
        duration,
        mode: None,
    }));
    let gain = input.get("gain_db").and_then(Value::as_f64);
    let keep_sound = input.get("sound").and_then(Value::as_bool).unwrap_or(false);
    let sound_clip = match info.kind {
        MediaKind::Audio => Some(clip.clone()),
        MediaKind::Video if video_sound => Some(clip.derive("a1")),
        _ => None,
    };
    if let Some(sound_clip) = sound_clip {
        let volume = match (info.kind, keep_sound, gain) {
            // Une vidéo d'illustration se pose muette, sauf `sound: true`.
            (MediaKind::Video, false, _) => Some(MUTED_DB),
            (_, _, Some(g)) => Some(g.clamp(-60.0, 12.0) as f32),
            _ => None,
        };
        if let Some(volume) = volume {
            commands.push(Command::SetClipProp(SetClipProp {
                clip: sound_clip,
                prop: PropPath::VolumeDb,
                value: PropValue::Number(volume),
            }));
        }
    }
    let credit_needed = LICENSES
        .iter()
        .any(|(code, _, needed)| *code == item.license && *needed);
    let text = format!(
        "Valid. Clip `{clip}` added. Credit{}: {}",
        if credit_needed {
            " (required, write it in your answer)"
        } else {
            " (say it in your answer)"
        },
        item.credit()
    );
    Ok((commands, text))
}

/// Les médias trouvés que cette transaction importe, avec leur crédit (réponse à l'utilisateur).
pub fn credits_of(commands: &[Command]) -> Vec<FoundMedia> {
    commands
        .iter()
        .filter_map(|c| match c {
            Command::ImportMedia(import) => Some(import.assets.iter()),
            _ => None,
        })
        .flatten()
        .filter_map(|asset| asset.id.0.strip_prefix(MEDIA_PREFIX))
        .filter_map(recall)
        .collect()
}

// --- Téléchargement -------------------------------------------------------------------------

/// Une réponse HTTP, lue au fil de l'eau. L'app la construit avec `ureq` (sans suivre les
/// redirections : chacune est vérifiée ici) ; les tests la simulent.
pub struct Reply {
    pub status: u16,
    pub location: Option<String>,
    pub content_type: Option<String>,
    pub content_length: Option<u64>,
    pub body: Box<dyn Read>,
}

/// Fait un GET sur une URL déjà vérifiée.
pub type Get<'a> = &'a dyn Fn(&str) -> Result<Reply, String>;

/// Extension du fichier d'après ses premiers octets, si c'est un type accepté pour `kind`.
pub fn sniff(head: &[u8], kind: FoundKind) -> Option<&'static str> {
    let at = |range: std::ops::Range<usize>| head.get(range).unwrap_or(&[]);
    let found = if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpg"
    } else if head.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        "png"
    } else if at(0..4) == b"RIFF" && at(8..12) == b"WEBP" {
        "webp"
    } else if at(0..4) == b"RIFF" && at(8..12) == b"WAVE" {
        "wav"
    } else if at(4..8) == b"ftyp" {
        match at(8..12) {
            b"M4A " => "m4a",
            b"qt  " => "mov",
            _ => "mp4",
        }
    } else if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        "webm"
    } else if head.starts_with(b"OggS") {
        "ogg"
    } else if head.starts_with(b"fLaC") {
        "flac"
    } else if head.starts_with(b"ID3")
        || (head.len() > 1 && head[0] == 0xFF && head[1] & 0xE0 == 0xE0)
    {
        "mp3"
    } else {
        return None;
    };
    let accepted: &[&str] = match kind {
        FoundKind::Photo => &["jpg", "png", "webp"],
        FoundKind::Video => &["mp4", "mov", "webm", "ogg"],
        FoundKind::Audio => &["mp3", "m4a", "ogg", "flac", "wav", "webm"],
    };
    accepted.contains(&found).then_some(found)
}

/// Type annoncé par le serveur : jamais une page (HTML, texte, script).
fn content_type_ok(content_type: Option<&str>) -> bool {
    let Some(value) = content_type else {
        return true;
    };
    let value = value.to_ascii_lowercase();
    [
        "image/",
        "video/",
        "audio/",
        "application/ogg",
        "application/octet-stream",
    ]
    .iter()
    .any(|p| value.starts_with(p))
        && !value.starts_with("image/svg")
}

/// L'URL d'une redirection, absolue ou relative à l'hôte.
fn redirect_target(from: &str, location: &str) -> String {
    if location.starts_with('/') && !location.starts_with("//") {
        let host_end = from["https://".len()..]
            .find('/')
            .map_or(from.len(), |i| i + "https://".len());
        format!("{}{location}", &from[..host_end])
    } else {
        location.to_string()
    }
}

/// Télécharge `url` dans `dir` : hôtes des sources seulement (redirections comprises), taille
/// plafonnée (annoncée ET lue), type vérifié aux premiers octets. Le fichier est nommé par
/// l'empreinte SHA-256 de son contenu ; rien ne reste en cas de refus.
pub fn download(url: &str, kind: FoundKind, dir: &Path, get: Get) -> Result<PathBuf, String> {
    let max = kind.max_bytes();
    let mut current = url.to_string();
    let mut hops = 0;
    let reply = loop {
        check_url(&current)?;
        let reply = get(&current)?;
        if (300..400).contains(&reply.status) {
            hops += 1;
            let location = reply.location.ok_or("redirect without a location")?;
            if hops > MAX_REDIRECTS {
                return Err("too many redirects".into());
            }
            current = redirect_target(&current, &location);
            continue;
        }
        if !(200..300).contains(&reply.status) {
            return Err(format!("the source answered {}", reply.status));
        }
        break reply;
    };
    if !content_type_ok(reply.content_type.as_deref()) {
        return Err("the source did not send a media file".into());
    }
    if reply.content_length.is_some_and(|n| n > max) {
        return Err(format!("file too large (over {} MB)", max / 1024 / 1024));
    }

    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // `take` : jamais plus d'un octet au-delà du plafond, quoi que dise le serveur.
    let mut body = reply.body.take(max + 1);
    let mut head = [0u8; 64];
    let mut filled = 0;
    while filled < head.len() {
        let n = body.read(&mut head[filled..]).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    let extension = sniff(&head[..filled], kind)
        .ok_or_else(|| format!("not a {} file this app accepts", kind.as_str()))?;

    // Un nom par téléchargement : Bob et un client MCP peuvent télécharger en même temps.
    let n = DOWNLOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let part = dir.join(format!(".download-{}-{n}.part", std::process::id()));
    let written = write_part(&part, &head[..filled], &mut body, max);
    let digest = match written {
        Ok(digest) => digest,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    };
    let path = dir.join(format!("{digest}.{extension}"));
    std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
    let regular = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
    if !regular {
        return Err("the downloaded file is not a regular file".into());
    }
    Ok(path)
}

/// Écrit le fichier partiel et rend les 32 premiers caractères hexadécimaux de son SHA-256.
fn write_part(part: &Path, head: &[u8], body: &mut dyn Read, max: u64) -> Result<String, String> {
    let mut file = std::fs::File::create(part).map_err(|e| e.to_string())?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut total = head.len() as u64;
    file.write_all(head).map_err(|e| e.to_string())?;
    hash.update(head);
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let n = body.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > max {
            return Err(format!("file too large (over {} MB)", max / 1024 / 1024));
        }
        file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        hash.update(&buffer[..n]);
    }
    file.flush().map_err(|e| e.to_string())?;
    let digest = hash.finish();
    Ok(digest
        .as_ref()
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect())
}

// --- Crédits gardés à côté du fichier -------------------------------------------------------

/// Nom sûr d'un fichier tiré d'une empreinte (comme `file_key` de l'app).
fn key_of(fingerprint: &str) -> String {
    fingerprint
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Écrit la licence et le crédit d'un média trouvé : `<dir>/<empreinte>.credit.json`.
pub fn write_credit(dir: &Path, fingerprint: &str, item: &FoundMedia) -> Result<(), String> {
    let path = dir.join(format!("{}.credit.json", key_of(fingerprint)));
    let text = serde_json::to_string_pretty(item).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// Le crédit gardé pour ce fichier, s'il vient d'une recherche (lecture bornée).
pub fn read_credit(dir: &Path, fingerprint: &str) -> Option<FoundMedia> {
    let path = dir.join(format!("{}.credit.json", key_of(fingerprint)));
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 64 * 1024 {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::{Origin, Rational, Transaction, apply_transaction};
    use std::cell::RefCell;

    fn item(id: &str, kind: FoundKind) -> FoundMedia {
        FoundMedia {
            id: id.into(),
            kind,
            source: "wikimedia".into(),
            title: "Golden Gate at dusk".into(),
            preview_url: "https://upload.wikimedia.org/thumb/a.jpg".into(),
            file_url: "https://upload.wikimedia.org/a.jpg".into(),
            width: 1920,
            height: 1080,
            duration_s: None,
            license: "cc-by".into(),
            license_url: None,
            author: "Jane Doe".into(),
            page_url: "https://commons.wikimedia.org/wiki/File:A.jpg".into(),
        }
    }

    fn jpeg_bytes(len: usize) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0];
        bytes.resize(len, 7);
        bytes
    }

    fn reply(status: u16, content_type: &str, body: Vec<u8>) -> Reply {
        Reply {
            status,
            location: None,
            content_type: Some(content_type.into()),
            content_length: Some(body.len() as u64),
            body: Box::new(std::io::Cursor::new(body)),
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bobine-found-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn only_https_links_of_the_sources_are_allowed() {
        assert!(check_url("https://upload.wikimedia.org/x.jpg").is_ok());
        assert!(check_url("https://images.pexels.com/photos/1/a.jpeg?w=640").is_ok());
        assert!(check_url("http://upload.wikimedia.org/x.jpg").is_err());
        assert!(check_url("https://evil.example/x.jpg").is_err());
        assert!(check_url("https://upload.wikimedia.org.evil.example/x.jpg").is_err());
        assert!(check_url("https://user@upload.wikimedia.org/x.jpg").is_err());
        assert!(check_url("https://upload.wikimedia.org:8443/x.jpg").is_err());
        assert!(check_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn results_with_an_unknown_license_or_a_foreign_link_are_dropped() {
        let good = serde_json::to_value(item("wikimedia-photo-1", FoundKind::Photo)).unwrap();
        let mut nc = good.clone();
        nc["id"] = json!("wikimedia-photo-2");
        nc["license"] = json!("cc-by-nc");
        let mut foreign = good.clone();
        foreign["id"] = json!("wikimedia-photo-3");
        foreign["file_url"] = json!("https://example.com/a.jpg");
        let mut bad_id = good.clone();
        bad_id["id"] = json!("../../etc");
        let body = json!({"results": [good, nc, foreign, bad_id]});
        let kept = parse_results(&body, FoundKind::Photo);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "wikimedia-photo-1");
        assert!(parse_results(&body, FoundKind::Video).is_empty());
    }

    #[test]
    fn a_download_keeps_the_file_named_by_its_content_hash() {
        let dir = temp_dir("ok");
        let get = |_: &str| Ok(reply(200, "image/jpeg", jpeg_bytes(1000)));
        let path = download(
            "https://upload.wikimedia.org/a.jpg",
            FoundKind::Photo,
            &dir,
            &get,
        )
        .unwrap();
        assert_eq!(path.extension().unwrap(), "jpg");
        assert_eq!(path.file_stem().unwrap().len(), 32);
        assert_eq!(std::fs::read(&path).unwrap().len(), 1000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_download_outside_the_sources_is_refused_before_any_request() {
        let dir = temp_dir("host");
        let called = RefCell::new(false);
        let get = |_: &str| {
            *called.borrow_mut() = true;
            Ok(reply(200, "image/jpeg", jpeg_bytes(100)))
        };
        let error = download("https://example.com/a.jpg", FoundKind::Photo, &dir, &get)
            .err()
            .unwrap();
        assert!(error.contains("not a media source"), "{error}");
        assert!(!*called.borrow());
    }

    #[test]
    fn a_redirect_to_another_host_is_refused() {
        let dir = temp_dir("redirect");
        let get = |url: &str| {
            assert_eq!(url, "https://cdn.pixabay.com/a.jpg");
            Ok(Reply {
                status: 302,
                location: Some("https://evil.example/a.jpg".into()),
                content_type: None,
                content_length: None,
                body: Box::new(std::io::empty()),
            })
        };
        assert!(
            download(
                "https://cdn.pixabay.com/a.jpg",
                FoundKind::Photo,
                &dir,
                &get
            )
            .is_err()
        );
    }

    #[test]
    fn a_file_too_large_is_refused_even_when_its_size_is_not_announced() {
        let dir = temp_dir("large");
        let announced = |_: &str| {
            let mut r = reply(200, "image/jpeg", jpeg_bytes(10));
            r.content_length = Some(FoundKind::Photo.max_bytes() + 1);
            Ok(r)
        };
        let url = "https://images.pexels.com/a.jpg";
        assert!(
            download(url, FoundKind::Photo, &dir, &announced)
                .unwrap_err()
                .contains("too large")
        );
        let silent = |_: &str| {
            let mut r = reply(
                200,
                "image/jpeg",
                jpeg_bytes(FoundKind::Photo.max_bytes() as usize + 10),
            );
            r.content_length = None;
            Ok(r)
        };
        assert!(
            download(url, FoundKind::Photo, &dir, &silent)
                .unwrap_err()
                .contains("too large")
        );
        // Rien ne reste du fichier partiel.
        let left = std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
        assert_eq!(left, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_of_the_wrong_type_is_refused() {
        let dir = temp_dir("type");
        let url = "https://upload.wikimedia.org/a.jpg";
        let html = |_: &str| Ok(reply(200, "text/html", b"<html></html>".to_vec()));
        assert!(download(url, FoundKind::Photo, &dir, &html).is_err());
        // Annoncé en image, mais ce n'en est pas une.
        let lie = |_: &str| Ok(reply(200, "image/jpeg", b"#!/bin/sh\nrm -rf /".to_vec()));
        assert!(download(url, FoundKind::Photo, &dir, &lie).is_err());
        // Un vrai JPEG demandé comme son.
        let photo = |_: &str| Ok(reply(200, "image/jpeg", jpeg_bytes(100)));
        assert!(download(url, FoundKind::Audio, &dir, &photo).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn project() -> Project {
        Project::new(ProjectId::new("p"), SequenceId::new("s"))
    }

    fn fetched(kind: MediaKind, audio_streams: u32) -> FetchedMedia {
        FetchedMedia {
            path: "/data/found-media/abc.mp4".into(),
            fingerprint: "1-abc".into(),
            info: MediaInfo {
                kind,
                duration: Flicks::from_seconds(10),
                width: if kind == MediaKind::Audio { 0 } else { 1920 },
                height: if kind == MediaKind::Audio { 0 } else { 1080 },
                fps: Rational::new_unchecked(25, 1),
                audio_streams,
            },
        }
    }

    fn applied(project: &Project, commands: Vec<Command>) -> Project {
        let transaction = Transaction {
            label: "t".into(),
            origin: Origin::Ai,
            commands,
        };
        apply_transaction(project, &transaction).unwrap().project
    }

    #[test]
    fn a_photo_lands_on_a_new_top_track_at_the_frame() {
        let input = json!({"label": "x", "id": "wikimedia-photo-1", "at_f": 50, "dur_f": 75});
        let found = item("wikimedia-photo-1", FoundKind::Photo);
        let (commands, text) = build(
            &project(),
            &input,
            "t",
            &found,
            &fetched(MediaKind::Image, 0),
        )
        .unwrap();
        assert!(
            text.contains("Jane Doe") && text.contains("CC BY"),
            "{text}"
        );
        let after = applied(&project(), commands);
        let sequence = after.active().unwrap();
        let top = &sequence.tracks[0];
        assert_eq!(top.name, VIDEO_TRACK);
        let clip = &top.clips[0];
        assert_eq!(clip.timeline_start.to_frame_floor(sequence.fps), 50);
        assert_eq!(clip.duration.to_frame_floor(sequence.fps), 75);
        assert!(
            after
                .media
                .iter()
                .any(|m| m.id.0 == "web-wikimedia-photo-1")
        );
    }

    #[test]
    fn a_found_video_with_sound_is_placed_muted_unless_asked() {
        let found = item("pexels-video-9", FoundKind::Video);
        let input = json!({"label": "x", "id": "pexels-video-9", "at_f": 0, "dur_f": 50});
        let (commands, _) = build(
            &project(),
            &input,
            "t",
            &found,
            &fetched(MediaKind::Video, 1),
        )
        .unwrap();
        assert!(commands.iter().any(|c| matches!(c,
            Command::SetClipProp(p) if p.clip.0 == "t-web.a1"
                && p.value == PropValue::Number(MUTED_DB))));
        applied(&project(), commands);
        let input = json!({"label": "x", "id": "pexels-video-9", "at_f": 0, "sound": true});
        let (commands, _) = build(
            &project(),
            &input,
            "t",
            &found,
            &fetched(MediaKind::Video, 1),
        )
        .unwrap();
        assert!(
            !commands
                .iter()
                .any(|c| matches!(c, Command::SetClipProp(_)))
        );
        applied(&project(), commands);
    }

    #[test]
    fn a_found_sound_goes_on_an_audio_track() {
        let found = item("openverse-audio-3", FoundKind::Audio);
        let input = json!({"label": "x", "id": "openverse-audio-3", "at_f": 25, "gain_db": -6});
        let (commands, _) = build(
            &project(),
            &input,
            "t",
            &found,
            &fetched(MediaKind::Audio, 1),
        )
        .unwrap();
        let after = applied(&project(), commands);
        let track = after
            .active()
            .unwrap()
            .tracks
            .iter()
            .find(|t| t.name == AUDIO_TRACK)
            .unwrap();
        assert_eq!(track.kind, TrackKind::Audio);
        assert_eq!(track.clips.len(), 1);
    }

    #[test]
    fn the_same_result_used_twice_is_imported_once() {
        let found = item("wikimedia-photo-7", FoundKind::Photo);
        let input = json!({"label": "x", "id": "wikimedia-photo-7", "at_f": 0});
        let (first, _) = build(
            &project(),
            &input,
            "a",
            &found,
            &fetched(MediaKind::Image, 0),
        )
        .unwrap();
        let after = applied(&project(), first);
        let (second, _) =
            build(&after, &input, "b", &found, &fetched(MediaKind::Image, 0)).unwrap();
        assert!(!second.iter().any(|c| matches!(c, Command::ImportMedia(_))));
    }

    #[test]
    fn the_credit_is_kept_next_to_the_file_and_read_back() {
        let dir = temp_dir("credit");
        std::fs::create_dir_all(&dir).unwrap();
        let found = item("wikimedia-photo-1", FoundKind::Photo);
        write_credit(&dir, "12-ab/cd", &found).unwrap();
        assert_eq!(read_credit(&dir, "12-ab/cd"), Some(found));
        assert_eq!(read_credit(&dir, "other"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_credits_of_a_transaction_come_from_the_remembered_results() {
        remember(&[item("wikimedia-photo-42", FoundKind::Photo)]);
        let commands = vec![Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: MediaId::new("web-wikimedia-photo-42"),
                path: "/x.jpg".into(),
                fingerprint: "1-a".into(),
            }],
        })];
        let credits = credits_of(&commands);
        assert_eq!(credits.len(), 1);
        assert!(credits[0].credit().contains("Jane Doe"));
    }
}
