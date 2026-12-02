//! Médias libres trouvés en ligne (2026-12-01) : l'hôte de Bob et du MCP cherche par l'API du
//! site (`GET /media/search`, session du compte), télécharge un résultat dans
//! `<données>/found-media` par `editor_ai::found::download` (hôtes des sources, taille et type
//! vérifiés), le sonde par `editor_media` et garde son crédit à côté
//! (`<empreinte>.credit.json`). Bloquant : thread de l'agent ou du serveur MCP, jamais l'UI.

use crate::account;
use editor_ai::found::{self, FetchedMedia, FindRequest, FoundKind, FoundMedia, Reply};
use editor_ai::llm::ToolImage;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::AppHandle;

/// Plus grand côté d'un aperçu montré à Bob (JPEG de quelques Ko).
const PREVIEW_SIDE: u32 = 256;

/// `<données>/found-media` : fichiers téléchargés et leurs crédits.
fn dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::paths::data_dir(app)?.join("found-media"))
}

/// Recherche par l'API du site. Sans compte connecté : refusée avec un message pour Bob.
pub fn search(request: &FindRequest) -> Result<Vec<FoundMedia>, String> {
    let (config, session) = account::signed_in_config()
        .ok_or("searching media online needs a signed-in Bobine account")?;
    let api = editor_account::media::search(
        &config,
        &session.access_token,
        &request.query,
        request.kind.as_str(),
        request.orientation.as_deref(),
    );
    let body = account::send(&api).map_err(|e| format!("media search failed: {}", e.detail))?;
    Ok(found::parse_results(&body, request.kind))
}

/// Un GET qui ne suit pas les redirections (`found::download` vérifie chacune).
fn get(url: &str) -> Result<Reply, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .https_only(true)
        .max_redirects(0)
        .build()
        .new_agent();
    let response = agent.get(url).call().map_err(|e| e.to_string())?;
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let location = header("location");
    let content_type = header("content-type");
    let content_length = header("content-length").and_then(|v| v.parse::<u64>().ok());
    Ok(Reply {
        status: response.status().as_u16(),
        location,
        content_type,
        content_length,
        body: Box::new(response.into_body().into_reader()),
    })
}

/// Télécharge, sonde et garde le crédit d'un résultat.
pub fn fetch(app: &AppHandle, item: &FoundMedia) -> Result<FetchedMedia, String> {
    fetch_into(&dir(app)?, item)
}

/// `fetch` dans le dossier `dir` (le banc de Bob s'en sert sans l'app).
pub fn fetch_into(dir: &Path, item: &FoundMedia) -> Result<FetchedMedia, String> {
    let dir = dir.to_path_buf();
    let path = found::download(&item.file_url, item.kind, &dir, &get)?;
    let fingerprint = editor_media::fingerprint(&path).map_err(|e| e.to_string())?;
    // Sondé par le chemin sûr (`open_input` : fichier local régulier, protocole `file` seul).
    let info = editor_media::probe(&path)
        .map_err(|e| format!("the downloaded file cannot be read: {e}"))?
        .to_media_info();
    let expected = match item.kind {
        FoundKind::Photo => editor_core::model::MediaKind::Image,
        FoundKind::Video => editor_core::model::MediaKind::Video,
        FoundKind::Audio => editor_core::model::MediaKind::Audio,
    };
    if info.kind != expected {
        let _ = std::fs::remove_file(&path);
        return Err(format!(
            "the downloaded file is not a {}",
            item.kind.as_str()
        ));
    }
    found::write_credit(&dir, &fingerprint, item)?;
    Ok(FetchedMedia {
        path: path.to_string_lossy().into_owned(),
        fingerprint,
        info,
    })
}

/// Le crédit gardé à côté d'un fichier trouvé en ligne.
pub fn credit(app: &AppHandle, fingerprint: &str) -> Option<FoundMedia> {
    found::read_credit(&dir(app).ok()?, fingerprint)
}

/// Aperçus des résultats (images ; vidéos : leur vignette ; sons : aucun).
pub fn previews(app: &AppHandle, items: &[FoundMedia]) -> Vec<Option<ToolImage>> {
    let Ok(dir) = dir(app) else {
        return vec![None; items.len()];
    };
    previews_into(&dir, items)
}

/// `previews` avec le dossier `dir` (le banc de Bob s'en sert sans l'app).
pub fn previews_into(dir: &Path, items: &[FoundMedia]) -> Vec<Option<ToolImage>> {
    let dir = dir.join("previews");
    items
        .iter()
        .map(|item| {
            if item.kind == FoundKind::Audio {
                return None;
            }
            preview(&dir, item)
                .inspect_err(|e| tracing::debug!(error = %e, id = %item.id, "aperçu indisponible"))
                .ok()
        })
        .collect()
}

fn preview(dir: &Path, item: &FoundMedia) -> Result<ToolImage, String> {
    let path = found::download(&item.preview_url, FoundKind::Photo, dir, &get)?;
    let decoded = editor_media::decode_still_rgba(&path).map_err(|e| e.to_string());
    // L'aperçu ne sert qu'une fois.
    let _ = std::fs::remove_file(&path);
    let image = decoded?;
    let (width, height) = editor_ai::look::image_size((image.width, image.height), PREVIEW_SIDE);
    let image = crate::look::on_grey(editor_media::scale_rgba(&image, width, height));
    let jpeg = editor_media::jpeg_from_rgba(&image.data, image.width, image.height)
        .map_err(|e| e.to_string())?;
    Ok(ToolImage::jpeg(image.width & !1, image.height & !1, &jpeg))
}
