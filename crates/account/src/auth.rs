//! Connexion au compte Bobine (knowledge/13, §8 et §11) : requêtes vers Supabase Auth et l'API
//! Bobine, construites ici sans être envoyées (l'app les envoie), et lecture des réponses.
//!
//! Deux façons de se connecter :
//! - Google (prévu en 0.3, pas encore proposé dans l'UI) : navigateur du système, PKCE, retour sur
//!   `http://127.0.0.1:<port>/callback/<état>` ;
//! - e-mail : un e-mail qui porte un lien (même machine, PKCE) et un code à taper dans l'app.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;

use crate::plan::Plan;

/// Où joindre les services. Valeurs posées à la compilation par la CI (voir l'app).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthConfig {
    /// `https://<projet>.supabase.co`
    pub supabase_url: String,
    /// Clé publique « anon » de Supabase (faite pour être embarquée).
    pub anon_key: String,
    /// API Bobine (Cloudflare Workers).
    pub api_url: String,
}

/// Fournisseur d'identité proposé dans le navigateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum OAuthProvider {
    Google,
}

impl OAuthProvider {
    fn id(self) -> &'static str {
        match self {
            OAuthProvider::Google => "google",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
}

/// Une requête HTTP prête à partir.
#[derive(Debug, Clone, PartialEq)]
pub struct ApiRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Value>,
}

/// Une session Supabase. Le jeton d'accès vit une heure, le jeton de rafraîchissement le renouvelle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub access_token: String,
    pub refresh_token: String,
    /// Expiration du jeton d'accès (secondes Unix).
    pub expires_at: i64,
    pub user_id: String,
    pub email: Option<String>,
    /// Prénom donné par l'utilisateur (`user_metadata.first_name` de Supabase), pour « Bonjour … ».
    /// `serde(default)` : les sessions gardées avant ce champ se relisent sans lui.
    #[serde(default)]
    pub first_name: Option<String>,
}

impl Session {
    /// À renouveler une minute avant l'expiration, pour ne jamais envoyer un jeton mort.
    pub fn needs_refresh(&self, now: i64) -> bool {
        now >= self.expires_at - 60
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    #[error("unexpected response: {0}")]
    BadResponse(String),
    #[error("sign-in refused: {0}")]
    Refused(String),
    #[error("callback does not match this sign-in")]
    WrongCallback,
}

fn trim(url: &str) -> &str {
    url.trim_end_matches('/')
}

fn auth_headers(config: &AuthConfig) -> Vec<(String, String)> {
    vec![
        ("apikey".into(), config.anon_key.clone()),
        ("content-type".into(), "application/json".into()),
    ]
}

fn post(url: String, headers: Vec<(String, String)>, body: Value) -> ApiRequest {
    ApiRequest {
        method: Method::Post,
        url,
        headers,
        body: Some(body),
    }
}

/// Adresse de retour : un chemin unique par connexion, qui sert aussi d'état anti-CSRF
/// (Supabase garde le paramètre `state` pour lui en PKCE).
pub fn redirect_uri(port: u16, state: &str) -> String {
    format!("http://127.0.0.1:{port}/callback/{state}")
}

/// Page de connexion à ouvrir dans le navigateur du système.
pub fn authorize_url(
    config: &AuthConfig,
    provider: OAuthProvider,
    redirect: &str,
    challenge: &str,
) -> String {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("provider", provider.id())
        .append_pair("redirect_to", redirect)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "s256")
        .finish();
    format!("{}/auth/v1/authorize?{query}", trim(&config.supabase_url))
}

/// Lit le retour du navigateur (`/callback/<état>?code=…`) et renvoie le code à échanger.
pub fn parse_callback(path_and_query: &str, state: &str) -> Result<String, AuthError> {
    let (path, query) = path_and_query
        .split_once('?')
        .unwrap_or((path_and_query, ""));
    if path != format!("/callback/{state}") {
        return Err(AuthError::WrongCallback);
    }
    let mut code = None;
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "code" => code = Some(value.into_owned()),
            "error_description" | "error" => return Err(AuthError::Refused(value.into_owned())),
            _ => {}
        }
    }
    code.filter(|c| !c.is_empty())
        .ok_or(AuthError::BadResponse("no code in callback".into()))
}

