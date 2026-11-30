//! Rendu cloud des plugins (`docs/plugins/cloud-gpu.md` §5.1 et §5.2) : validation de `op` et
//! `params`, requêtes vers `/gpu/*` de l'API Bobine (construites ici, envoyées par l'app avec le
//! jeton du compte) et lecture des réponses, refus compris. Le serveur décide des crédits, des
//! offres et des plafonds : l'app ne fait que relayer.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;

use crate::auth::{ApiRequest, AuthConfig, Method};

/// Plafonds du serveur (§5.2), revérifiés par lui et par le runner : l'app les applique avant
/// d'envoyer quoi que ce soit.
pub const MAX_DURATION_MS: u64 = 10 * 60 * 1000;
pub const MAX_SOURCE_WIDTH: u32 = 4096;
pub const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Largeur visée la plus grande de `scaline.upscale`.
pub const MAX_UPSCALE_WIDTH: u32 = 3840;
/// Cadence visée la plus haute de `scaline.interpolate` (`mode: "fps"`).
pub const MAX_TARGET_FPS: f64 = 240.0;

/// Raisons connues d'un rendu cloud indisponible (`available: false`).
pub const REASONS: [&str; 10] = [
    "signed_out",
    "no_credits",
    "too_long",
    "too_large",
    "offline",
    "plan",
    // §7 et accord du compte (SDK 0.8.1).
    "consent",
    "too_many_jobs",
    "too_many_cancels",
    "daily_budget",
];

/// Ce que l'app déclare du clip (le runner le revérifie, 5 % de tolérance).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GpuSource {
    pub width: u32,
    pub height: u32,
    /// Images par seconde (nombre décimal : 29,97 = 30000/1001).
    pub fps: f64,
    pub duration_ms: u64,
}

/// Un refus, avec un code stable rendu tel quel au plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuRefusal {
    pub code: String,
    pub message: String,
    /// `too_many_jobs`, `too_many_cancels` : secondes avant de réessayer (§7).
    pub retry_after: Option<u32>,
}

impl GpuRefusal {
    pub fn new(code: &str, message: impl Into<String>) -> GpuRefusal {
        GpuRefusal {
            code: code.to_owned(),
            message: message.into(),
            retry_after: None,
        }
    }
}

fn invalid(message: &str) -> GpuRefusal {
    GpuRefusal::new("invalid_params", message)
}

