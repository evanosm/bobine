//! Compte Bobine (V8, knowledge/13 §8) : connexion (e-mail : lien + PKCE ou code ; Google en 0.3),
//! session et jeton de droits dans des fichiers du dossier de données, offre effective pour l'UI.
//!
//! Les adresses et clés publiques sont posées à la compilation par la CI de release
//! (`BOBINE_SUPABASE_URL`, `BOBINE_SUPABASE_ANON_KEY`, `BOBINE_API_URL`,
//! `BOBINE_ENTITLEMENT_PUBLIC_KEY`, `BOBINE_SITE_URL`). En build de dev, les mêmes variables
//! d'environnement au lancement permettent de viser un projet de test. Sans elles : pas de compte,
//! tout le montage marche.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use editor_account::auth::{
    self, ApiRequest, AuthConfig, Method, MonthlyUsage, OAuthProvider, Session,
};
use editor_account::{Access, FreeReason, pkce};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use tauri::AppHandle;

use crate::telemetry;

/// Temps laissé pour finir la connexion dans le navigateur.
const BROWSER_TIMEOUT: Duration = Duration::from_secs(300);
/// Un lien e-mail met parfois quelques minutes à arriver ; Supabase le garde valable une heure.
const EMAIL_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Valeur posée à la compilation ; en dev seulement, la variable d'environnement la remplace.
fn setting(compiled: Option<&'static str>, name: &str) -> Option<String> {
    let runtime = || {
        if cfg!(debug_assertions) {
            std::env::var(name).ok()
        } else {
            None
        }
    };
    runtime()
        .or_else(|| compiled.map(str::to_string))
        .filter(|v| !v.trim().is_empty())
}

/// Les services du compte, ou `None` si ce build n'en a pas.
pub(crate) fn config() -> Option<AuthConfig> {
    Some(AuthConfig {
        supabase_url: setting(option_env!("BOBINE_SUPABASE_URL"), "BOBINE_SUPABASE_URL")?,
        anon_key: setting(
            option_env!("BOBINE_SUPABASE_ANON_KEY"),
            "BOBINE_SUPABASE_ANON_KEY",
        )?,
        api_url: setting(option_env!("BOBINE_API_URL"), "BOBINE_API_URL")?,
    })
}

/// API publique de Bobine (marketplace) : celle du build, sinon genez.app. Le catalogue se lit sans
/// compte, et chaque paquet reste vérifié par la clé de la marketplace compilée dans l'app : un build
/// sans services de compte (`just dev`, build depuis les sources) voit donc les plugins.
pub(crate) fn public_api_url() -> String {
    setting(option_env!("BOBINE_API_URL"), "BOBINE_API_URL")
        .unwrap_or_else(|| "https://genez.app/api".to_string())
}

/// Page des offres du site, ou `None` sans adresse de site.
fn pricing_url() -> Option<String> {
    let site = setting(option_env!("BOBINE_SITE_URL"), "BOBINE_SITE_URL")?;
    Some(format!("{}/tarifs", site.trim_end_matches('/')))
}

