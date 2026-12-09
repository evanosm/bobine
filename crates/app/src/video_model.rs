//! Modèle vidéo de Bob dans l'app (Bob v2, 2026-12-01) : `AppHost::ask_video`. Seulement avec le
//! droit `video` du jeton (accord vidéo du compte, donné sur le site) ; sinon `video::UNAVAILABLE`
//! et Bob travaille en local seul.
//!
//! 1. Proxy de visionnage par l'EXPORT de l'app (`bench_render::export_range`, `VIDEO_PROXY` : 480 px
//!    de haut, 10 i/s, son mono à débit bas) : un média = l'extrait demandé posé seul sur une
//!    séquence à sa taille ; le brouillon = la plage de la séquence active du projet rendu.
//! 2. Envoi : `/api/video/upload` ouvre une session chez Google (clé sur le serveur), le fichier y
//!    part directement. L'URI rendue est gardée 47 h par (empreinte, plage) : Google l'efface à 48 h.
//! 3. `/api/video/generate` : Gemini regarde et répond le JSON du schéma ; coût réel en dollars.
//!
//! Bloquant (encodage, réseau) : thread de l'agent, jamais l'UI.

use crate::bench_render::{self, VIDEO_PROXY};
use crate::export::ExportRange;
use editor_account::auth::ApiRequest;
use editor_account::video::{self as api, Refusal};
use editor_account::{AuthConfig, Method};
use editor_ai::video::{UNAVAILABLE, VideoAnswer, VideoAsk, VideoSource};
use editor_core::Flicks;
use editor_core::command::{
    AddClip, Command, ImportMedia, ImportedAsset, SetMediaInfo, SetSequenceSettings,
};
use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId};
use editor_core::model::{MediaAsset, MediaKind, Project};
use editor_core::{Origin, Transaction, apply_transaction};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Google efface un fichier 48 h après l'envoi : l'URI ne resert que 47 h.
pub const URI_LIFETIME_S: i64 = 47 * 3600;
/// Un fichier encore en traitement chez Google est redemandé au plus ce nombre de fois.
const MAX_PROCESSING_RETRIES: u32 = 30;
/// Plage la plus longue montrée en une fois (le serveur plafonne aussi le fichier à 300 Mo).
const MAX_RANGE_S: f64 = 30.0 * 60.0;

/// Ce que l'app échange avec le réseau : simulable dans les tests.
pub trait VideoNet {
    /// Une requête à l'API du site : statut et corps JSON. Erreur = réseau.
    fn api(&self, request: &ApiRequest) -> Result<(u16, Value), String>;
    /// Dépose le fichier à l'URL de la session d'envoi de Google ; rend la réponse de Google.
    fn put_file(&self, upload_url: &str, path: &Path) -> Result<Value, String>;
    /// Attend avant de redemander (fichier en traitement chez Google).
    fn wait(&self, seconds: u64);
}

/// Un URI de fichier déjà chez Google.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Cached {
    uri: String,
    /// Envoi (secondes Unix).
    at: i64,
}

/// URIs envoyés, par clé (empreinte et plage), dans un fichier JSON.
pub struct UriCache {
    path: PathBuf,
}

impl UriCache {
    pub fn new(path: PathBuf) -> UriCache {
        UriCache { path }
    }

    fn read(&self) -> BTreeMap<String, Cached> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write(&self, map: &BTreeMap<String, Cached>) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string(map) {
            let _ = std::fs::write(&self.path, text);
        }
    }

    /// L'URI encore valable pour `key`, sinon `None`.
    pub fn get(&self, key: &str, now: i64) -> Option<String> {
        self.read()
            .get(key)
            .filter(|c| now - c.at < URI_LIFETIME_S)
            .map(|c| c.uri.clone())
    }

    /// Garde l'URI de `key` et oublie ceux qui ont expiré.
    pub fn put(&self, key: &str, uri: &str, now: i64) {
        let mut map = self.read();
        map.retain(|_, c| now - c.at < URI_LIFETIME_S);
        map.insert(
            key.to_string(),
            Cached {
                uri: uri.to_string(),
                at: now,
            },
        );
        self.write(&map);
    }

    pub fn forget(&self, key: &str) {
        let mut map = self.read();
        if map.remove(key).is_some() {
            self.write(&map);
        }
    }
}