/// Échange le code du navigateur contre une session.
pub fn exchange_code(config: &AuthConfig, code: &str, verifier: &str) -> ApiRequest {
    post(
        format!(
            "{}/auth/v1/token?grant_type=pkce",
            trim(&config.supabase_url)
        ),
        auth_headers(config),
        json!({ "auth_code": code, "code_verifier": verifier }),
    )
}

/// Renouvelle une session expirée ou bientôt expirée.
pub fn refresh(config: &AuthConfig, refresh_token: &str) -> ApiRequest {
    post(
        format!(
            "{}/auth/v1/token?grant_type=refresh_token",
            trim(&config.supabase_url)
        ),
        auth_headers(config),
        json!({ "refresh_token": refresh_token }),
    )
}

/// Envoie un e-mail de connexion (crée le compte au besoin). Il porte un lien ET un code :
/// le lien, ouvert dans un navigateur de CETTE machine, revient sur `redirect` avec un code à
/// échanger (PKCE), comme Google ; le code (6 à 10 chiffres) se tape dans l'app quand
/// l'e-mail est lu ailleurs (téléphone). Voir `verify_email_code` et `supabase/templates/` du dépôt genez.
pub fn send_magic_link(
    config: &AuthConfig,
    email: &str,
    redirect: &str,
    challenge: &str,
) -> ApiRequest {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("redirect_to", redirect)
        .finish();
    post(
        format!("{}/auth/v1/otp?{query}", trim(&config.supabase_url)),
        auth_headers(config),
        json!({
            "email": email.trim(),
            "create_user": true,
            "code_challenge": challenge,
            "code_challenge_method": "s256",
        }),
    )
}

/// Vérifie le code reçu par e-mail ; la réponse est une session, comme l'échange PKCE.
pub fn verify_email_code(config: &AuthConfig, email: &str, code: &str) -> ApiRequest {
    post(
        format!("{}/auth/v1/verify", trim(&config.supabase_url)),
        auth_headers(config),
        json!({ "type": "email", "email": email.trim(), "token": code.trim() }),
    )
}

/// Ferme la session côté serveur (le jeton de rafraîchissement ne sert plus).
pub fn sign_out(config: &AuthConfig, access_token: &str) -> ApiRequest {
    let mut headers = auth_headers(config);
    headers.push(("authorization".into(), format!("Bearer {access_token}")));
    post(
        format!("{}/auth/v1/logout", trim(&config.supabase_url)),
        headers,
        json!({}),
    )
}

/// Enregistre le prénom dans les métadonnées de l'utilisateur Supabase (vide : l'efface). La
/// réponse est l'utilisateur à jour (`parse_first_name`).
pub fn update_first_name(config: &AuthConfig, access_token: &str, first_name: &str) -> ApiRequest {
    let mut headers = auth_headers(config);
    headers.push(("authorization".into(), format!("Bearer {access_token}")));
    let name = clean_first_name(first_name);
    ApiRequest {
        method: Method::Put,
        url: format!("{}/auth/v1/user", trim(&config.supabase_url)),
        headers,
        body: Some(json!({ "data": { "first_name": name } })),
    }
}

/// Prénom ramené à une forme affichable : espaces retirés, 40 caractères au plus.
pub fn clean_first_name(text: &str) -> Option<String> {
    let name: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(40).collect();
    Some(name).filter(|n| !n.is_empty())
}

/// Prénom d'un utilisateur Supabase : `first_name` donné dans l'app, sinon le premier mot du nom
/// complet d'un fournisseur (Google, en 0.3).
pub fn parse_first_name(user: &Value) -> Option<String> {
    let meta = user.get("user_metadata")?;
    let text = |key: &str| meta.get(key).and_then(Value::as_str);
    if let Some(name) = text("first_name") {
        return clean_first_name(name);
    }
    let full = text("full_name").or_else(|| text("name"))?;
    clean_first_name(full.split_whitespace().next()?)
}