fn public_key() -> Option<Vec<u8>> {
    let text = setting(
        option_env!("BOBINE_ENTITLEMENT_PUBLIC_KEY"),
        "BOBINE_ENTITLEMENT_PUBLIC_KEY",
    )?;
    editor_account::decode_public_key(&text)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// --- Fichiers du compte -------------------------------------------------------------------
// Session et jeton de droits vivent dans le dossier de données de l'app, PAS dans le trousseau :
// sous macOS, chaque lecture ou écriture du trousseau affichait une demande d'autorisation
// (à chaque build en dev), et l'utilisateur n'en veut pas. La session (jeton de rafraîchissement)
// est lisible par le seul compte de l'utilisateur (0600 sous Unix ; le dossier de données de
// Windows l'est déjà), comme `gh` ou la CLI Supabase.

static ACCOUNT_DIR: OnceLock<PathBuf> = OnceLock::new();

const SESSION_FILE: &str = "session.json";
/// Signé par l'API, vérifié hors ligne avec la clé publique, il ne donne accès à rien.
const ENTITLEMENT_FILE: &str = "entitlement.jwt";

/// Au lancement : où garder la session et le jeton de droits (dossier de données de l'app).
pub(crate) fn init(app: &AppHandle) {
    match crate::paths::data_dir(app) {
        Ok(dir) => {
            let _ = ACCOUNT_DIR.set(dir);
        }
        Err(e) => tracing::warn!(error = %e, "dossier de données introuvable, compte non gardé"),
    }
}

fn read_file(name: &str) -> Option<String> {
    let text = std::fs::read_to_string(ACCOUNT_DIR.get()?.join(name)).ok()?;
    Some(text.trim().to_string()).filter(|t| !t.is_empty())
}

/// Écrit `text` dans `path` : fichier temporaire créé avec les droits 0600 (Unix) puis renommé,
/// jamais lisible par un autre compte, même un instant. Une session à moitié écrite
/// déconnecterait l'utilisateur.
pub(crate) fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp_name = path.as_os_str().to_owned();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);
    // Un reste d'une écriture interrompue garderait ses anciens droits : on repart de zéro.
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        // Trait d'extension Unix : permet de fixer les droits à la création du fichier.
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    std::io::Write::write_all(&mut file, text.as_bytes())?;
    drop(file);
    std::fs::rename(&tmp, path)
}

fn write_private_file(name: &str, text: &str) {
    let Some(dir) = ACCOUNT_DIR.get() else {
        return;
    };
    if let Err(e) = write_private(&dir.join(name), text) {
        tracing::warn!(error = %e, name, "fichier du compte non écrit");
    }
}

/// Plus haute heure vue : reculer l'horloge ne doit pas prolonger la période de grâce.
const CLOCK_FILE: &str = "clock_seen";

/// Heure à juger : `now`, sauf horloge reculée de plus que la tolérance (voir `trusted_now`).
/// Garde la plus haute heure vue (écrite au plus une fois par minute).
fn trusted_now() -> i64 {
    let now = now();
    let seen = read_file(CLOCK_FILE)
        .and_then(|t| t.parse::<i64>().ok())
        .unwrap_or(0);
    if now > seen + 60 {
        write_private_file(CLOCK_FILE, &now.to_string());
    }
    editor_account::trusted_now(now, seen)
}

fn delete_file(name: &str) {
    if let Some(dir) = ACCOUNT_DIR.get() {
        // Déjà absent : rien à faire.
        let _ = std::fs::remove_file(dir.join(name));
    }
}

fn load_session() -> Option<Session> {
    serde_json::from_str(&read_file(SESSION_FILE)?).ok()
}

fn save_session(session: &Session) {
    match serde_json::to_string(session) {
        Ok(text) => write_private_file(SESSION_FILE, &text),
        Err(e) => tracing::warn!(error = %e, "session non sérialisée"),
    }
}

fn forget_account() {
    delete_file(SESSION_FILE);
    delete_file(ENTITLEMENT_FILE);
}

fn read_entitlement() -> Option<String> {
    read_file(ENTITLEMENT_FILE)
}

fn write_entitlement(token: &str) {
    write_private_file(ENTITLEMENT_FILE, token);
}

// --- Réseau -------------------------------------------------------------------------------

/// Pourquoi une action du compte a échoué. Code stable, traduit côté UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AccountErrorCode {
    /// Ce build n'a pas de services de compte.
    NotConfigured,
    Network,
    /// Le serveur a refusé (code faux ou expiré, connexion annulée).
    Refused,
    /// Le navigateur n'est pas revenu à temps.
    Timeout,
    /// L'utilisateur a arrêté l'attente (`cancel_sign_in`).
    Cancelled,
    /// Achat fermé côté serveur (`409 offer_unavailable`, ventes pas ouvertes).
    Unavailable,
    Server,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct AccountFailure {
    pub code: AccountErrorCode,
    pub detail: String,
}

pub(crate) fn failure(code: AccountErrorCode, detail: impl Into<String>) -> AccountFailure {
    AccountFailure {
        code,
        detail: detail.into(),
    }
}