/// Une demande prête : qui demande, et comment fabriquer le fichier si l'URI manque.
pub struct Request<'a> {
    pub config: &'a AuthConfig,
    pub token: &'a str,
    pub demand_id: Option<&'a str>,
    /// Droit `video` du jeton.
    pub allowed: bool,
    /// Clé du cache : empreinte et plage.
    pub key: &'a str,
    pub now: i64,
}

/// Le cœur, sans Tauri : droit, cache, envoi, appel, reprises.
pub fn ask_with(
    net: &dyn VideoNet,
    cache: &UriCache,
    request: &Request,
    ask: &VideoAsk,
    make_proxy: &dyn Fn() -> Result<PathBuf, String>,
) -> Result<VideoAnswer, String> {
    if !request.allowed {
        return Err(UNAVAILABLE.to_string());
    }
    let mut uri = match cache.get(request.key, request.now) {
        Some(uri) => uri,
        None => upload(net, cache, request, make_proxy)?,
    };
    let mut uploaded_again = false;
    let mut retries = 0;
    loop {
        let call = api::generate(
            request.config,
            request.token,
            &api::Generate {
                file_uri: &uri,
                prompt: &ask.prompt,
                schema: &ask.schema,
                fps: ask.fps,
                start_s: None,
                end_s: None,
                demand_id: request.demand_id,
            },
        );
        let (status, body) = net
            .api(&call)
            .map_err(|e| format!("the video model is unreachable: {e}"))?;
        if (200..300).contains(&status) {
            let answer = api::parse_generated(&body);
            let json = answer.json.ok_or(
                "the video model gave an unreadable answer: ask again with a simpler schema",
            )?;
            return Ok(VideoAnswer {
                json,
                usd: answer.usd,
            });
        }
        match api::refusal(status, &body) {
            Refusal::Processing { retry_after } if retries < MAX_PROCESSING_RETRIES => {
                retries += 1;
                net.wait(retry_after);
            }
            Refusal::Processing { .. } => {
                return Err(
                    "the video is still being processed by the video model: try again in a minute"
                        .into(),
                );
            }
            // Effacé chez Google (plus de 48 h, ou tôt) : renvoyé une seule fois.
            Refusal::Gone if !uploaded_again => {
                cache.forget(request.key);
                uri = upload(net, cache, request, make_proxy)?;
                uploaded_again = true;
            }
            Refusal::Gone => return Err("the video file was lost by the video model".into()),
            Refusal::Consent => return Err(UNAVAILABLE.to_string()),
            Refusal::Credits => {
                return Err(
                    "no Bobine credits left for the video model: work from the local index".into(),
                );
            }
            Refusal::Other(detail) => return Err(format!("the video model failed ({detail})")),
        }
    }
}

/// Fabrique le proxy, ouvre la session, dépose le fichier, garde l'URI. Le proxy est effacé.
fn upload(
    net: &dyn VideoNet,
    cache: &UriCache,
    request: &Request,
    make_proxy: &dyn Fn() -> Result<PathBuf, String>,
) -> Result<String, String> {
    let path = make_proxy()?;
    let result = send_file(net, request, &path);
    let _ = std::fs::remove_file(&path);
    let uri = result?;
    cache.put(request.key, &uri, request.now);
    Ok(uri)
}