/// Demande le jeton de droits signé à l'API Bobine.
pub fn entitlement(config: &AuthConfig, access_token: &str) -> ApiRequest {
    ApiRequest {
        method: Method::Get,
        url: format!("{}/v1/me/entitlement", trim(&config.api_url)),
        headers: vec![("authorization".into(), format!("Bearer {access_token}"))],
        body: None,
    }
}

/// Un compteur du mois : consommé et limite (demandes, secondes de rushes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Counter {
    pub used: u32,
    pub limit: u32,
}

/// Un pack acheté, entamé quand le quota du mois est vide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PackLeft {
    pub id: String,
    pub requests_left: u32,
    pub edit_seconds_left: u32,
    pub expires_at: Option<String>,
}

/// Consommation du mois, en unités que l'utilisateur comprend (jamais de jetons).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MonthlyUsage {
    pub plan: Plan,
    pub seats: u32,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    pub requests: Counter,
    pub edit_seconds: Counter,
    pub packs: Vec<PackLeft>,
    /// `trialing`, `active`, `past_due`, `paused`, `canceled` ; `None` sans abonnement.
    #[serde(default)]
    pub subscription_status: Option<String>,
    /// Essai Pro de 7 jours (30 demandes, 1 h de rushes), `None` hors essai.
    #[serde(default)]
    pub trial: Option<Trial>,
    #[serde(default)]
    pub offers: Offers,
    /// Récapitulatif de la période précédente, `None` s'il n'y en a pas.
    #[serde(default)]
    pub previous: Option<PreviousPeriod>,
}

/// Dates de l'essai (ISO 8601).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Trial {
    pub started_at: String,
    pub ends_at: String,
}

/// Offres que le site peut appliquer à ce compte.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct Offers {
    pub winback: bool,
    pub annual_switch: bool,
    pub pause: bool,
}

/// Consommation de la période précédente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PreviousPeriod {
    pub period_start: String,
    pub period_end: String,
    pub requests: u32,
    pub edit_seconds: u32,
}

/// Demande la consommation du mois à l'API Bobine.
pub fn usage(config: &AuthConfig, access_token: &str) -> ApiRequest {
    ApiRequest {
        method: Method::Get,
        url: format!("{}/v1/me/usage", trim(&config.api_url)),
        headers: vec![("authorization".into(), format!("Bearer {access_token}"))],
        body: None,
    }
}

/// Lit la réponse de `GET /v1/me/usage`.
pub fn parse_usage(body: &Value) -> Result<MonthlyUsage, AuthError> {
    serde_json::from_value(body.clone()).map_err(|e| AuthError::BadResponse(e.to_string()))
}

/// Catégorie d'un retour envoyé depuis l'app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackCategory {
    Bug,
    Idea,
    Question,
    Other,
}

/// Corps de `POST /v1/feedback` (voir `src/server/api/CONTRACT.md` du dépôt genez).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedbackBody {
    pub category: FeedbackCategory,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_email: Option<String>,
    pub install_id: String,
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub plan: Plan,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logs: Option<String>,
}

/// Envoie un retour ; le jeton est facultatif (un retour sans compte est accepté).
pub fn feedback(
    config: &AuthConfig,
    access_token: Option<&str>,
    body: &FeedbackBody,
) -> ApiRequest {
    let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
    if let Some(token) = access_token {
        headers.push(("authorization".into(), format!("Bearer {token}")));
    }
    post(
        format!("{}/v1/feedback", trim(&config.api_url)),
        headers,
        // Une structure de chaînes et d'énumérations : la sérialisation ne peut pas échouer.
        serde_json::to_value(body).unwrap_or(Value::Null),
    )
}

