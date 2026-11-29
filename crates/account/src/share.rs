//! Stockage cloud des exports et liens de partage (`docs/compte/partage.md` §4) : requêtes vers
//! `/share/*` de l'API Bobine (construites ici, envoyées par l'app avec le jeton du compte),
//! lecture des réponses et refus en codes stables. Le serveur décide des offres, quotas et
//! tailles : l'app relaie et vérifie seulement ce qui entre dans une URL ou un fichier.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;

use crate::auth::{ApiRequest, AuthConfig, Method};
use crate::gpu::{api_code, is_transfer_url, request, trim, whole};
use crate::plan::Plan;

/// Numéros de parts demandés en un appel à `/parts` (§4).
pub const MAX_PARTS_PER_CALL: usize = 100;
/// Limites d'un envoi multipart R2 (S3) : 10 000 parts, de 5 Mio à 5 Gio (la dernière peut être
/// plus petite).
pub const MAX_PARTS: u64 = 10_000;
pub const MIN_PART_SIZE: u64 = 5 * 1024 * 1024;
pub const MAX_PART_SIZE: u64 = 5 * 1024 * 1024 * 1024;
const MAX_NAME: usize = 200;

/// Pourquoi une action du partage a échoué. Code stable, traduit côté UI (`share.errors.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ShareErrorCode {
    /// Ce build n'a pas de services de compte.
    NotConfigured,
    SignedOut,
    /// Offre Gratuite : le partage demande une offre payante (`403 plan`).
    Plan,
    /// Fichier plus gros que ce que permet l'offre (`413 too_large`).
    TooLarge,
    /// Stockage plein (`507 quota`, avec `used` et `limit`).
    Quota,
    /// Plus de lien actif possible (`409 links_limit`).
    LinksLimit,
    /// Le compte n'a pas donné l'accord (`403 consent_required`) : l'app ouvre la page de l'accord.
    ConsentRequired,
    NotFound,
    /// Réglage refusé avant l'envoi (adresse, mot de passe, date) ou fichier illisible.
    Invalid,
    Network,
    Cancelled,
    /// Service de partage pas prêt côté serveur (`503`).
    Unavailable,
    Refused,
    Server,
}

/// Un échec du partage. `used` et `limit` (octets) pour `quota`, `limit` pour `too_large`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ShareError {
    pub code: ShareErrorCode,
    pub used: Option<u64>,
    pub limit: Option<u64>,
    pub detail: String,
}

impl ShareError {
    pub fn new(code: ShareErrorCode, detail: impl Into<String>) -> ShareError {
        ShareError {
            code,
            used: None,
            limit: None,
            detail: detail.into(),
        }
    }
}

fn bad(what: &str) -> ShareError {
    ShareError::new(
        ShareErrorCode::Server,
        format!("unexpected response: {what}"),
    )
}

fn invalid(what: &str) -> ShareError {
    ShareError::new(ShareErrorCode::Invalid, what)
}

/// Id donné par le serveur (fichier, lien, envoi) : il entre dans une URL, on le borne.
pub fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn checked_id(id: &str) -> Result<&str, ShareError> {
    if is_id(id) {
        Ok(id)
    } else {
        Err(invalid("invalid id"))
    }
}

// --- Fichiers ------------------------------------------------------------------------------

/// Ce que l'app déclare d'un export à l'envoi (`POST /share/files`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ShareFileInfo {
    pub name: String,
    pub bytes: u64,
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    /// Cadence de l'export (29,97 = 30000/1001), revérifiée par le runner à 5 % près.
    pub fps: f64,
}

/// Nom affiché d'un fichier : sans caractère de contrôle, 200 caractères au plus.
pub fn clean_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME)
        .collect();
    let clean = clean.trim().to_owned();
    if clean.is_empty() {
        "video".to_owned()
    } else {
        clean
    }
}