/// Valide `op` et `params` (table du §5.1) et renvoie les paramètres NETTOYÉS : seuls les champs
/// connus sont gardés, rien d'autre ne part au serveur.
pub fn check_op(op: &str, params: &Value) -> Result<Value, GpuRefusal> {
    let p = params
        .as_object()
        .ok_or_else(|| invalid("params must be an object"))?;
    let text = |name: &str| p.get(name).and_then(Value::as_str);
    let mut clean = Map::new();
    match op {
        "scaline.upscale" => {
            let model = text("model")
                .filter(|m| matches!(*m, "photo" | "animation"))
                .ok_or_else(|| invalid(r#"model is "photo" or "animation""#))?;
            let width = p
                .get("width")
                .and_then(Value::as_u64)
                .filter(|w| (2..=u64::from(MAX_UPSCALE_WIDTH)).contains(w))
                .ok_or_else(|| invalid("width is a whole number of pixels, 3840 at most"))?;
            clean.insert("model".into(), json!(model));
            clean.insert("width".into(), json!(width));
        }
        "scaline.interpolate" => {
            match text("mode") {
                Some("fps") => {
                    let fps = p
                        .get("target_fps")
                        .and_then(Value::as_f64)
                        .filter(|f| f.is_finite() && *f > 0.0 && *f <= MAX_TARGET_FPS)
                        .ok_or_else(|| invalid("target_fps is a frame rate, 240 at most"))?;
                    clean.insert("mode".into(), json!("fps"));
                    clean.insert("target_fps".into(), json!(fps));
                }
                Some("slowmo") => {
                    let factor = p
                        .get("factor")
                        .and_then(Value::as_u64)
                        .filter(|f| matches!(f, 2 | 4 | 8))
                        .ok_or_else(|| invalid("factor is 2, 4 or 8"))?;
                    clean.insert("mode".into(), json!("slowmo"));
                    clean.insert("factor".into(), json!(factor));
                }
                _ => return Err(invalid(r#"mode is "fps" or "slowmo""#)),
            }
            for flag in ["dedupe", "cuts"] {
                match p.get(flag) {
                    None | Some(Value::Null) => {}
                    Some(Value::Bool(b)) => {
                        clean.insert(flag.into(), json!(b));
                    }
                    Some(_) => return Err(invalid("dedupe and cuts are true or false")),
                }
            }
        }
        "smoothine.blur" => {
            let shutter = p
                .get("shutter_s")
                .and_then(Value::as_f64)
                .filter(|s| s.is_finite() && *s > 0.0 && *s <= 1.0)
                .ok_or_else(|| invalid("shutter_s is a duration in seconds, 1 at most"))?;
            let quality = text("quality")
                .filter(|q| matches!(*q, "fast" | "fine"))
                .ok_or_else(|| invalid(r#"quality is "fast" or "fine""#))?;
            clean.insert("shutter_s".into(), json!(shutter));
            clean.insert("quality".into(), json!(quality));
        }
        _ => return Err(GpuRefusal::new("unknown_op", format!("unknown op `{op}`"))),
    }
    Ok(Value::Object(clean))
}

/// Raison de refus que l'app connaît AVANT d'appeler le serveur (plafonds du §5.2).
pub fn local_limit(source: &GpuSource) -> Option<&'static str> {
    if source.duration_ms > MAX_DURATION_MS {
        Some("too_long")
    } else if source.width > MAX_SOURCE_WIDTH || source.height > MAX_SOURCE_WIDTH {
        Some("too_large")
    } else {
        None
    }
}

/// Id de tâche donné par le serveur : il entre dans une URL, on le borne.
pub fn is_job_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// URL signée d'envoi ou de téléchargement : HTTPS, ou HTTP local (API de développement).
pub fn is_transfer_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://127.0.0.1"))
        .or_else(|| url.strip_prefix("http://localhost"))
    else {
        return false;
    };
    !rest.is_empty() && !url.contains(char::is_whitespace)
}

pub(crate) fn trim(url: &str) -> &str {
    url.trim_end_matches('/')
}

fn bearer(token: &str) -> Vec<(String, String)> {
    vec![
        ("authorization".into(), format!("Bearer {token}")),
        ("content-type".into(), "application/json".into()),
    ]
}

pub(crate) fn request(method: Method, url: String, token: &str, body: Option<Value>) -> ApiRequest {
    ApiRequest {
        method,
        url,
        headers: bearer(token),
        body,
    }
}

/// `POST /gpu/estimate` `{ op, params, source }`.
pub fn estimate(
    config: &AuthConfig,
    token: &str,
    op: &str,
    params: &Value,
    source: &GpuSource,
) -> ApiRequest {
    request(
        Method::Post,
        format!("{}/gpu/estimate", trim(&config.api_url)),
        token,
        Some(json!({ "op": op, "params": params, "source": source })),
    )
}

/// `POST /gpu/jobs` : même corps plus `bytes` (réserve les crédits). `billed_ms` : durée du clip dans le fichier
/// envoyé (recopié depuis l'image clé qui précède) ; le serveur facture sur elle, comme l'estimation.
pub fn create_job(
    config: &AuthConfig,
    token: &str,
    op: &str,
    params: &Value,
    source: &GpuSource,
    billed_ms: u64,
    bytes: u64,
) -> ApiRequest {
    let mut declared = json!(source);
    declared["billed_ms"] = json!(billed_ms.clamp(1, source.duration_ms.max(1)));
    request(
        Method::Post,
        format!("{}/gpu/jobs", trim(&config.api_url)),
        token,
        Some(json!({ "op": op, "params": params, "source": declared, "bytes": bytes })),
    )
}

/// `POST /gpu/jobs/:id/uploaded` : le fichier est envoyé, la tâche part en file.
pub fn uploaded(config: &AuthConfig, token: &str, job: &str) -> ApiRequest {
    request(
        Method::Post,
        format!("{}/gpu/jobs/{job}/uploaded", trim(&config.api_url)),
        token,
        Some(json!({})),
    )
}

/// `GET /gpu/jobs/:id` : état de la tâche.
pub fn job_status(config: &AuthConfig, token: &str, job: &str) -> ApiRequest {
    request(
        Method::Get,
        format!("{}/gpu/jobs/{job}", trim(&config.api_url)),
        token,
        None,
    )
}

/// `DELETE /gpu/jobs/:id` : annule (remboursé si le calcul n'a pas commencé).
pub fn cancel_job(config: &AuthConfig, token: &str, job: &str) -> ApiRequest {
    request(
        Method::Delete,
        format!("{}/gpu/jobs/{job}", trim(&config.api_url)),
        token,
        None,
    )
}

/// Réponse de `/gpu/estimate`.
#[derive(Debug, Clone, PartialEq)]
pub struct Estimate {
    pub credits: u32,
    pub credits_left: i32,
    pub eta_s: u32,
    pub allowed: bool,
    pub reason: Option<String>,
    /// Crédits débités au moins dès qu'une machine est demandée, même annulée (§7).
    pub min_credits: Option<u32>,
    /// `too_many_jobs`, `too_many_cancels` : secondes avant de réessayer.
    pub retry_after: Option<u32>,
}

pub(crate) fn whole(body: &Value, name: &str) -> Option<u64> {
    let v = body.get(name)?;
    v.as_u64().or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map(|f| f.ceil() as u64)
    })
}

fn small(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Code d'erreur sûr (minuscules, chiffres, `_`) : il est rendu au plugin tel quel.
fn safe_code(code: &str) -> Option<String> {
    let ok = !code.is_empty()
        && code.len() <= 40
        && code
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    ok.then(|| code.to_owned())
}

fn bad(what: &str) -> GpuRefusal {
    GpuRefusal::new("server", format!("unexpected response: {what}"))
}

pub fn parse_estimate(body: &Value) -> Result<Estimate, GpuRefusal> {
    let allowed = body
        .get("allowed")
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing allowed"))?;
    let credits_left = body
        .get("credits_left")
        .and_then(Value::as_i64)
        .map(|v| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
        .unwrap_or(0);
    let reason = body
        .get("reason")
        .and_then(Value::as_str)
        .and_then(safe_code)
        .or_else(|| (!allowed).then(|| "plan".to_owned()));
    // Pause du jour (§7) : `reason: "offline"` détaillé par `details.reason: "daily_budget"`.
    let detail = body
        .get("details")
        .and_then(|d| d.get("reason"))
        .and_then(Value::as_str);
    let reason = match (reason.as_deref(), detail) {
        (Some("offline"), Some("daily_budget")) => Some("daily_budget".to_owned()),
        _ => reason,
    };
    Ok(Estimate {
        credits: small(whole(body, "credits").unwrap_or(0)),
        credits_left,
        eta_s: small(whole(body, "eta_s").unwrap_or(0)),
        allowed,
        reason: if allowed { None } else { reason },
        min_credits: whole(body, "min_credits").map(small),
        retry_after: whole(body, "retry_after").map(small),
    })
}

/// Réponse de `POST /gpu/jobs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedJob {
    pub job_id: String,
    pub credits: u32,
    pub upload_url: String,
}

pub fn parse_created_job(body: &Value) -> Result<CreatedJob, GpuRefusal> {
    let job_id = body
        .get("job_id")
        .and_then(Value::as_str)
        .filter(|id| is_job_id(id))
        .ok_or_else(|| bad("invalid job_id"))?;
    let upload_url = body
        .get("upload_url")
        .and_then(Value::as_str)
        .filter(|u| is_transfer_url(u))
        .ok_or_else(|| bad("invalid upload_url"))?;
    Ok(CreatedJob {
        job_id: job_id.to_owned(),
        credits: small(whole(body, "credits").unwrap_or(0)),
        upload_url: upload_url.to_owned(),
    })
}

/// États d'une tâche (`GET /gpu/jobs/:id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Uploading,
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JobStatus {
    pub state: JobState,
    /// 0 à 1.
    pub progress: f64,
    pub eta_s: Option<u32>,
    pub download_url: Option<String>,
    /// Code d'erreur sûr d'une tâche échouée.
    pub error: Option<String>,
    /// Crédits de la tâche : prix annoncé pendant le calcul, débit final ensuite (0 = rien débité).
    pub credits: Option<u32>,
    /// Entrée dans la file d'attente (ISO 8601), pour dire depuis quand on attend une machine.
    pub queued_since: Option<String>,
}

pub fn parse_job_status(body: &Value) -> Result<JobStatus, GpuRefusal> {
    let state = match body.get("status").and_then(Value::as_str) {
        Some("uploading") => JobState::Uploading,
        Some("queued") => JobState::Queued,
        Some("running") => JobState::Running,
        Some("done") => JobState::Done,
        Some("failed") => JobState::Failed,
        Some("cancelled") => JobState::Cancelled,
        _ => return Err(bad("unknown status")),
    };
    let progress = body
        .get("progress")
        .and_then(Value::as_f64)
        .filter(|p| p.is_finite())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    let download_url = body
        .get("download_url")
        .and_then(Value::as_str)
        .filter(|u| is_transfer_url(u))
        .map(str::to_owned);
    if state == JobState::Done && download_url.is_none() {
        return Err(bad("done without download_url"));
    }
    let error = match body.get("error") {
        Some(Value::String(code)) => safe_code(code),
        Some(Value::Object(e)) => e.get("code").and_then(Value::as_str).and_then(safe_code),
        _ => None,
    };
    Ok(JobStatus {
        state,
        progress,
        eta_s: whole(body, "eta_s").map(small),
        credits: whole(body, "credits").map(small),
        download_url,
        error,
        queued_since: body
            .get("queued_since")
            .and_then(Value::as_str)
            .filter(|t| {
                t.len() <= 40
                    && t.chars().all(|c| {
                        c.is_ascii_digit() || matches!(c, '-' | ':' | 'T' | 'Z' | '.' | '+')
                    })
            })
            .map(str::to_owned),
    })
}

/// Code de l'API Bobine : `{"error": {"code": "…"}}`, `{"error": "…"}` ou `{"code": "…"}`.
pub(crate) fn api_code(body: &Value) -> Option<String> {
    let code = match body.get("error") {
        Some(Value::Object(e)) => e.get("code").and_then(Value::as_str),
        Some(Value::String(code)) => Some(code.as_str()),
        _ => body.get("code").and_then(Value::as_str),
    };
    code.and_then(safe_code)
}

/// Refus d'une réponse HTTP hors 2xx (§5.2), en code stable pour le plugin.
pub fn refusal(status: u16, body: &Value) -> GpuRefusal {
    let api = api_code(body);
    let message = crate::auth::error_message(body);
    // Champs d'un refus au même niveau que `code` (`{ error: { code, message, retry_after } }`).
    let field = |name: &str| {
        body.get("error")
            .filter(|e| e.is_object())
            .and_then(|e| e.get(name))
            .or_else(|| body.get(name))
    };
    let detail = field("reason")
        .or_else(|| field("details").and_then(|d| d.get("reason")))
        .and_then(Value::as_str);
    let code = match status {
        401 => "signed_out".to_owned(),
        403 if api.as_deref() == Some("consent_required") => "consent_required".to_owned(),
        429 => api.unwrap_or_else(|| "too_many_jobs".to_owned()),
        503 if detail == Some("daily_budget") => "daily_budget".to_owned(),
        403 if api.as_deref() == Some("plan_required") || api.as_deref() == Some("plan") => {
            "plan".to_owned()
        }
        402 => "no_credits".to_owned(),
        409 => "busy".to_owned(),
        413 => match api.as_deref() {
            Some("too_large") => "too_large".to_owned(),
            _ => "too_long".to_owned(),
        },
        404 => "unknown_job".to_owned(),
        400..=499 => api.unwrap_or_else(|| "refused".to_owned()),
        // Service GPU pas configuré (`503 gpu_unavailable`) ou injoignable.
        503 => "offline".to_owned(),
        _ => "server".to_owned(),
    };
    let retry_after = field("retry_after")
        .and_then(|v| {
            v.as_u64().or_else(|| {
                v.as_f64()
                    .filter(|f| f.is_finite() && *f >= 0.0)
                    .map(|f| f.ceil() as u64)
            })
        })
        .map(small);
    GpuRefusal {
        code,
        message,
        retry_after,
    }
}

/// La raison d'un estimé indisponible pour un refus (`signed_out`, `no_credits`…) : une raison
/// connue, sinon `None` (l'erreur est rendue telle quelle).
pub fn reason_of(refusal: &GpuRefusal) -> Option<&'static str> {
    // Accord manquant : l'estimation le dit `consent` (SDK 0.8.1).
    if refusal.code == "consent_required" {
        return Some("consent");
    }
    REASONS.iter().copied().find(|r| *r == refusal.code)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use pretty_assertions::assert_eq;

    fn config() -> AuthConfig {
        AuthConfig {
            supabase_url: "https://proj.supabase.co".into(),
            anon_key: "anon".into(),
            api_url: "https://genez.app/api/".into(),
        }
    }

    fn source() -> GpuSource {
        GpuSource {
            width: 1920,
            height: 1080,
            fps: 30.0,
            duration_ms: 4000,
        }
    }

    #[test]
    fn known_ops_keep_only_their_documented_params() {
        let clean = check_op(
            "scaline.upscale",
            &json!({ "model": "photo", "width": 3840, "secret": "x" }),
        )
        .unwrap();
        assert_eq!(clean, json!({ "model": "photo", "width": 3840 }));
        let clean = check_op(
            "scaline.interpolate",
            &json!({ "mode": "slowmo", "factor": 4, "dedupe": true }),
        )
        .unwrap();
        assert_eq!(
            clean,
            json!({ "mode": "slowmo", "factor": 4, "dedupe": true })
        );
        let clean = check_op(
            "scaline.interpolate",
            &json!({ "mode": "fps", "target_fps": 59.94, "cuts": false }),
        )
        .unwrap();
        assert_eq!(
            clean,
            json!({ "mode": "fps", "target_fps": 59.94, "cuts": false })
        );
        let clean = check_op(
            "smoothine.blur",
            &json!({ "shutter_s": 0.02, "quality": "fine" }),
        )
        .unwrap();
        assert_eq!(clean, json!({ "shutter_s": 0.02, "quality": "fine" }));
    }

    #[test]
    fn out_of_range_params_and_unknown_ops_are_refused() {
        for (op, params) in [
            (
                "scaline.upscale",
                json!({ "model": "photo", "width": 7680 }),
            ),
            (
                "scaline.upscale",
                json!({ "model": "anime", "width": 1920 }),
            ),
            (
                "scaline.interpolate",
                json!({ "mode": "slowmo", "factor": 3 }),
            ),
            (
                "scaline.interpolate",
                json!({ "mode": "fps", "target_fps": 1000 }),
            ),
            (
                "scaline.interpolate",
                json!({ "mode": "fps", "target_fps": 60, "dedupe": "yes" }),
            ),
            (
                "smoothine.blur",
                json!({ "shutter_s": 0, "quality": "fast" }),
            ),
            (
                "smoothine.blur",
                json!({ "shutter_s": 0.01, "quality": "best" }),
            ),
            ("scaline.upscale", json!("photo")),
        ] {
            assert_eq!(
                check_op(op, &params).unwrap_err().code,
                "invalid_params",
                "{op} {params}"
            );
        }
        assert_eq!(
            check_op("rm.rf", &json!({})).unwrap_err().code,
            "unknown_op"
        );
    }

    #[test]
    fn server_limits_are_applied_before_any_call() {
        assert_eq!(local_limit(&source()), None);
        let long = GpuSource {
            duration_ms: MAX_DURATION_MS + 1,
            ..source()
        };
        assert_eq!(local_limit(&long), Some("too_long"));
        let wide = GpuSource {
            width: 5120,
            ..source()
        };
        assert_eq!(local_limit(&wide), Some("too_large"));
    }

    #[test]
    fn requests_carry_the_account_token_and_the_documented_routes() {
        let params = json!({ "model": "photo", "width": 3840 });
        let r = estimate(&config(), "acc", "scaline.upscale", &params, &source());
        assert_eq!(r.method, Method::Post);
        assert_eq!(r.url, "https://genez.app/api/gpu/estimate");
        assert!(
            r.headers
                .contains(&("authorization".into(), "Bearer acc".into()))
        );
        assert_eq!(
            r.body.unwrap(),
            json!({ "op": "scaline.upscale", "params": params,
                    "source": { "width": 1920, "height": 1080, "fps": 30.0, "duration_ms": 4000 } })
        );
        let r = create_job(
            &config(),
            "acc",
            "scaline.upscale",
            &params,
            &source(),
            3000,
            1234,
        );
        assert_eq!(r.url, "https://genez.app/api/gpu/jobs");
        let body = r.body.unwrap();
        assert_eq!(body["bytes"], json!(1234));
        // Facturé sur le clip (3 s), le fichier recopié depuis l'image clé dure 4 s.
        assert_eq!(body["source"]["billed_ms"], json!(3000));
        assert_eq!(body["source"]["duration_ms"], json!(4000));
        assert_eq!(
            uploaded(&config(), "acc", "j1").url,
            "https://genez.app/api/gpu/jobs/j1/uploaded"
        );
        let r = job_status(&config(), "acc", "j1");
        assert_eq!(
            (r.method, r.url.as_str()),
            (Method::Get, "https://genez.app/api/gpu/jobs/j1")
        );
        let r = cancel_job(&config(), "acc", "j1");
        assert_eq!(r.method, Method::Delete);
    }

    #[test]
    fn a_refused_estimate_keeps_the_server_reason() {
        let e = parse_estimate(&json!({
            "credits": 120, "credits_left": -10, "eta_s": 90, "allowed": false, "reason": "plan"
        }))
        .unwrap();
        assert_eq!(
            e,
            Estimate {
                credits: 120,
                credits_left: -10,
                eta_s: 90,
                allowed: false,
                reason: Some("plan".into()),
                min_credits: None,
                retry_after: None,
            }
        );
        let ok = parse_estimate(
            &json!({ "credits": 5, "credits_left": 400, "eta_s": 12, "allowed": true }),
        )
        .unwrap();
        assert_eq!(ok.reason, None);
        assert!(parse_estimate(&json!({ "credits": 5 })).is_err());
    }

    #[test]
    fn the_cost_guards_and_the_missing_agreement_become_stable_reasons() {
        // Estimation : minimum facturé, attente avant de relancer, pause du jour.
        let e = parse_estimate(&json!({ "credits": 40, "credits_left": 100, "eta_s": 60,
            "allowed": false, "reason": "too_many_jobs", "min_credits": 3, "retry_after": 1200 }))
        .unwrap();
        assert_eq!(
            (e.reason.as_deref(), e.min_credits, e.retry_after),
            (Some("too_many_jobs"), Some(3), Some(1200))
        );
        let pause = parse_estimate(&json!({ "allowed": false, "reason": "offline",
            "details": { "reason": "daily_budget" } }))
        .unwrap();
        assert_eq!(pause.reason.as_deref(), Some("daily_budget"));
        // Démarrage : refus de l'API au format `{ error: { code, message, …champs } }`.
        let consent = refusal(
            403,
            &json!({ "error": { "code": "consent_required", "message": "accept" } }),
        );
        assert_eq!(consent.code, "consent_required");
        assert_eq!(reason_of(&consent), Some("consent"));
        let busy = refusal(
            429,
            &json!({ "error": { "code": "too_many_cancels", "message": "slow down", "retry_after": 600 } }),
        );
        assert_eq!(
            (busy.code.as_str(), busy.retry_after),
            ("too_many_cancels", Some(600))
        );
        assert_eq!(reason_of(&busy), Some("too_many_cancels"));
        let day = refusal(
            503,
            &json!({ "error": { "code": "gpu_unavailable", "message": "paused", "reason": "daily_budget" } }),
        );
        assert_eq!(day.code, "daily_budget");
        assert_eq!(
            refusal(503, &json!({ "error": { "code": "gpu_unavailable" } })).code,
            "offline"
        );
        // Suivi : entrée dans la file, pour le temps d'attente.
        let queued = parse_job_status(&json!({ "status": "queued", "progress": 0,
            "queued_since": "2026-11-29T21:00:00.000Z" }))
        .unwrap();
        assert_eq!(
            queued.queued_since.as_deref(),
            Some("2026-11-29T21:00:00.000Z")
        );
        let odd =
            parse_job_status(&json!({ "status": "queued", "queued_since": "<script>" })).unwrap();
        assert_eq!(odd.queued_since, None);
    }
    #[test]
    fn a_created_job_needs_a_safe_id_and_a_signed_https_url() {
        let job = parse_created_job(&json!({
            "job_id": "gpu_123", "credits": 240, "upload_url": "https://r2.example/put?sig=1"
        }))
        .unwrap();
        assert_eq!(job.job_id, "gpu_123");
        assert!(
            parse_created_job(&json!({ "job_id": "../x", "upload_url": "https://r2/x" })).is_err()
        );
        assert!(
            parse_created_job(&json!({ "job_id": "j", "upload_url": "file:///etc/passwd" }))
                .is_err()
        );
        assert!(is_transfer_url("http://127.0.0.1:8787/r2/x"));
        assert!(!is_transfer_url("http://r2.example/x"));
    }

    #[test]
    fn job_statuses_are_read_with_bounded_progress() {
        let s = parse_job_status(&json!({ "status": "running", "progress": 1.7, "eta_s": 30 }))
            .unwrap();
        assert_eq!(
            (s.state, s.progress, s.eta_s),
            (JobState::Running, 1.0, Some(30))
        );
        let s = parse_job_status(
            &json!({ "status": "failed", "error": { "code": "declared_mismatch" } }),
        )
        .unwrap();
        assert_eq!(s.error.as_deref(), Some("declared_mismatch"));
        let s = parse_job_status(&json!({ "status": "done", "credits": 238, "download_url": "https://r2.example/out.mp4" }))
            .unwrap();
        assert_eq!(s.credits, Some(238));
        assert!(parse_job_status(&json!({ "status": "done" })).is_err());
        assert!(parse_job_status(&json!({ "status": "lost" })).is_err());
    }

    #[test]
    fn api_errors_become_stable_codes_for_the_plugin() {
        let code = |status, body: Value| refusal(status, &body).code;
        assert_eq!(
            code(402, json!({ "error": { "code": "no_credits" } })),
            "no_credits"
        );
        assert_eq!(code(409, json!({ "error": "busy" })), "busy");
        assert_eq!(
            code(413, json!({ "error": { "code": "too_large" } })),
            "too_large"
        );
        assert_eq!(code(413, json!({})), "too_long");
        assert_eq!(code(401, json!({})), "signed_out");
        assert_eq!(code(403, json!({ "error": { "code": "plan" } })), "plan");
        assert_eq!(code(403, json!({ "error": "Bad Thing!" })), "refused");
        assert_eq!(code(502, json!({})), "server");
        assert_eq!(
            code(403, json!({ "error": { "code": "plan_required" } })),
            "plan"
        );
        assert_eq!(
            code(503, json!({ "error": { "code": "gpu_unavailable" } })),
            "offline"
        );
        assert_eq!(reason_of(&refusal(402, &json!({}))), Some("no_credits"));
        assert_eq!(reason_of(&refusal(409, &json!({}))), None);
    }
}