pub(crate) fn send(request: &ApiRequest) -> Result<Value, AccountFailure> {
    let (status, body) = send_raw(request)?;
    match status {
        200..=299 => Ok(body),
        409 if auth::api_error_code(&body) == Some("offer_unavailable") => Err(failure(
            AccountErrorCode::Unavailable,
            auth::error_message(&body),
        )),
        400..=499 => Err(failure(
            AccountErrorCode::Refused,
            auth::error_message(&body),
        )),
        _ => Err(failure(
            AccountErrorCode::Server,
            format!("{status} {}", auth::error_message(&body)),
        )),
    }
}

/// Envoie la requête et rend le statut HTTP avec le corps JSON, sans le juger (le rendu cloud
/// distingue `402`, `409`, `413`). Seule une erreur de réseau est une erreur.
pub(crate) fn send_raw(request: &ApiRequest) -> Result<(u16, Value), AccountFailure> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut response = match request.method {
        Method::Get => {
            let mut call = agent.get(&request.url);
            for (name, value) in &request.headers {
                call = call.header(name, value);
            }
            call.call()
        }
        Method::Post => {
            let mut call = agent.post(&request.url);
            for (name, value) in &request.headers {
                call = call.header(name, value);
            }
            call.send_json(request.body.clone().unwrap_or(Value::Null))
        }
        Method::Put => {
            let mut call = agent.put(&request.url);
            for (name, value) in &request.headers {
                call = call.header(name, value);
            }
            call.send_json(request.body.clone().unwrap_or(Value::Null))
        }
        Method::Patch => {
            let mut call = agent.patch(&request.url);
            for (name, value) in &request.headers {
                call = call.header(name, value);
            }
            call.send_json(request.body.clone().unwrap_or(Value::Null))
        }
        Method::Delete => {
            let mut call = agent.delete(&request.url);
            for (name, value) in &request.headers {
                call = call.header(name, value);
            }
            call.call()
        }
    }
    .map_err(|e| failure(AccountErrorCode::Network, e.to_string()))?;
    let status = response.status().as_u16();
    // Une réponse vide (204 de la déconnexion) vaut un objet vide.
    let body: Value = response.body_mut().read_json().unwrap_or(Value::Null);
    Ok((status, body))
}

fn parse_session(body: &Value) -> Result<Session, AccountFailure> {
    auth::parse_session(body, now()).map_err(|e| failure(AccountErrorCode::Server, e.to_string()))
}

/// Session à jour : renouvelée si besoin. Une session refusée au renouvellement est oubliée.
pub(crate) fn fresh_session() -> Option<Session> {
    let config = config()?;
    let session = load_session()?;
    if !session.needs_refresh(now()) {
        return Some(session);
    }
    match send(&auth::refresh(&config, &session.refresh_token)).and_then(|b| parse_session(&b)) {
        Ok(fresh) => {
            save_session(&fresh);
            Some(fresh)
        }
        Err(e) if e.code == AccountErrorCode::Refused => {
            tracing::info!(detail = %e.detail, "session expirée, compte déconnecté");
            forget_account();
            None
        }
        // Réseau ou serveur : on garde la session pour réessayer plus tard.
        Err(_) => None,
    }
}

/// Récupère et garde le jeton de droits signé.
fn fetch_entitlement(config: &AuthConfig, session: &Session) -> Result<(), AccountFailure> {
    let body = send(&auth::entitlement(config, &session.access_token))?;
    let token = auth::parse_entitlement(&body)
        .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?;
    write_entitlement(&token);
    Ok(())
}

// --- Vue pour l'UI ------------------------------------------------------------------------

/// Ce que l'UI montre du compte.
#[derive(Debug, Clone, Serialize, Type)]
pub struct AccountView {
    /// Ce build a des services de compte (sinon, aucune zone compte).
    pub configured: bool,
    pub signed_in: bool,
    pub email: Option<String>,
    /// Prénom donné par l'utilisateur (accueil « Bonjour … », pastille du compte).
    pub first_name: Option<String>,
    /// Offre effective, quota à afficher, période de grâce.
    pub access: Access,
    /// Le site est joignable : l'UI peut proposer « Voir les offres ».
    pub pricing_available: bool,
    /// Le serveur MCP local peut être activé : compte connecté ET droit `mcp` coché dans Supabase.
    pub mcp_allowed: bool,
}