fn send_file(net: &dyn VideoNet, request: &Request, path: &Path) -> Result<String, String> {
    let bytes = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if bytes > api::MAX_VIDEO_BYTES {
        return Err("this range is too long for the video model: ask for a shorter range".into());
    }
    let (status, body) = net
        .api(&api::upload(request.config, request.token, bytes))
        .map_err(|e| format!("the video model is unreachable: {e}"))?;
    if !(200..300).contains(&status) {
        return Err(match api::refusal(status, &body) {
            Refusal::Consent => UNAVAILABLE.to_string(),
            other => format!("the video upload was refused ({other:?})"),
        });
    }
    let url = api::parse_upload_url(&body).ok_or("the video upload address is missing")?;
    let reply = net.put_file(&url, path)?;
    api::parse_file_uri(&reply).ok_or_else(|| "the video model did not keep the file".into())
}

// --- Proxy de visionnage ----------------------------------------------------------------

/// Clé du cache : un média par son empreinte, le brouillon par une empreinte de sa séquence.
pub fn cache_key(source: &VideoSource, project: &Project) -> Result<String, String> {
    Ok(match source {
        VideoSource::Media { media, from, to } => {
            let asset = asset_of(project, media)?;
            format!("m:{}:{}-{}", asset.fingerprint, from.0, to.0)
        }
        VideoSource::Render { project, from, to } => {
            let text = serde_json::to_string(project.as_ref()).map_err(|e| e.to_string())?;
            format!("r:{:016x}:{}-{}", fnv1a(&text), from.0, to.0)
        }
    })
}

/// Empreinte FNV-1a 64 bits, stable d'une version de Rust à l'autre (le cache est un fichier).
fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn asset_of<'a>(project: &'a Project, media: &str) -> Result<&'a MediaAsset, String> {
    project
        .media
        .iter()
        .find(|m| m.id.0 == media)
        .ok_or_else(|| format!("unknown media {media}"))
}

/// Plage vérifiée : dans l'ordre, non vide, 30 min au plus.
fn checked_range(from: Flicks, to: Flicks) -> Result<ExportRange, String> {
    if to <= from || from < Flicks::ZERO {
        return Err("the range must have an end after its start".into());
    }
    if (to - from).as_seconds_f64() > MAX_RANGE_S {
        return Err("the range is longer than 30 minutes: ask for a shorter one".into());
    }
    Ok(ExportRange {
        start: from,
        end: to,
    })
}

/// Projet d'un seul extrait : le média posé seul, de `from` à `to`, sur une séquence à sa taille.
pub fn media_project(asset: &MediaAsset, from: Flicks, to: Flicks) -> Result<Project, String> {
    let info = asset
        .info
        .clone()
        .ok_or("this media is not analysed yet: try again in a moment")?;
    if info.kind == MediaKind::Image {
        return Err("the video model watches videos, not still images: use look_media".into());
    }
    let to = to.min(info.duration);
    checked_range(from, to)?;
    let empty = Project::new(ProjectId("video".into()), SequenceId("s".into()));
    let audio_only = !info.has_video();
    let mut commands = vec![
        Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: asset.id.clone(),
                path: asset.path.clone(),
                fingerprint: asset.fingerprint.clone(),
            }],
        }),
        Command::SetMediaInfo(SetMediaInfo {
            media: asset.id.clone(),
            info: info.clone(),
        }),
    ];
    if !audio_only {
        commands.push(Command::SetSequenceSettings(SetSequenceSettings {
            width: Some(info.width.max(2)),
            height: Some(info.height.max(2)),
            fps: Some(info.fps),
            auto_settings: Some(false),
            conform: None,
            micro_fades: None,
        }));
    }
    commands.push(Command::AddClip(AddClip {
        id: ClipId("extract".into()),
        media: MediaId(asset.id.0.clone()),
        track: TrackId(if audio_only { "s.a1" } else { "s.v1" }.into()),
        at: Flicks::ZERO,
        source_in: Some(from),
        duration: Some(to - from),
        mode: None,
    }));
    let tx = Transaction {
        label: "video proxy".into(),
        origin: Origin::User,
        commands,
    };
    apply_transaction(&empty, &tx)
        .map(|r| r.project)
        .map_err(|e| e.to_string())
}