/// `POST /share/files` : le serveur vérifie offre, quota et taille, puis ouvre l'envoi.
pub fn create_file(config: &AuthConfig, token: &str, info: &ShareFileInfo) -> ApiRequest {
    request(
        Method::Post,
        format!("{}/share/files", trim(&config.api_url)),
        token,
        Some(json!({
            "name": clean_name(&info.name),
            "bytes": info.bytes,
            "duration_ms": info.duration_ms,
            "width": info.width,
            "height": info.height,
            "fps": info.fps,
            // §9 : le fichier envoyé EST la version web (faite par l'app), avec son affiche.
            "web_ready": true,
        })),
    )
}

/// `POST /share/files/:id/parts` `{ numbers }` (100 numéros au plus).
pub fn request_parts(
    config: &AuthConfig,
    token: &str,
    file_id: &str,
    numbers: &[u32],
) -> Result<ApiRequest, ShareError> {
    if numbers.is_empty() || numbers.len() > MAX_PARTS_PER_CALL {
        return Err(invalid("1 to 100 part numbers per call"));
    }
    Ok(request(
        Method::Post,
        format!(
            "{}/share/files/{}/parts",
            trim(&config.api_url),
            checked_id(file_id)?
        ),
        token,
        Some(json!({ "numbers": numbers })),
    ))
}

/// `POST /share/files/:id/complete` `{ parts: [{ number, etag }] }`, parts dans l'ordre.
pub fn complete(
    config: &AuthConfig,
    token: &str,
    file_id: &str,
    parts: &[(u32, String)],
) -> Result<ApiRequest, ShareError> {
    let mut sorted = parts.to_vec();
    sorted.sort_by_key(|(number, _)| *number);
    let list: Vec<Value> = sorted
        .iter()
        .map(|(number, etag)| json!({ "number": number, "etag": etag }))
        .collect();
    Ok(request(
        Method::Post,
        format!(
            "{}/share/files/{}/complete",
            trim(&config.api_url),
            checked_id(file_id)?
        ),
        token,
        Some(json!({ "parts": list })),
    ))
}

/// `DELETE /share/files/:id/upload` : abandon d'un envoi (multipart annulé).
pub fn abort_upload(
    config: &AuthConfig,
    token: &str,
    file_id: &str,
) -> Result<ApiRequest, ShareError> {
    Ok(request(
        Method::Delete,
        format!(
            "{}/share/files/{}/upload",
            trim(&config.api_url),
            checked_id(file_id)?
        ),
        token,
        None,
    ))
}

/// Réponse de `POST /share/files`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadStart {
    pub file_id: String,
    pub part_size: u64,
    pub upload_id: String,
    /// PUT signé de l'affiche JPEG (§9), absent d'un serveur plus ancien.
    pub poster_url: Option<String>,
}

pub fn parse_upload_start(body: &Value, bytes: u64) -> Result<UploadStart, ShareError> {
    let text = |name: &str| body.get(name).and_then(Value::as_str).filter(|v| is_id(v));
    let file_id = text("file_id").ok_or_else(|| bad("invalid file_id"))?;
    // L'id d'envoi R2 est long et opaque : le serveur le garde, l'app ne le met dans aucune URL.
    let upload_id = body
        .get("upload_id")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty() && v.len() <= 1024)
        .ok_or_else(|| bad("invalid upload_id"))?;
    let part_size = whole(body, "part_size")
        .filter(|s| (MIN_PART_SIZE..=MAX_PART_SIZE).contains(s))
        .ok_or_else(|| bad("invalid part_size"))?;
    if part_count(bytes, part_size) > MAX_PARTS {
        return Err(bad("too many parts"));
    }
    Ok(UploadStart {
        file_id: file_id.to_owned(),
        part_size,
        upload_id: upload_id.to_owned(),
        poster_url: body
            .get("poster_url")
            .and_then(Value::as_str)
            .filter(|u| u.len() <= 4096 && is_transfer_url(u))
            .map(str::to_owned),
    })
}

/// Nombre de parts d'un fichier (au moins une, même vide).
pub fn part_count(bytes: u64, part_size: u64) -> u64 {
    bytes.div_ceil(part_size.max(1)).max(1)
}