/// Offre du jeton gardé, à condition qu'il soit celui de la session connectée.
fn access_for(session: Option<&Session>) -> Access {
    match public_key() {
        Some(key) => editor_account::access(read_entitlement().as_deref(), &key, trusted_now())
            .bound_to(session.map(|s| s.user_id.as_str())),
        None => Access::Free {
            reason: FreeReason::NoAccount,
        },
    }
}

fn current_access() -> Access {
    access_for(load_session().as_ref())
}

fn view() -> AccountView {
    let session = load_session();
    let access = access_for(session.as_ref());
    AccountView {
        configured: config().is_some(),
        signed_in: session.is_some(),
        mcp_allowed: session.is_some() && access.mcp(),
        email: session.as_ref().and_then(|s| s.email.clone()),
        first_name: session.and_then(|s| s.first_name),
        access,
        pricing_available: pricing_url().is_some(),
    }
}

/// Le serveur MCP est réservé aux comptes CONNECTÉS dont le jeton porte le droit `mcp` (case
/// `accounts.mcp_access`, cochée dans l'administration) : il donnerait l'agent sans crédits. Aucune
/// exception, même en build de dev (décision de l'utilisateur, 2026-11-20).
pub(crate) fn mcp_allowed() -> bool {
    // `bound_to` exige déjà une session dont l'identifiant est celui du jeton.
    current_access().mcp()
}

/// Le modèle vidéo de Bob est permis : compte connecté dont le jeton porte l'accord vidéo
/// (`video`, donné sur le site). Le serveur revérifie à chaque appel.
pub(crate) fn video_allowed() -> bool {
    current_access().video()
}

/// Offre effective, pour les propriétés communes de la mesure.
pub(crate) fn current_plan() -> editor_account::Plan {
    current_access().plan()
}

/// Kits de marque permis par le jeton, sinon par l'offre (docs/compte/kit-de-marque.md).
pub(crate) fn brand_kit_limit() -> u32 {
    current_access().brand_kits()
}

/// Services du compte et session à jour, pour la synchronisation des kits de marque. `None` :
/// pas connecté ou pas de services (le kit reste local).
pub(crate) fn signed_in_config() -> Option<(AuthConfig, Session)> {
    Some((config()?, fresh_session()?))
}

fn require_config() -> Result<AuthConfig, AccountFailure> {
    config().ok_or_else(|| failure(AccountErrorCode::NotConfigured, "no account services"))
}

/// Après une connexion réussie : garder la session, les droits, relier la mesure au compte.
fn finish_sign_in(
    app: &AppHandle,
    config: &AuthConfig,
    session: Session,
) -> Result<AccountView, AccountFailure> {
    save_session(&session);
    if let Err(e) = fetch_entitlement(config, &session) {
        // Le compte est connecté ; les droits seront redemandés au prochain rafraîchissement.
        tracing::warn!(detail = %e.detail, "droits non récupérés après la connexion");
    }
    crate::mcp_server::enforce_access(app);
    telemetry::identify(app, &session.user_id);
    telemetry::track(
        app,
        editor_telemetry::EventName::SignedIn,
        Default::default(),
    );
    Ok(view())
}

// --- Connexion par le navigateur ----------------------------------------------------------

/// Connexion en cours (navigateur ou lien e-mail) : `cancel_sign_in` la lève pour arrêter l'attente.
static SIGN_IN_CANCEL: AtomicBool = AtomicBool::new(false);

