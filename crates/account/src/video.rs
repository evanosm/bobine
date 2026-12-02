//! Modèle vidéo de Bob (Bob v2, 2026-12-01) : requêtes vers l'API du site (contrat
//! `genez-suite-web/src/server/api/CONTRACT.md`, « Modèle vidéo de Bob »). Le site ouvre une
//! session d'envoi chez Google (Files API de Gemini, la clé reste sur le serveur), l'app y dépose
//! le MP4, puis le site appelle Gemini et décompte les crédits. Ici : construire et relire, sans
//! réseau ; l'app envoie.

use serde_json::{Value, json};

use crate::auth::{ApiRequest, AuthConfig, Method};
use crate::gpu::{api_code, is_transfer_url, request, trim};

/// Taille maximale d'un fichier envoyé (même plafond que le serveur).
pub const MAX_VIDEO_BYTES: u64 = 300 * 1024 * 1024;

/// `POST /video/upload { bytes, mime_type }` : ouvre une session d'envoi chez Google.
pub fn upload(config: &AuthConfig, token: &str, bytes: u64) -> ApiRequest {
    request(
        Method::Post,
        format!("{}/video/upload", trim(&config.api_url)),
        token,
        Some(json!({ "bytes": bytes, "mime_type": "video/mp4" })),
    )
}

/// Ce que demande `POST /video/generate`.
#[derive(Debug, Clone, PartialEq)]
pub struct Generate<'a> {
    pub file_uri: &'a str,
    pub prompt: &'a str,
    pub schema: &'a Value,
    pub fps: f64,
    /// Plage lue dans le fichier, en secondes (le fichier est déjà l'extrait : `None` = tout).
    pub start_s: Option<f64>,
    pub end_s: Option<f64>,
    /// Identifiant de la demande de Bob (`x-bobine-demand-id`) : crédits arrondis une fois.
    pub demand_id: Option<&'a str>,
}

/// `POST /video/generate`.
pub fn generate(config: &AuthConfig, token: &str, ask: &Generate) -> ApiRequest {
    let mut body = json!({
        "file_uri": ask.file_uri,
        "mime_type": "video/mp4",
        "prompt": ask.prompt,
        "schema": ask.schema,
        "fps": ask.fps,
    });
    if let Some(start) = ask.start_s {
        body["start_s"] = json!(start);
    }
    if let Some(end) = ask.end_s {
        body["end_s"] = json!(end);
    }
    let mut built = request(
        Method::Post,
        format!("{}/video/generate", trim(&config.api_url)),
        token,
        Some(body),
    );
    if let Some(id) = ask.demand_id {
        built
            .headers
            .push(("x-bobine-demand-id".into(), id.to_string()));
    }
    built
}

/// L'URL de la session d'envoi rendue par `/video/upload` ; `None` si elle manque ou n'est pas
/// une adresse HTTPS (jamais d'envoi ailleurs).
pub fn parse_upload_url(body: &Value) -> Option<String> {
    let url = body.get("upload_url")?.as_str()?;
    (url.starts_with("https://") && is_transfer_url(url)).then(|| url.to_string())
}

/// L'URI du fichier dans la réponse de Google à l'envoi (`{ file: { uri } }`).
pub fn parse_file_uri(body: &Value) -> Option<String> {
    let uri = body.get("file")?.get("uri")?.as_str()?;
    uri.starts_with("https://").then(|| uri.to_string())
}

/// La réponse de `/video/generate` : le JSON du modèle (`None` s'il était illisible), son coût
/// réel en dollars et les crédits de la demande.
#[derive(Debug, Clone, PartialEq)]
pub struct Generated {
    pub json: Option<Value>,
    pub usd: f64,
    pub demand_credits: Option<u32>,
}

pub fn parse_generated(body: &Value) -> Generated {
    let micros = body
        .get("cost_usd_micros")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Generated {
        json: body.get("json").filter(|v| !v.is_null()).cloned(),
        usd: micros as f64 / 1_000_000.0,
        demand_credits: body
            .get("bobine")
            .and_then(|b| b.get("demand_credits"))
            .and_then(Value::as_u64)
            .map(|n| n as u32),
    }
}