/// Début et longueur de la part `number` (comptée à partir de 1).
pub fn part_range(number: u32, bytes: u64, part_size: u64) -> (u64, u64) {
    let start = u64::from(number.saturating_sub(1)) * part_size;
    let len = bytes.saturating_sub(start).min(part_size);
    (start, len)
}

/// Réponse de `/parts` : `{ urls: { "1": "…" } }`. Seuls les numéros demandés, avec une URL
/// signée sûre, sont gardés ; il en manque un : réponse refusée.
pub fn parse_part_urls(body: &Value, asked: &[u32]) -> Result<Vec<(u32, String)>, ShareError> {
    let urls = body
        .get("urls")
        .and_then(Value::as_object)
        .ok_or_else(|| bad("missing urls"))?;
    asked
        .iter()
        .map(|number| {
            urls.get(&number.to_string())
                .and_then(Value::as_str)
                .filter(|u| is_transfer_url(u))
                .map(|u| (*number, u.to_owned()))
                .ok_or_else(|| bad("missing part url"))
        })
        .collect()
}

/// ETag rendu par R2 après une part : gardé tel quel (guillemets compris) pour `/complete`.
pub fn clean_etag(etag: &str) -> Option<String> {
    let ok = !etag.is_empty() && etag.len() <= 200 && !etag.chars().any(char::is_control);
    ok.then(|| etag.to_owned())
}

// --- État d'un fichier et place restante ---------------------------------------------------

/// Où en est la version web d'un fichier (§8) : envoi pas fini, préparation par le runner,
/// prête à regarder, ou échec (envoi abandonné compris).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ShareWebState {
    Uploading,
    Pending,
    Ready,
    Failed,
}

/// `GET /share/files/:id` : le fichier seul, même forme qu'une ligne de la liste (§8).
pub fn file_status(
    config: &AuthConfig,
    token: &str,
    file_id: &str,
) -> Result<ApiRequest, ShareError> {
    Ok(request(
        Method::Get,
        format!(
            "{}/share/files/{}",
            trim(&config.api_url),
            checked_id(file_id)?
        ),
        token,
        None,
    ))
}

/// Lit `web` d'un fichier ; un état inconnu (serveur plus récent) est refusé.
pub fn parse_web_state(body: &Value) -> Result<ShareWebState, ShareError> {
    let web = body.get("web").and_then(Value::as_str);
    match web {
        Some("uploading") => Ok(ShareWebState::Uploading),
        Some("pending") => Ok(ShareWebState::Pending),
        Some("ready") => Ok(ShareWebState::Ready),
        Some("failed") => Ok(ShareWebState::Failed),
        _ => Err(bad("invalid web state")),
    }
}

/// `GET /share/files` : on n'en lit que les compteurs (stockage et liens).
pub fn list_files(config: &AuthConfig, token: &str) -> ApiRequest {
    request(
        Method::Get,
        format!("{}/share/files", trim(&config.api_url)),
        token,
        None,
    )
}

/// Stockage et liens du compte (octets ; `links_limit` à `None` = sans limite).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShareSpace {
    pub used: u64,
    pub limit: u64,
    pub links_active: u64,
    pub links_limit: Option<u64>,
}

pub fn parse_space(body: &Value) -> Result<ShareSpace, ShareError> {
    let count = |name: &str| whole(body, name).ok_or_else(|| bad(name));
    let links_limit = match body.get("links_limit") {
        None | Some(Value::Null) => None,
        Some(_) => Some(count("links_limit")?),
    };
    Ok(ShareSpace {
        used: count("used")?,
        limit: count("limit")?,
        links_active: count("links_active")?,
        links_limit,
    })
}

const GB: u64 = 1_000_000_000;

/// Taille permise d'un fichier selon l'offre (§2, en Go décimaux comme le serveur).
pub fn max_file_bytes(plan: Plan) -> u64 {
    match plan {
        Plan::Free => 0,
        Plan::Starter => 10 * GB,
        Plan::Pro | Plan::Founder | Plan::Team => 20 * GB,
    }
}