/// Attend le retour du navigateur sur `127.0.0.1:<port>/callback/<état>` puis échange le code (PKCE).
/// `start` reçoit l'adresse de retour et le défi, et lance la connexion (ouvre le navigateur, envoie
/// le lien) ; Google et le lien e-mail ne diffèrent que par là.
fn loopback_session(
    config: &AuthConfig,
    timeout: Duration,
    start: impl FnOnce(&str, &str) -> Result<(), AccountFailure>,
) -> Result<Session, AccountFailure> {
    // Port choisi par l'OS, 127.0.0.1 seulement (RFC 8252).
    let server = tiny_http::Server::http("127.0.0.1:0")
        .map_err(|e| failure(AccountErrorCode::Network, e.to_string()))?;
    let port = server
        .server_addr()
        .to_ip()
        .map(|addr| addr.port())
        .ok_or_else(|| failure(AccountErrorCode::Network, "no loopback port"))?;
    let pkce = pkce::new_pkce();
    let state = pkce::random_token(16);
    SIGN_IN_CANCEL.store(false, Ordering::Relaxed);
    start(&auth::redirect_uri(port, &state), &pkce.challenge)?;

    let deadline = Instant::now() + timeout;
    loop {
        if SIGN_IN_CANCEL.load(Ordering::Relaxed) {
            return Err(failure(AccountErrorCode::Cancelled, "sign-in cancelled"));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(failure(
                AccountErrorCode::Timeout,
                "browser did not come back",
            ));
        }
        // Par tranches d'une seconde : l'annulation est vue sans attendre la fin du délai.
        let Ok(Some(request)) = server.recv_timeout(left.min(Duration::from_secs(1))) else {
            continue;
        };
        match auth::parse_callback(request.url(), &state) {
            Ok(code) => {
                respond_done(request);
                let body = send(&auth::exchange_code(config, &code, &pkce.verifier))?;
                return parse_session(&body);
            }
            Err(auth::AuthError::WrongCallback) => {
                // Favicon ou autre onglet : on ignore et on attend le bon retour.
                let _ = request.respond(tiny_http::Response::empty(404));
            }
            Err(e) => {
                respond_done(request);
                return Err(failure(AccountErrorCode::Refused, e.to_string()));
            }
        }
    }
}

/// Renvoie le navigateur vers la page « vous pouvez revenir dans Bobine » du site (traduite là-bas).
fn respond_done(request: tiny_http::Request) {
    let site = setting(option_env!("BOBINE_SITE_URL"), "BOBINE_SITE_URL");
    let response = match site
        .map(|s| format!("{}/app/connecte", s.trim_end_matches('/')))
        .and_then(|url| tiny_http::Header::from_bytes("Location", url).ok())
    {
        Some(location) => tiny_http::Response::empty(302).with_header(location),
        None => tiny_http::Response::empty(204),
    };
    let _ = request.respond(response);
}

// --- Commandes ----------------------------------------------------------------------------

/// État du compte, sans réseau.
#[tauri::command]
#[specta::specta]
pub fn account_status() -> AccountView {
    view()
}

/// Renouvelle la session et les droits (au lancement, après un achat).
#[tauri::command]
#[specta::specta]
pub async fn refresh_account(app: AppHandle) -> Result<AccountView, AccountFailure> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = require_config()?;
        if let Some(session) = fresh_session() {
            fetch_entitlement(&config, &session)?;
        }
        crate::mcp_server::enforce_access(&app);
        Ok(view())
    })
    .await
    .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?
}

/// Connexion par Google dans le navigateur du système (proposée dans l'UI à partir de la 0.3).
#[tauri::command]
#[specta::specta]
pub async fn sign_in_with_provider(
    provider: OAuthProvider,
    app: AppHandle,
) -> Result<AccountView, AccountFailure> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = require_config()?;
        let session = loopback_session(&config, BROWSER_TIMEOUT, |redirect, challenge| {
            let url = auth::authorize_url(&config, provider, redirect, challenge);
            crate::feedback::open_url(&url).map_err(|e| failure(AccountErrorCode::Network, e))
        })?;
        finish_sign_in(&app, &config, session)
    })
    .await
    .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?
}

/// Connexion par lien e-mail : envoie le lien, puis attend que l'utilisateur l'ouvre dans un
/// navigateur de CETTE machine (il revient sur le port local). La promesse se résout à la connexion.
#[tauri::command]
#[specta::specta]
pub async fn sign_in_with_email(
    email: String,
    app: AppHandle,
) -> Result<AccountView, AccountFailure> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = require_config()?;
        let session = loopback_session(&config, EMAIL_TIMEOUT, |redirect, challenge| {
            send(&auth::send_magic_link(&config, &email, redirect, challenge)).map(|_| ())
        })?;
        finish_sign_in(&app, &config, session)
    })
    .await
    .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?
}

