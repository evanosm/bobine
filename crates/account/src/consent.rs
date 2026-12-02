//! Consentements du compte (`docs/compte/consentements.md`) : un seul accord, donné sur le site à
//! la création du compte. L'app lit l'état (`GET /v1/me/consents`), change la mesure d'usage
//! (`PUT /v1/me/consents { usage }`) et ouvre la page de l'accord quand l'API répond
//! `403 consent_required` ou que l'état dit `required`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::auth::{ApiRequest, AuthConfig, AuthError, Method};
use crate::gpu::{api_code, request, trim};

/// L'état des consentements d'un compte. Les dates sont en ISO 8601.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Consents {
    /// Version des conditions acceptée, `None` si jamais.
    #[serde(default)]
    pub terms_version: Option<String>,
    #[serde(default)]
    pub terms_accepted_at: Option<String>,
    /// Version des conditions en vigueur.
    #[serde(default)]
    pub terms_current: Option<String>,
    /// L'accord manque ou date d'une version plus ancienne : la page `/accord` est à montrer.
    #[serde(default)]
    pub required: bool,
    /// Envoi de fichiers au cloud (partage, rendu des plugins).
    #[serde(default)]
    pub cloud: bool,
    #[serde(default)]
    pub cloud_at: Option<String>,
    /// Mesure d'usage : `None` = jamais demandé.
    #[serde(default)]
    pub usage: Option<bool>,
    #[serde(default)]
    pub usage_at: Option<String>,
    #[serde(default)]
    pub news: bool,
    /// Accord vidéo de Bob (2026-12-01, facultatif) : rushes analysés par Gemini. Réglé sur le site
    /// (tableau de bord), jamais dans l'app.
    #[serde(default)]
    pub video: bool,
}

/// Ce que l'app change (`PUT /v1/me/consents`) ; un champ absent reste tel quel.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ConsentChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terms_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cloud: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub news: Option<bool>,
}

pub fn consents(config: &AuthConfig, token: &str) -> ApiRequest {
    request(
        Method::Get,
        format!("{}/v1/me/consents", trim(&config.api_url)),
        token,
        None,
    )
}

pub fn set_consents(config: &AuthConfig, token: &str, change: &ConsentChange) -> ApiRequest {
    request(
        Method::Put,
        format!("{}/v1/me/consents", trim(&config.api_url)),
        token,
        serde_json::to_value(change).ok(),
    )
}

/// Lit `GET` / `PUT /v1/me/consents`, ou `consents` dans `GET /v1/me/account`.
pub fn parse_consents(body: &Value) -> Result<Consents, AuthError> {
    let inner = body.get("consents").unwrap_or(body);
    serde_json::from_value(inner.clone()).map_err(|e| AuthError::BadResponse(e.to_string()))
}

/// Le refus « accord manquant » de l'API (`403 consent_required`), sur le partage ou le cloud.
pub fn is_consent_required(status: u16, body: &Value) -> bool {
    status == 403 && api_code(body).as_deref() == Some("consent_required")
}

/// Page de l'accord sur le site : `<origine>/accord?next=/app/connecte` (la page de retour dit
/// de revenir dans l'app). `site` = `BOBINE_SITE_URL` (`https://genez.app/bobine`).
pub fn consent_page_url(site: &str) -> String {
    let host_start = site.find("://").map_or(0, |i| i + 3);
    let origin = match site[host_start..].find('/') {
        Some(slash) => &site[..host_start + slash],
        None => site.trim_end_matches('/'),
    };
    format!("{origin}/accord?next=/app/connecte")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn config() -> AuthConfig {
        AuthConfig {
            supabase_url: "https://proj.supabase.co".into(),
            anon_key: "anon".into(),
            api_url: "https://genez.app/api/".into(),
        }
    }

    #[test]
    fn consents_are_read_and_only_the_changed_field_is_sent() {
        let r = consents(&config(), "acc");
        assert_eq!(
            (r.method, r.url.as_str()),
            (Method::Get, "https://genez.app/api/v1/me/consents")
        );
        let r = set_consents(
            &config(),
            "acc",
            &ConsentChange {
                usage: Some(false),
                ..ConsentChange::default()
            },
        );
        assert_eq!(r.method, Method::Put);
        assert_eq!(r.body.unwrap(), json!({ "usage": false }));
    }

    #[test]
    fn a_never_asked_usage_is_null_and_the_account_route_nests_the_consents() {
        let body = json!({ "terms_version": "2026-11-29", "terms_accepted_at": "2026-11-29T10:00:00Z",
            "terms_current": "2026-11-29", "required": false, "cloud": true,
            "cloud_at": "2026-11-29T10:00:00Z", "usage": null, "usage_at": null, "news": false });
        let consents = parse_consents(&body).unwrap();
        assert_eq!(
            (consents.usage, consents.required, consents.cloud),
            (None, false, true)
        );
        let nested = parse_consents(
            &json!({ "plan": "pro", "consents": { "required": true, "usage": true } }),
        )
        .unwrap();
        assert_eq!((nested.required, nested.usage), (true, Some(true)));
    }

    #[test]
    fn the_missing_agreement_is_recognised_and_its_page_is_on_the_site_origin() {
        let body =
            json!({ "error": { "code": "consent_required", "message": "accept the terms" } });
        assert!(is_consent_required(403, &body));
        assert!(!is_consent_required(
            403,
            &json!({ "error": { "code": "plan" } })
        ));
        assert_eq!(
            consent_page_url("https://genez.app/bobine"),
            "https://genez.app/accord?next=/app/connecte"
        );
        assert_eq!(
            consent_page_url("http://localhost:3000"),
            "http://localhost:3000/accord?next=/app/connecte"
        );
    }
}