/// Refus prévisible AVANT un rendu à partager (§8) : offre, taille estimée, stockage, liens.
/// Mêmes codes et compteurs que les refus du serveur, pour le même texte côté UI.
pub fn refusal_before(plan: Plan, space: &ShareSpace, bytes: u64) -> Option<ShareError> {
    if plan == Plan::Free || space.limit == 0 {
        return Some(ShareError::new(ShareErrorCode::Plan, "plan"));
    }
    let max = max_file_bytes(plan);
    if bytes > max {
        return Some(ShareError {
            limit: Some(max),
            ..ShareError::new(ShareErrorCode::TooLarge, "estimated size")
        });
    }
    if space.used.saturating_add(bytes) > space.limit {
        return Some(ShareError {
            used: Some(space.used),
            limit: Some(space.limit),
            ..ShareError::new(ShareErrorCode::Quota, "estimated size")
        });
    }
    if space
        .links_limit
        .is_some_and(|max| space.links_active >= max)
    {
        return Some(ShareError::new(ShareErrorCode::LinksLimit, "links"));
    }
    None
}

// --- Lien ----------------------------------------------------------------------------------

/// Date ISO 8601 (`2026-12-29T10:00:00.000Z`) : seulement chiffres et séparateurs.
fn is_iso_date(text: &str) -> bool {
    text.len() >= 10
        && text.len() <= 40
        && text.as_bytes()[..4].iter().all(u8::is_ascii_digit)
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | ':' | 'T' | 'Z' | '.' | '+'))
}

/// `POST /share/links` avec les réglages proposés (§4) : expiration donnée (30 jours côté UI),
/// pas de mot de passe ni de liste d'adresses, téléchargement interdit, filigrane. Les régler
/// se fait sur le site (`genez.app/dashboard`).
pub fn create_link(
    config: &AuthConfig,
    token: &str,
    file_id: &str,
    expires_at: &str,
) -> Result<ApiRequest, ShareError> {
    if !is_iso_date(expires_at) {
        return Err(invalid("invalid expiry date"));
    }
    Ok(request(
        Method::Post,
        format!("{}/share/links", trim(&config.api_url)),
        token,
        Some(json!({
            "file_id": checked_id(file_id)?,
            "expires_at": expires_at,
            "password": null,
            "emails": [],
            "download": false,
            "watermark": true,
        })),
    ))
}

/// Réponse de `POST /share/links`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct CreatedLink {
    pub id: String,
    pub slug: String,
    /// `https://genez.app/v/<slug>`.
    pub url: String,
}

pub fn parse_created_link(body: &Value) -> Result<CreatedLink, ShareError> {
    let text = |name: &str| body.get(name).and_then(Value::as_str).filter(|v| is_id(v));
    let id = text("id").ok_or_else(|| bad("invalid link id"))?;
    let slug = text("slug").ok_or_else(|| bad("invalid slug"))?;
    let url = body
        .get("url")
        .and_then(Value::as_str)
        .filter(|u| u.len() <= 2048 && is_transfer_url(u))
        .ok_or_else(|| bad("invalid link url"))?;
    Ok(CreatedLink {
        id: id.to_owned(),
        slug: slug.to_owned(),
        url: url.to_owned(),
    })
}

// --- Refus ---------------------------------------------------------------------------------