/// Exporte le proxy de `source` dans `path` (MP4 480p, mono). Bloquant.
pub fn make_proxy(source: &VideoSource, project: &Project, path: &Path) -> Result<(), String> {
    match source {
        VideoSource::Media { media, from, to } => {
            let extract = media_project(asset_of(project, media)?, *from, *to)?;
            let duration = extract
                .active()
                .map(|s| s.duration())
                .ok_or("no sequence")?;
            let range = checked_range(Flicks::ZERO, duration)?;
            bench_render::export_range(&extract, path, range, &VIDEO_PROXY)
        }
        VideoSource::Render { project, from, to } => {
            let duration = project
                .active()
                .map(|s| s.duration())
                .ok_or("no active sequence")?;
            let range = checked_range(*from, (*to).min(duration))?;
            bench_render::export_range(project, path, range, &VIDEO_PROXY)
        }
    }
}

/// `AppHost::ask_video` : droit `video` du compte, proxy, envoi, appel. `project` = le projet
/// de l'hôte (pour trouver le média d'une source `Media`).
pub fn ask(
    app: &tauri::AppHandle,
    project: &Project,
    ask: &VideoAsk,
    demand_id: Option<&str>,
) -> Result<VideoAnswer, String> {
    if !crate::account::video_allowed() {
        return Err(UNAVAILABLE.to_string());
    }
    let (config, session) = crate::account::signed_in_config().ok_or(UNAVAILABLE)?;
    let dir = crate::paths::data_dir(app)?.join("video-model");
    let key = cache_key(&ask.source, project)?;
    let request = Request {
        config: &config,
        token: &session.access_token,
        demand_id,
        allowed: true,
        key: &key,
        now: unix_now(),
    };
    let make = || -> Result<PathBuf, String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("proxy-{}.mp4", editor_core::ids::new_id()));
        make_proxy(&ask.source, project, &path).inspect_err(|_| {
            let _ = std::fs::remove_file(&path);
        })?;
        Ok(path)
    };
    let cache = UriCache::new(dir.join("files.json"));
    let started = std::time::Instant::now();
    let result = ask_with(&HttpVideoNet, &cache, &request, ask, &make);
    match &result {
        Ok(answer) => tracing::info!(
            ms = started.elapsed().as_millis() as u64,
            usd = answer.usd,
            "modèle vidéo"
        ),
        Err(e) => tracing::warn!(error = %e, "modèle vidéo en échec"),
    }
    result
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

// --- Réseau réel ------------------------------------------------------------------------

/// Le réseau de l'app (ureq). Délais longs : Gemini répond en 13 à 45 s, avec replis.
pub struct HttpVideoNet;

fn agent(timeout_s: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_s)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

impl VideoNet for HttpVideoNet {
    fn api(&self, request: &ApiRequest) -> Result<(u16, Value), String> {
        if request.method != Method::Post {
            return Err("only POST requests are sent to the video routes".into());
        }
        let mut call = agent(240).post(&request.url);
        for (name, value) in &request.headers {
            call = call.header(name, value);
        }
        let mut response = call
            .send_json(request.body.clone().unwrap_or(Value::Null))
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let body: Value = response.body_mut().read_json().unwrap_or(Value::Null);
        Ok((status, body))
    }