/// Ce qu'une réponse hors 2xx demande à l'app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Pas d'accord vidéo sur le compte (`403 video_consent_required`).
    Consent,
    /// Fichier encore en traitement chez Google : réessayer après `retry_after` secondes.
    Processing { retry_after: u64 },
    /// Fichier effacé ou inconnu (plus de 48 h) : le renvoyer.
    Gone,
    /// Plus de crédits (`402`).
    Credits,
    /// Autre refus ou panne : le message pour Bob.
    Other(String),
}

pub fn refusal(status: u16, body: &Value) -> Refusal {
    let code = api_code(body).unwrap_or_default();
    match (status, code.as_str()) {
        (403, "video_consent_required") => Refusal::Consent,
        (409, "file_processing") => Refusal::Processing {
            retry_after: body
                .get("error")
                .and_then(|e| e.get("retry_after"))
                .and_then(Value::as_u64)
                .unwrap_or(3)
                .clamp(1, 30),
        },
        (404, _) => Refusal::Gone,
        (402, _) => Refusal::Credits,
        _ => Refusal::Other(format!("{status} {code}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> AuthConfig {
        AuthConfig {
            supabase_url: "https://x.supabase.co".into(),
            anon_key: "anon".into(),
            api_url: "https://genez.app/api/".into(),
        }
    }

    #[test]
    fn the_upload_asks_for_a_session_with_the_size_and_the_mp4_type() {
        let built = upload(&config(), "jwt", 1234);
        assert_eq!(built.method, Method::Post);
        assert_eq!(built.url, "https://genez.app/api/video/upload");
        assert_eq!(
            built.body,
            Some(json!({ "bytes": 1234, "mime_type": "video/mp4" }))
        );
        assert!(
            built
                .headers
                .contains(&("authorization".into(), "Bearer jwt".into()))
        );
    }

    #[test]
    fn the_generate_call_carries_the_demand_and_only_the_given_range() {
        let schema = json!({ "type": "object" });
        let ask = Generate {
            file_uri: "https://generativelanguage.googleapis.com/v1beta/files/a",
            prompt: "List the shots.",
            schema: &schema,
            fps: 2.0,
            start_s: None,
            end_s: Some(12.5),
            demand_id: Some("d-1"),
        };
        let built = generate(&config(), "jwt", &ask);
        assert_eq!(built.url, "https://genez.app/api/video/generate");
        let body = built.body.unwrap();
        assert_eq!(body["fps"], 2.0);
        assert_eq!(body["end_s"], 12.5);
        assert!(body.get("start_s").is_none());
        assert!(
            built
                .headers
                .contains(&("x-bobine-demand-id".into(), "d-1".into()))
        );
    }

    #[test]
    fn only_an_https_upload_address_is_used() {
        assert_eq!(
            parse_upload_url(&json!({ "upload_url": "https://g.example/up?id=1" })),
            Some("https://g.example/up?id=1".into())
        );
        assert_eq!(
            parse_upload_url(&json!({ "upload_url": "http://localhost/up" })),
            None
        );
        assert_eq!(parse_upload_url(&json!({})), None);
    }

    #[test]
    fn the_answer_gives_the_json_and_its_real_cost_in_dollars() {
        let read = parse_generated(&json!({
            "json": { "shots": [] }, "cost_usd_micros": 39_000,
            "bobine": { "demand_credits": 4, "credits_remaining": 96 }
        }));
        assert_eq!(read.json, Some(json!({ "shots": [] })));
        assert!((read.usd - 0.039).abs() < 1e-12);
        assert_eq!(read.demand_credits, Some(4));
        assert_eq!(parse_generated(&json!({ "json": null })).json, None);
    }

    #[test]
    fn refusals_say_what_to_do_next() {
        let error =
            |code: &str| json!({ "error": { "code": code, "message": "m", "retry_after": 5 } });
        assert_eq!(
            refusal(403, &error("video_consent_required")),
            Refusal::Consent
        );
        assert_eq!(
            refusal(409, &error("file_processing")),
            Refusal::Processing { retry_after: 5 }
        );
        assert_eq!(refusal(404, &error("not_found")), Refusal::Gone);
        assert_eq!(refusal(402, &error("credits_exhausted")), Refusal::Credits);
        assert!(matches!(
            refusal(502, &error("upstream_error")),
            Refusal::Other(_)
        ));
    }
}