/// Connexion par le code de l'e-mail (lu sur un autre appareil, ou lien bloqué). Réussie, elle
/// arrête l'attente du lien (`sign_in_with_email` se termine alors en `cancelled`, ignoré par l'UI).
#[tauri::command]
#[specta::specta]
pub async fn verify_email_code(
    email: String,
    code: String,
    app: AppHandle,
) -> Result<AccountView, AccountFailure> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = require_config()?;
        let body = send(&auth::verify_email_code(&config, &email, &code))?;
        let session = parse_session(&body)?;
        SIGN_IN_CANCEL.store(true, Ordering::Relaxed);
        finish_sign_in(&app, &config, session)
    })
    .await
    .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?
}

/// Arrête l'attente d'une connexion (mauvaise adresse, changement d'avis).
#[tauri::command]
#[specta::specta]
pub fn cancel_sign_in() {
    SIGN_IN_CANCEL.store(true, Ordering::Relaxed);
}

/// Déconnexion : session fermée côté serveur si possible, secrets effacés dans tous les cas.
#[tauri::command]
#[specta::specta]
pub async fn sign_out(app: AppHandle) -> AccountView {
    let _ = tauri::async_runtime::spawn_blocking(move || {
        if let (Some(config), Some(session)) = (config(), load_session())
            && let Err(e) = send(&auth::sign_out(&config, &session.access_token))
        {
            tracing::info!(detail = %e.detail, "déconnexion serveur non confirmée");
        }
        forget_account();
        crate::mcp_server::enforce_access(&app);
        telemetry::track(
            &app,
            editor_telemetry::EventName::SignedOut,
            Default::default(),
        );
    })
    .await;
    view()
}

/// Enregistre le prénom dans le compte (Supabase) et dans la session gardée. Vide : l'efface.
#[tauri::command]
#[specta::specta]
pub async fn set_first_name(first_name: String) -> Result<AccountView, AccountFailure> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = require_config()?;
        let mut session =
            fresh_session().ok_or_else(|| failure(AccountErrorCode::Refused, "not signed in"))?;
        let user = send(&auth::update_first_name(
            &config,
            &session.access_token,
            &first_name,
        ))?;
        session.first_name = auth::parse_first_name(&user);
        save_session(&session);
        Ok(view())
    })
    .await
    .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?
}

/// Consommation du mois (crédits du mois et des packs), lue sur l'API Bobine.
#[tauri::command]
#[specta::specta]
pub async fn get_usage() -> Result<MonthlyUsage, AccountFailure> {
    tauri::async_runtime::spawn_blocking(|| {
        let config = require_config()?;
        let session =
            fresh_session().ok_or_else(|| failure(AccountErrorCode::Refused, "not signed in"))?;
        let body = send(&auth::usage(&config, &session.access_token))?;
        auth::parse_usage(&body).map_err(|e| failure(AccountErrorCode::Server, e.to_string()))
    })
    .await
    .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?
}

/// Code de parrainage du compte et ce qu'il a rapporté, lus sur l'API Bobine.
#[tauri::command]
#[specta::specta]
pub async fn get_referral() -> Result<auth::Referral, AccountFailure> {
    tauri::async_runtime::spawn_blocking(|| {
        let config = require_config()?;
        let session =
            fresh_session().ok_or_else(|| failure(AccountErrorCode::Refused, "not signed in"))?;
        let body = send(&auth::referral(&config, &session.access_token))?;
        auth::parse_referral(&body).map_err(|e| failure(AccountErrorCode::Server, e.to_string()))
    })
    .await
    .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?
}

/// Achat d'un pack modulable (5 à 1 000 € TTC) : le serveur calcule les crédits et crée la
/// transaction, le paiement s'ouvre dans le navigateur. Au retour, le focus relit le solde.
#[tauri::command]
#[specta::specta]
pub async fn buy_credits(amount_eur: u32) -> Result<(), AccountFailure> {
    if !(auth::PACK_MIN_EUR..=auth::PACK_MAX_EUR).contains(&amount_eur) {
        return Err(failure(AccountErrorCode::Refused, "amount out of bounds"));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let config = require_config()?;
        let session =
            fresh_session().ok_or_else(|| failure(AccountErrorCode::Refused, "not signed in"))?;
        let body = send(&auth::buy_credits(
            &config,
            &session.access_token,
            amount_eur,
        ))?;
        let checkout = auth::parse_pack_checkout(&body)
            .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?;
        let url = checkout_url(&checkout)
            .ok_or_else(|| failure(AccountErrorCode::NotConfigured, "no checkout address"))?;
        crate::feedback::open_url(&url).map_err(|e| failure(AccountErrorCode::Network, e))
    })
    .await
    .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?
}