/// Lit une session Supabase (`access_token`, `refresh_token`, `expires_in`, `user`).
pub fn parse_session(body: &Value, now: i64) -> Result<Session, AuthError> {
    let text = |key: &str| {
        body.get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| AuthError::BadResponse(format!("missing {key}")))
    };
    let expires_at = match body.get("expires_at").and_then(Value::as_i64) {
        Some(at) => at,
        None => {
            now + body
                .get("expires_in")
                .and_then(Value::as_i64)
                .unwrap_or(3600)
        }
    };
    let user = body
        .get("user")
        .ok_or_else(|| AuthError::BadResponse("missing user".into()))?;
    Ok(Session {
        access_token: text("access_token")?,
        refresh_token: text("refresh_token")?,
        expires_at,
        user_id: user
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| AuthError::BadResponse("missing user id".into()))?
            .to_string(),
        email: user
            .get("email")
            .and_then(Value::as_str)
            .map(str::to_string),
        first_name: parse_first_name(user),
    })
}

/// Lit la réponse de `GET /v1/me/entitlement` : `{ "token": "<JWT>" }`.
pub fn parse_entitlement(body: &Value) -> Result<String, AuthError> {
    body.get("token")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| AuthError::BadResponse("missing token".into()))
}

/// Message d'erreur lisible d'une réponse Supabase (`msg`, `error_description`, `message`).
pub fn error_message(body: &Value) -> String {
    ["error_description", "msg", "message", "error"]
        .iter()
        .find_map(|k| body.get(*k).and_then(Value::as_str))
        .unwrap_or("unknown error")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn config() -> AuthConfig {
        AuthConfig {
            supabase_url: "https://proj.supabase.co/".into(),
            anon_key: "anon".into(),
            api_url: "https://api.example.test".into(),
        }
    }

    #[test]
    fn the_authorize_url_carries_the_provider_the_loopback_redirect_and_the_challenge() {
        let url = authorize_url(
            &config(),
            OAuthProvider::Google,
            &redirect_uri(53_682, "st4te"),
            "ch",
        );
        assert_eq!(
            url,
            "https://proj.supabase.co/auth/v1/authorize?provider=google\
             &redirect_to=http%3A%2F%2F127.0.0.1%3A53682%2Fcallback%2Fst4te\
             &code_challenge=ch&code_challenge_method=s256"
        );
    }

    #[test]
    fn a_callback_with_the_expected_state_gives_the_code() {
        assert_eq!(
            parse_callback("/callback/st4te?code=abc", "st4te"),
            Ok("abc".into())
        );
    }

    #[test]
    fn a_callback_from_another_sign_in_is_refused() {
        assert_eq!(
            parse_callback("/callback/other?code=abc", "st4te"),
            Err(AuthError::WrongCallback)
        );
        assert_eq!(
            parse_callback("/favicon.ico", "st4te"),
            Err(AuthError::WrongCallback)
        );
    }

    #[test]
    fn a_callback_carrying_an_error_reports_it() {
        assert_eq!(
            parse_callback(
                "/callback/st4te?error=access_denied&error_description=Annul%C3%A9",
                "st4te"
            ),
            Err(AuthError::Refused("access_denied".into()))
        );
    }

    #[test]
    fn the_email_code_is_verified_with_the_address_and_without_spaces() {
        let request = verify_email_code(&config(), " ana@exemple.fr ", " 12345678 ");
        assert_eq!(request.url, "https://proj.supabase.co/auth/v1/verify");
        assert!(request.headers.contains(&("apikey".into(), "anon".into())));
        assert_eq!(
            request.body,
            Some(json!({ "type": "email", "email": "ana@exemple.fr", "token": "12345678" }))
        );
    }

    #[test]
    fn the_code_exchange_sends_the_verifier_with_the_anon_key() {
        let request = exchange_code(&config(), "abc", "verif");
        assert_eq!(
            request.url,
            "https://proj.supabase.co/auth/v1/token?grant_type=pkce"
        );
        assert!(request.headers.contains(&("apikey".into(), "anon".into())));
        assert_eq!(
            request.body,
            Some(json!({ "auth_code": "abc", "code_verifier": "verif" }))
        );
    }

    #[test]
    fn the_email_link_comes_back_to_the_app_with_a_pkce_code() {
        let request = send_magic_link(
            &config(),
            " a@b.fr ",
            "http://127.0.0.1:4242/callback/st4te",
            "chal",
        );
        assert_eq!(
            request.url,
            "https://proj.supabase.co/auth/v1/otp?redirect_to=http%3A%2F%2F127.0.0.1%3A4242%2Fcallback%2Fst4te"
        );
        assert_eq!(
            request.body,
            Some(json!({
                "email": "a@b.fr",
                "create_user": true,
                "code_challenge": "chal",
                "code_challenge_method": "s256",
            }))
        );
    }

    #[test]
    fn the_entitlement_is_asked_to_the_bobine_api_with_the_session_token() {
        let request = entitlement(&config(), "acc");
        assert_eq!(request.method, Method::Get);
        assert_eq!(request.url, "https://api.example.test/v1/me/entitlement");
        assert_eq!(
            request.headers,
            vec![("authorization".into(), "Bearer acc".into())]
        );
    }

    #[test]
    fn the_usage_is_asked_to_the_bobine_api_with_the_session_token() {
        let request = usage(&config(), "acc");
        assert_eq!(request.method, Method::Get);
        assert_eq!(request.url, "https://api.example.test/v1/me/usage");
        assert_eq!(
            request.headers,
            vec![("authorization".into(), "Bearer acc".into())]
        );
    }

    #[test]
    fn the_usage_reads_requests_edit_seconds_and_packs() {
        let body = json!({
            "plan": "pro", "seats": 1,
            "period_start": "2026-11-01T00:00:00Z", "period_end": "2026-12-01T00:00:00Z",
            "requests": { "used": 12, "limit": 200 },
            "edit_seconds": { "used": 0, "limit": 28_800 },
            "packs": [{ "id": "p1", "requests_left": 50, "edit_seconds_left": 7_200,
                        "expires_at": "2027-11-01T00:00:00Z" }]
        });
        let usage = parse_usage(&body).unwrap();
        assert_eq!(usage.plan, Plan::Pro);
        assert_eq!(
            usage.requests,
            Counter {
                used: 12,
                limit: 200
            }
        );
        assert_eq!(usage.edit_seconds.limit, 28_800);
        assert_eq!(usage.packs[0].requests_left, 50);
    }

    #[test]
    fn an_older_server_usage_without_conversion_fields_still_parses() {
        let usage = parse_usage(&json!({
            "plan": "pro", "seats": 1,
            "requests": { "used": 1, "limit": 200 },
            "edit_seconds": { "used": 0, "limit": 28_800 },
            "packs": []
        }))
        .unwrap();
        assert_eq!(usage.subscription_status, None);
        assert_eq!(usage.trial, None);
        assert_eq!(usage.offers, Offers::default());
        assert_eq!(usage.previous, None);
    }

    #[test]
    fn the_usage_reads_trial_offers_and_previous_period() {
        let usage = parse_usage(&json!({
            "plan": "pro", "seats": 1,
            "requests": { "used": 1, "limit": 30 },
            "edit_seconds": { "used": 0, "limit": 3_600 },
            "packs": [],
            "subscription_status": "past_due",
            "trial": { "started_at": "2026-11-20T10:00:00Z", "ends_at": "2026-11-27T10:00:00Z" },
            "offers": { "winback": true, "annual_switch": false, "pause": true },
            "previous": { "period_start": "2026-10-01T00:00:00Z", "period_end": "2026-11-01T00:00:00Z",
                          "requests": 42, "edit_seconds": 7_200 }
        }))
        .unwrap();
        assert_eq!(usage.subscription_status.as_deref(), Some("past_due"));
        assert_eq!(usage.trial.unwrap().ends_at, "2026-11-27T10:00:00Z");
        assert!(usage.offers.winback && usage.offers.pause && !usage.offers.annual_switch);
        assert_eq!(usage.previous.unwrap().requests, 42);
    }

    #[test]
    fn a_usage_without_counters_is_refused() {
        assert!(parse_usage(&json!({ "plan": "free", "seats": 1, "packs": [] })).is_err());
    }

    #[test]
    fn a_feedback_without_account_carries_no_authorization_and_omits_empty_fields() {
        let body = FeedbackBody {
            category: FeedbackCategory::Bug,
            message: "ça plante".into(),
            contact_email: None,
            install_id: "abc".into(),
            app_version: "0.1.0".into(),
            os: "macos".into(),
            arch: "aarch64".into(),
            plan: Plan::Free,
            logs: None,
        };
        let request = feedback(&config(), None, &body);
        assert_eq!(request.url, "https://api.example.test/v1/feedback");
        assert!(request.headers.iter().all(|(k, _)| k != "authorization"));
        let sent = request.body.unwrap();
        assert_eq!(sent["category"], "bug");
        assert_eq!(sent["plan"], "free");
        assert!(sent.get("logs").is_none() && sent.get("contact_email").is_none());
    }

    #[test]
    fn a_feedback_from_a_signed_in_account_carries_the_bearer_token() {
        let body = FeedbackBody {
            category: FeedbackCategory::Idea,
            message: "x".into(),
            contact_email: None,
            install_id: "abc".into(),
            app_version: "0.1.0".into(),
            os: "macos".into(),
            arch: "aarch64".into(),
            plan: Plan::Pro,
            logs: Some("log".into()),
        };
        let request = feedback(&config(), Some("acc"), &body);
        assert!(
            request
                .headers
                .contains(&("authorization".into(), "Bearer acc".into()))
        );
        assert_eq!(request.body.unwrap()["logs"], "log");
    }

    #[test]
    fn a_supabase_session_is_read_with_its_expiry() {
        let body = json!({
            "access_token": "acc", "refresh_token": "ref", "expires_in": 3600,
            "user": { "id": "u1", "email": "a@b.fr" }
        });
        let session = parse_session(&body, 1_000).unwrap();
        assert_eq!(session.expires_at, 4_600);
        assert_eq!(session.email.as_deref(), Some("a@b.fr"));
        assert!(!session.needs_refresh(4_000));
        assert!(session.needs_refresh(4_541));
    }

    #[test]
    fn the_first_name_comes_from_the_metadata_or_the_provider_full_name() {
        let given = json!({ "user_metadata": { "first_name": "  Ana  ", "full_name": "X Y" } });
        assert_eq!(parse_first_name(&given).as_deref(), Some("Ana"));
        let google = json!({ "user_metadata": { "full_name": "Léa Martin" } });
        assert_eq!(parse_first_name(&google).as_deref(), Some("Léa"));
        let erased = json!({ "user_metadata": { "first_name": null } });
        assert_eq!(parse_first_name(&erased), None);
        assert_eq!(parse_first_name(&json!({ "id": "u1" })), None);
    }

    #[test]
    fn the_first_name_is_saved_in_the_user_metadata_with_the_session_token() {
        let request = update_first_name(&config(), "acc", " Ana ");
        assert_eq!(request.method, Method::Put);
        assert_eq!(request.url, "https://proj.supabase.co/auth/v1/user");
        assert!(
            request
                .headers
                .contains(&("authorization".into(), "Bearer acc".into()))
        );
        assert_eq!(
            request.body,
            Some(json!({ "data": { "first_name": "Ana" } }))
        );
        let erase = update_first_name(&config(), "acc", "   ");
        assert_eq!(erase.body, Some(json!({ "data": { "first_name": null } })));
    }

    #[test]
    fn a_session_without_tokens_is_refused() {
        assert!(parse_session(&json!({ "user": { "id": "u1" } }), 0).is_err());
    }

    #[test]
    fn supabase_error_messages_are_readable() {
        assert_eq!(
            error_message(&json!({ "msg": "Token has expired or is invalid" })),
            "Token has expired or is invalid"
        );
    }
}