    fn put_file(&self, upload_url: &str, path: &Path) -> Result<Value, String> {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        let mut reader = std::io::BufReader::new(file);
        // Envoi en une fois de la session en reprise : longueur annoncée, offset 0, finalisé.
        let mut response = agent(900)
            .post(upload_url)
            .header("content-length", len.to_string())
            .header("x-goog-upload-offset", "0")
            .header("x-goog-upload-command", "upload, finalize")
            .send(ureq::SendBody::from_reader(&mut reader))
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(format!("the video upload answered {status}"));
        }
        response.body_mut().read_json().map_err(|e| e.to_string())
    }

    fn wait(&self, seconds: u64) {
        std::thread::sleep(Duration::from_secs(seconds));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_ai::video::VideoSource;
    use serde_json::json;
    use std::cell::RefCell;

    /// Réseau simulé : réponses de l'API dans l'ordre, journal des appels.
    struct FakeNet {
        answers: RefCell<Vec<(u16, Value)>>,
        calls: RefCell<Vec<String>>,
        files: RefCell<u32>,
    }

    impl FakeNet {
        fn new(answers: Vec<(u16, Value)>) -> FakeNet {
            FakeNet {
                answers: RefCell::new(answers),
                calls: RefCell::new(Vec::new()),
                files: RefCell::new(0),
            }
        }
    }

    impl VideoNet for FakeNet {
        fn api(&self, request: &ApiRequest) -> Result<(u16, Value), String> {
            self.calls.borrow_mut().push(request.url.clone());
            let mut answers = self.answers.borrow_mut();
            if answers.is_empty() {
                return Err("no more answers".into());
            }
            Ok(answers.remove(0))
        }

        fn put_file(&self, _url: &str, _path: &Path) -> Result<Value, String> {
            *self.files.borrow_mut() += 1;
            let n = *self.files.borrow();
            Ok(
                json!({ "file": { "uri": format!("https://generativelanguage.googleapis.com/v1beta/files/f{n}") } }),
            )
        }

        fn wait(&self, _seconds: u64) {}
    }

    fn config() -> AuthConfig {
        AuthConfig {
            supabase_url: "https://x.supabase.co".into(),
            anon_key: "anon".into(),
            api_url: "https://genez.app/api".into(),
        }
    }

    fn ask() -> VideoAsk {
        VideoAsk {
            source: VideoSource::Media {
                media: "m".into(),
                from: Flicks::ZERO,
                to: Flicks::from_seconds(10),
            },
            prompt: "List the shots.".into(),
            schema: json!({ "type": "object" }),
            fps: 1.0,
        }
    }

    fn upload_ok() -> (u16, Value) {
        (
            200,
            json!({ "upload_url": "https://generativelanguage.googleapis.com/upload/v1beta/files?upload_id=u" }),
        )
    }

    fn answer() -> (u16, Value) {
        (
            200,
            json!({ "json": { "shots": [1] }, "cost_usd_micros": 39_000 }),
        )
    }

    /// Un dossier neuf par test, et un « proxy » qui y écrit quelques octets.
    fn setup(name: &str) -> (PathBuf, UriCache) {
        let dir = std::env::temp_dir().join(format!(
            "bobine-video-{name}-{}",
            editor_core::ids::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = UriCache::new(dir.join("video-files.json"));
        (dir, cache)
    }

    fn proxy_in(dir: &Path) -> impl Fn() -> Result<PathBuf, String> + '_ {
        move || {
            let path = dir.join("proxy.mp4");
            std::fs::write(&path, b"mp4").map_err(|e| e.to_string())?;
            Ok(path)
        }
    }

    fn request<'a>(config: &'a AuthConfig, allowed: bool, now: i64) -> Request<'a> {
        Request {
            config,
            token: "jwt",
            demand_id: Some("d-1"),
            allowed,
            key: "m:abc:0-10",
            now,
        }
    }

    #[test]
    fn without_the_video_right_nothing_is_encoded_nor_sent() {
        let (dir, cache) = setup("refus");
        let net = FakeNet::new(vec![]);
        let config = config();
        let made = RefCell::new(false);
        let result = ask_with(&net, &cache, &request(&config, false, 0), &ask(), &|| {
            *made.borrow_mut() = true;
            Err("never".into())
        });
        assert_eq!(result, Err(UNAVAILABLE.to_string()));
        assert!(!*made.borrow());
        assert!(net.calls.borrow().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_extract_is_uploaded_once_then_its_uri_is_reused_for_47_hours() {
        let (dir, cache) = setup("cache");
        let config = config();
        let net = FakeNet::new(vec![upload_ok(), answer(), answer(), upload_ok(), answer()]);
        let first = ask_with(
            &net,
            &cache,
            &request(&config, true, 1000),
            &ask(),
            &proxy_in(&dir),
        );
        assert_eq!(
            first,
            Ok(VideoAnswer {
                json: json!({ "shots": [1] }),
                usd: 0.039
            })
        );
        // Le proxy temporaire est effacé après l'envoi.
        assert!(!dir.join("proxy.mp4").exists());
        // Même plage une heure plus tard : aucun envoi.
        ask_with(
            &net,
            &cache,
            &request(&config, true, 4600),
            &ask(),
            &proxy_in(&dir),
        )
        .unwrap();
        assert_eq!(*net.files.borrow(), 1);
        // Après 47 h : renvoyé.
        let later = 1000 + URI_LIFETIME_S;
        ask_with(
            &net,
            &cache,
            &request(&config, true, later),
            &ask(),
            &proxy_in(&dir),
        )
        .unwrap();
        assert_eq!(*net.files.borrow(), 2);
        let calls = net.calls.borrow();
        assert!(calls[0].ends_with("/video/upload"));
        assert!(calls[1].ends_with("/video/generate"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_still_processing_is_asked_again_and_a_lost_file_is_sent_again() {
        let (dir, cache) = setup("reprise");
        let config = config();
        let processing = (
            409,
            json!({ "error": { "code": "file_processing", "retry_after": 3 } }),
        );
        let gone = (404, json!({ "error": { "code": "not_found" } }));
        let net = FakeNet::new(vec![upload_ok(), processing, gone, upload_ok(), answer()]);
        let result = ask_with(
            &net,
            &cache,
            &request(&config, true, 0),
            &ask(),
            &proxy_in(&dir),
        );
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(*net.files.borrow(), 2);
        assert_eq!(
            cache.get("m:abc:0-10", 0).as_deref(),
            Some("https://generativelanguage.googleapis.com/v1beta/files/f2")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_withdrawn_consent_on_the_server_sends_bob_back_to_local_work() {
        let (dir, cache) = setup("retrait");
        let config = config();
        let refused = (
            403,
            json!({ "error": { "code": "video_consent_required" } }),
        );
        let net = FakeNet::new(vec![refused]);
        let result = ask_with(
            &net,
            &cache,
            &request(&config, true, 0),
            &ask(),
            &proxy_in(&dir),
        );
        assert_eq!(result, Err(UNAVAILABLE.to_string()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_extract_of_a_media_is_posed_alone_on_a_sequence_of_its_size() {
        let info = editor_core::model::MediaInfo {
            kind: MediaKind::Video,
            duration: Flicks::from_seconds(60),
            width: 1080,
            height: 1920,
            fps: editor_core::Rational::new_unchecked(30, 1),
            audio_streams: 1,
        };
        let asset = MediaAsset {
            id: MediaId("m".into()),
            path: "/rushes/a.mp4".into(),
            fingerprint: "abc".into(),
            info: Some(info),
            ranges: Vec::new(),
            vector: None,
            composition: None,
        };
        let project =
            media_project(&asset, Flicks::from_seconds(10), Flicks::from_seconds(25)).unwrap();
        let sequence = project.active().unwrap();
        assert_eq!((sequence.width, sequence.height), (1080, 1920));
        assert_eq!(sequence.duration(), Flicks::from_seconds(15));
        // Le son part avec l'image : sans lui, le modèle ne relève aucune phrase.
        let audio = sequence
            .tracks
            .iter()
            .filter(|t| t.kind == editor_core::model::TrackKind::Audio)
            .map(|t| t.clips.len())
            .sum::<usize>();
        assert_eq!(audio, 1, "{:?}", sequence.tracks);
        // Une plage à l'envers ou au-delà de 30 min est refusée avant tout encodage.
        assert!(media_project(&asset, Flicks::from_seconds(25), Flicks::from_seconds(10)).is_err());
    }
}