/// Adresse du paiement : celle du serveur (https seulement, `open_url` le vérifie), sinon la page
/// du compte du site avec la session Stripe (`?session=`, le site demande le consentement puis ouvre le paiement).
fn checkout_url(checkout: &auth::PackCheckout) -> Option<String> {
    if let Some(url) = &checkout.checkout_url {
        return Some(url.clone());
    }
    let id = checkout.transaction_id.as_deref()?;
    // Un identifiant de session Stripe (`cs_live_…`) : lettres, chiffres et `_` seulement.
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let account = site_target_url(PricingTarget::Account)?;
    Some(format!("{account}?session={id}"))
}

/// Où ouvrir la page des offres.
#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PricingTarget {
    Plans,
    /// Page du compte (`/compte`) : carte bancaire, abonnement.
    Account,
    /// Parrainage (`/compte#parrainage`).
    Referral,
    /// Conditions générales de vente (`genez.app/cgv`, à la racine du domaine).
    Terms,
    /// Politique de confidentialité (`genez.app/confidentialite`, à la racine du domaine).
    Privacy,
    /// Accord vidéo de Bob, réglé dans le tableau de bord (`<origine>/dashboard#bob-video`).
    BobVideo,
}

/// Tableau de bord du site (`<origine>/dashboard`), où se gèrent le cloud et les liens : ouvert
/// sur un fichier partagé (`?file=<id>`, id déjà vérifié par l'appelant), sinon sur le stockage
/// (`#cloud`).
pub(crate) fn cloud_page_url(file_id: Option<&str>) -> Option<String> {
    let site = setting(option_env!("BOBINE_SITE_URL"), "BOBINE_SITE_URL")?;
    Some(dashboard_url(&site, file_id))
}

/// Origine de l'adresse du site (`https://genez.app/bobine` → `https://genez.app`).
fn site_origin(site: &str) -> &str {
    let host_start = site.find("://").map_or(0, |i| i + 3);
    match site[host_start..].find('/') {
        Some(slash) => &site[..host_start + slash],
        None => site,
    }
}

fn dashboard_url(site: &str, file_id: Option<&str>) -> String {
    let origin = site_origin(site);
    match file_id {
        Some(id) => format!("{origin}/dashboard?file={id}"),
        None => format!("{origin}/dashboard#cloud"),
    }
}

/// Adresse du site pour une cible ; `None` sans adresse de site.
fn site_target_url(target: PricingTarget) -> Option<String> {
    let site = setting(option_env!("BOBINE_SITE_URL"), "BOBINE_SITE_URL")?;
    let site = site.trim_end_matches('/');
    // Les pages légales sont à la racine de genez.app, pas sous `/bobine`.
    let root = site.strip_suffix("/bobine").unwrap_or(site);
    Some(match target {
        PricingTarget::Terms => format!("{root}/cgv"),
        PricingTarget::Privacy => format!("{root}/confidentialite"),
        PricingTarget::BobVideo => format!("{}/dashboard#bob-video", site_origin(site)),
        PricingTarget::Plans => format!("{site}/tarifs"),
        PricingTarget::Account => format!("{site}/compte"),
        PricingTarget::Referral => format!("{site}/compte#parrainage"),
    })
}

/// Ouvre une page du site (offres, compte, parrainage).
#[tauri::command]
#[specta::specta]
pub fn open_pricing(target: PricingTarget) -> Result<(), AccountFailure> {
    let url = site_target_url(target)
        .ok_or_else(|| failure(AccountErrorCode::NotConfigured, "no site address"))?;
    crate::feedback::open_url(&url).map_err(|e| failure(AccountErrorCode::Network, e))
}

// ---------------------------------------------------------------------------------------
// Consentements (docs/compte/consentements.md) : un seul accord, donné sur le site
// ---------------------------------------------------------------------------------------