/// Refus d'une réponse HTTP hors 2xx, en code stable pour l'UI (§4).
pub fn refusal(status: u16, body: &Value) -> ShareError {
    let api = api_code(body);
    let detail = crate::auth::error_message(body);
    let code = match status {
        401 => ShareErrorCode::SignedOut,
        403 if matches!(api.as_deref(), Some("plan" | "plan_required")) => ShareErrorCode::Plan,
        403 if api.as_deref() == Some("consent_required") => ShareErrorCode::ConsentRequired,
        404 => ShareErrorCode::NotFound,
        409 if api.as_deref() == Some("links_limit") => ShareErrorCode::LinksLimit,
        413 => ShareErrorCode::TooLarge,
        507 => ShareErrorCode::Quota,
        400 | 422 => ShareErrorCode::Invalid,
        400..=499 => ShareErrorCode::Refused,
        503 => ShareErrorCode::Unavailable,
        _ => ShareErrorCode::Server,
    };
    // `used` et `limit` à la racine ou dans `error`.
    let counter =
        |name: &str| whole(body, name).or_else(|| body.get("error").and_then(|e| whole(e, name)));
    let quota = code == ShareErrorCode::Quota;
    let large = code == ShareErrorCode::TooLarge;
    ShareError {
        code,
        used: if quota { counter("used") } else { None },
        limit: if quota || large {
            counter("limit")
        } else {
            None
        },
        detail,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use pretty_assertions::assert_eq;
    const MB: u64 = 1024 * 1024;

    fn config() -> AuthConfig {
        AuthConfig {
            supabase_url: "https://proj.supabase.co".into(),
            anon_key: "anon".into(),
            api_url: "https://genez.app/api/".into(),
        }
    }

    #[test]
    fn file_requests_carry_the_account_token_and_the_documented_routes() {
        let info = ShareFileInfo {
            name: "Fin\u{7}.mp4".into(),
            bytes: 200 * MB,
            duration_ms: 61_000,
            width: 1920,
            height: 1080,
            fps: 25.0,
        };
        let r = create_file(&config(), "acc", &info);
        assert_eq!(
            (r.method, r.url.as_str()),
            (Method::Post, "https://genez.app/api/share/files")
        );
        assert!(
            r.headers
                .contains(&("authorization".into(), "Bearer acc".into()))
        );
        assert_eq!(
            r.body.unwrap(),
            json!({ "name": "Fin.mp4", "bytes": 200 * MB, "duration_ms": 61_000,
                    "width": 1920, "height": 1080, "fps": 25.0, "web_ready": true })
        );
        let r = request_parts(&config(), "acc", "f1", &[1, 2, 3]).unwrap();
        assert_eq!(r.url, "https://genez.app/api/share/files/f1/parts");
        assert_eq!(r.body.unwrap(), json!({ "numbers": [1, 2, 3] }));
        let r = complete(
            &config(),
            "acc",
            "f1",
            &[(2, "\"b\"".into()), (1, "\"a\"".into())],
        )
        .unwrap();
        assert_eq!(r.url, "https://genez.app/api/share/files/f1/complete");
        assert_eq!(
            r.body.unwrap(),
            json!({ "parts": [{ "number": 1, "etag": "\"a\"" }, { "number": 2, "etag": "\"b\"" }] })
        );
        let r = abort_upload(&config(), "acc", "f1").unwrap();
        assert_eq!(
            (r.method, r.url.as_str()),
            (
                Method::Delete,
                "https://genez.app/api/share/files/f1/upload"
            )
        );
    }

    #[test]
    fn ids_that_could_escape_the_url_are_refused_before_sending() {
        assert!(abort_upload(&config(), "acc", "../users").is_err());
        assert!(request_parts(&config(), "acc", "f 1", &[1]).is_err());
        assert!(create_link(&config(), "acc", "", "2026-12-29T10:00:00.000Z").is_err());
        assert!(request_parts(&config(), "acc", "f1", &[]).is_err());
        let many: Vec<u32> = (1..=101).collect();
        assert!(request_parts(&config(), "acc", "f1", &many).is_err());
    }
    #[test]
    fn an_upload_is_cut_in_parts_of_the_server_size_with_a_shorter_last_one() {
        let size = 64 * MB;
        assert_eq!(part_count(0, size), 1);
        assert_eq!(part_count(size, size), 1);
        assert_eq!(part_count(size + 1, size), 2);
        let total = 150 * MB;
        assert_eq!(part_range(1, total, size), (0, size));
        assert_eq!(part_range(3, total, size), (128 * MB, 22 * MB));
    }

    #[test]
    fn an_upload_start_needs_a_safe_file_id_and_a_part_size_r2_accepts() {
        let ok = parse_upload_start(
            &json!({ "file_id": "f_1", "part_size": 64 * MB, "upload_id": "2~abc/def" }),
            1000 * MB,
        )
        .unwrap();
        assert_eq!((ok.file_id.as_str(), ok.part_size), ("f_1", 64 * MB));
        assert_eq!(ok.poster_url, None);
        let with_poster = |url: &str| {
            parse_upload_start(
                &json!({ "file_id": "f", "part_size": 64 * MB, "upload_id": "u", "poster_url": url }),
                MB,
            )
            .unwrap()
            .poster_url
        };
        assert_eq!(
            with_poster("https://r2.example/poster.jpg?sig").as_deref(),
            Some("https://r2.example/poster.jpg?sig")
        );
        // Une affiche qui irait ailleurs qu'en HTTPS est ignorée.
        assert_eq!(with_poster("file:///etc/passwd"), None);
        for body in [
            json!({ "file_id": "../x", "part_size": 64 * MB, "upload_id": "u" }),
            json!({ "file_id": "f", "part_size": 1024, "upload_id": "u" }),
            json!({ "file_id": "f", "part_size": 64 * MB }),
        ] {
            assert!(parse_upload_start(&body, MB).is_err(), "{body}");
        }
        // 10 001 parts de 5 Mio : au-delà de la limite de R2.
        assert!(
            parse_upload_start(
                &json!({ "file_id": "f", "part_size": 5 * MB, "upload_id": "u" }),
                10_001 * 5 * MB,
            )
            .is_err()
        );
    }

    #[test]
    fn part_urls_must_be_signed_https_urls_for_every_asked_number() {
        let body = json!({ "urls": { "1": "https://r2.example/p1?sig", "2": "https://r2.example/p2", "9": "https://x" } });
        assert_eq!(
            parse_part_urls(&body, &[1, 2]).unwrap(),
            vec![
                (1, "https://r2.example/p1?sig".to_owned()),
                (2, "https://r2.example/p2".to_owned())
            ]
        );
        assert!(parse_part_urls(&body, &[1, 3]).is_err());
        assert!(parse_part_urls(&json!({ "urls": { "1": "file:///etc/passwd" } }), &[1]).is_err());
        assert_eq!(clean_etag("\"abc\"").as_deref(), Some("\"abc\""));
        assert_eq!(clean_etag("a\nb"), None);
    }

    #[test]
    fn a_new_link_takes_the_proposed_settings() {
        let r = create_link(&config(), "acc", "f1", "2026-12-29T10:00:00.000Z").unwrap();
        assert_eq!(
            (r.method, r.url.as_str()),
            (Method::Post, "https://genez.app/api/share/links")
        );
        assert_eq!(
            r.body.unwrap(),
            json!({ "file_id": "f1", "expires_at": "2026-12-29T10:00:00.000Z", "password": null,
                    "emails": [], "download": false, "watermark": true })
        );
        assert_eq!(
            create_link(&config(), "acc", "f1", "demain")
                .unwrap_err()
                .code,
            ShareErrorCode::Invalid
        );
    }

    #[test]
    fn the_web_version_state_is_read_from_the_single_file_route() {
        let r = file_status(&config(), "acc", "f1").unwrap();
        assert_eq!(
            (r.method, r.url.as_str()),
            (Method::Get, "https://genez.app/api/share/files/f1")
        );
        assert!(file_status(&config(), "acc", "../f").is_err());
        let state = |web: &str| parse_web_state(&json!({ "id": "f1", "web": web }));
        assert_eq!(state("uploading").unwrap(), ShareWebState::Uploading);
        assert_eq!(state("pending").unwrap(), ShareWebState::Pending);
        assert_eq!(state("ready").unwrap(), ShareWebState::Ready);
        assert_eq!(state("failed").unwrap(), ShareWebState::Failed);
        assert!(state("later").is_err());
        assert!(parse_web_state(&json!({})).is_err());
    }

    #[test]
    fn storage_and_links_are_read_from_the_file_list_with_no_link_limit_as_null() {
        let r = list_files(&config(), "acc");
        assert_eq!(
            (r.method, r.url.as_str()),
            (Method::Get, "https://genez.app/api/share/files")
        );
        let space = parse_space(&json!({ "used": 5, "limit": 10, "links_active": 2,
                                          "links_limit": null, "files": [] }))
        .unwrap();
        assert_eq!(space.links_limit, None);
        let space =
            parse_space(&json!({ "used": 5, "limit": 10, "links_active": 2, "links_limit": 3 }))
                .unwrap();
        assert_eq!(space.links_limit, Some(3));
        assert!(parse_space(&json!({ "used": 5 })).is_err());
    }

    #[test]
    fn a_render_to_share_is_refused_before_it_starts_when_the_server_would_refuse_it() {
        let space = ShareSpace {
            used: 9 * GB,
            limit: 10 * GB,
            links_active: 1,
            links_limit: Some(3),
        };
        let code = |plan, space: &ShareSpace, bytes| refusal_before(plan, space, bytes);
        assert_eq!(
            code(Plan::Free, &space, 1).unwrap().code,
            ShareErrorCode::Plan
        );
        let large = code(Plan::Starter, &space, 11 * GB).unwrap();
        assert_eq!(
            (large.code, large.limit),
            (ShareErrorCode::TooLarge, Some(10 * GB))
        );
        let full = code(Plan::Starter, &space, 2 * GB).unwrap();
        assert_eq!(
            (full.code, full.used, full.limit),
            (ShareErrorCode::Quota, Some(9 * GB), Some(10 * GB))
        );
        assert_eq!(code(Plan::Starter, &space, GB / 2), None);
        let no_link = ShareSpace {
            links_active: 3,
            ..space
        };
        assert_eq!(
            code(Plan::Starter, &no_link, 1).unwrap().code,
            ShareErrorCode::LinksLimit
        );
        let pro = ShareSpace {
            used: 0,
            limit: 200 * GB,
            links_active: 40,
            links_limit: None,
        };
        assert_eq!(code(Plan::Pro, &pro, 15 * GB), None);
    }

    #[test]
    fn a_created_link_needs_an_https_url() {
        let ok = parse_created_link(
            &json!({ "id": "l1", "slug": "s1", "url": "https://genez.app/v/s1" }),
        )
        .unwrap();
        assert_eq!(ok.url, "https://genez.app/v/s1");
        assert!(
            parse_created_link(
                &json!({ "id": "l1", "slug": "s1", "url": "http://evil.example/v" })
            )
            .is_err()
        );
    }

    #[test]
    fn api_refusals_become_stable_codes_with_the_quota_counters() {
        let err = |status, body: Value| refusal(status, &body);
        assert_eq!(
            err(403, json!({ "error": { "code": "plan" } })).code,
            ShareErrorCode::Plan
        );
        let large = err(
            413,
            json!({ "error": { "code": "too_large", "limit": 10 } }),
        );
        assert_eq!(
            (large.code, large.limit),
            (ShareErrorCode::TooLarge, Some(10))
        );
        let quota = err(
            507,
            json!({ "error": { "code": "quota" }, "used": 9, "limit": 10 }),
        );
        assert_eq!(
            (quota.code, quota.used, quota.limit),
            (ShareErrorCode::Quota, Some(9), Some(10))
        );
        let nested = err(
            507,
            json!({ "error": { "code": "quota", "used": 1, "limit": 2 } }),
        );
        assert_eq!((nested.used, nested.limit), (Some(1), Some(2)));
        assert_eq!(
            err(409, json!({ "error": { "code": "links_limit" } })).code,
            ShareErrorCode::LinksLimit
        );
        assert_eq!(err(409, json!({})).code, ShareErrorCode::Refused);
        assert_eq!(err(401, json!({})).code, ShareErrorCode::SignedOut);
        assert_eq!(
            err(
                403,
                json!({ "error": { "code": "consent_required", "message": "accept" } })
            )
            .code,
            ShareErrorCode::ConsentRequired
        );
        assert_eq!(err(503, json!({})).code, ShareErrorCode::Unavailable);
        assert_eq!(err(500, json!({})).code, ShareErrorCode::Server);
        assert_eq!(err(403, json!({ "error": "nope" })).used, None);
    }
}