/// La page de l'accord a-t-elle déjà été ouverte d'office pendant cette session de l'app ?
static CONSENT_PAGE_OPENED: AtomicBool = AtomicBool::new(false);

/// Ouvre la page de l'accord (`<origine>/accord?next=/app/connecte`). `once` : seulement la
/// première fois de la session (refus `consent_required` du partage ou du cloud, état
/// `required` au lancement), jamais une fenêtre par envoi. Rend vrai si la page s'est ouverte.
pub(crate) fn open_consent_page(once: bool) -> bool {
    if once && CONSENT_PAGE_OPENED.swap(true, Ordering::SeqCst) {
        return false;
    }
    CONSENT_PAGE_OPENED.store(true, Ordering::SeqCst);
    let Some(site) = setting(option_env!("BOBINE_SITE_URL"), "BOBINE_SITE_URL") else {
        return false;
    };
    let url = editor_account::consent::consent_page_url(&site);
    match crate::feedback::open_url(&url) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(error = %e, "page de l'accord non ouverte");
            false
        }
    }
}

/// Une réponse de l'API dit que l'accord manque : la page s'ouvre (une fois par session).
pub(crate) fn note_consent_refusal(status: u16, body: &Value) {
    if editor_account::consent::is_consent_required(status, body) {
        open_consent_page(true);
    }
}

fn consents_request(
    make: impl FnOnce(&AuthConfig, &str) -> ApiRequest,
) -> Result<editor_account::consent::Consents, AccountFailure> {
    let config = require_config()?;
    let session =
        fresh_session().ok_or_else(|| failure(AccountErrorCode::Refused, "not signed in"))?;
    let body = send(&make(&config, &session.access_token))?;
    editor_account::consent::parse_consents(&body)
        .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))
}

/// Consentements du compte connecté. `required` : la page de l'accord s'ouvre (une fois par
/// session) ; au retour dans l'app, l'UI les relit.
#[tauri::command]
#[specta::specta]
pub async fn get_account_consents() -> Result<editor_account::consent::Consents, AccountFailure> {
    tauri::async_runtime::spawn_blocking(|| {
        let consents = consents_request(editor_account::consent::consents)?;
        if consents.required {
            open_consent_page(true);
        }
        Ok(consents)
    })
    .await
    .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?
}

/// Mesure d'usage changée dans l'app : gardée sur le compte (`PUT /v1/me/consents { usage }`).
#[tauri::command]
#[specta::specta]
pub async fn set_account_usage_consent(
    usage: bool,
) -> Result<editor_account::consent::Consents, AccountFailure> {
    tauri::async_runtime::spawn_blocking(move || {
        let change = editor_account::consent::ConsentChange {
            usage: Some(usage),
            ..Default::default()
        };
        consents_request(|config, token| {
            editor_account::consent::set_consents(config, token, &change)
        })
    })
    .await
    .map_err(|e| failure(AccountErrorCode::Server, e.to_string()))?
}

/// Ouvre la page de l'accord (bouton d'un refus `consent_required`).
#[tauri::command]
#[specta::specta]
pub fn open_consent() -> Result<(), AccountFailure> {
    if open_consent_page(false) {
        Ok(())
    } else {
        Err(failure(AccountErrorCode::NotConfigured, "no site address"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("bobine-account-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("secret.json")
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_never_wider_than_0600_even_after_a_leftover_tmp() {
        use std::os::unix::fs::PermissionsExt;
        let path = temp_file("perms");
        // Reste d'une écriture interrompue, lisible par tous.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, "old").unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&path, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(!tmp.exists());
    }

    #[test]
    fn the_cloud_dashboard_is_at_the_root_of_the_site_address() {
        assert_eq!(
            dashboard_url("https://genez.app/bobine", Some("f_1")),
            "https://genez.app/dashboard?file=f_1"
        );
        assert_eq!(
            dashboard_url("http://localhost:3000/bobine/", None),
            "http://localhost:3000/dashboard#cloud"
        );
        assert_eq!(
            dashboard_url("https://genez.app", None),
            "https://genez.app/dashboard#cloud"
        );
    }

    #[test]
    fn writing_a_private_file_replaces_the_previous_content() {
        let path = temp_file("replace");
        write_private(&path, "one").unwrap();
        write_private(&path, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
    }
}
