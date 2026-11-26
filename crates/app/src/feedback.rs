//! Retours des utilisateurs (V8, knowledge/13 §9 bis) : menu Aide > « Envoyer un retour… ».
//! L'app envoie le retour à `POST /v1/feedback` (journaux joints seulement si la case est cochée,
//! contexte technique montré avant l'envoi). Secours de V10, si l'API n'est pas configurée ou
//! ne répond pas : le formulaire ou l'issue s'ouvre dans le navigateur, prérempli.
//!
//! Cible du secours fixée à la compilation par la CI : `BOBINE_FEEDBACK_URL` si elle existe
//! (formulaire, e-mail), sinon une issue GitHub du dépôt de release (`BOBINE_RELEASE_REPO`).

use editor_account::Plan;
use editor_account::auth::{self, FeedbackBody, FeedbackCategory};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;

const FEEDBACK_URL: Option<&str> = option_env!("BOBINE_FEEDBACK_URL");
const RELEASE_REPO: Option<&str> = option_env!("BOBINE_RELEASE_REPO");

/// Ce qu'on joint au retour : de quoi reproduire, rien de personnel.
fn context(version: &str) -> String {
    format!(
        "Bobine {version} · {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// Encodage d'URL minimal (RFC 3986, caractères non réservés gardés tels quels).
fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Adresse du retour, ou `None` sans cible (build de développement).
pub fn feedback_url(
    custom: Option<&str>,
    repo: Option<&str>,
    version: &str,
    body: &str,
) -> Option<String> {
    let context = context(version);
    if let Some(url) = custom {
        let separator = if url.contains('?') { '&' } else { '?' };
        return Some(format!("{url}{separator}context={}", encode(&context)));
    }
    let repo = repo?;
    let body = format!("{body}\n\n---\n{context}");
    Some(format!(
        "https://github.com/{repo}/issues/new?labels=retour&body={}",
        encode(&body)
    ))
}

/// Seules adresses ouvertes : `https://`, et `http://` vers la machine locale (site de dev).
fn is_openable_url(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    ["http://127.0.0.1", "http://localhost"]
        .iter()
        .any(|local| {
            url.strip_prefix(local)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/', '?']))
        })
}

/// Ouvre une adresse web dans le navigateur par défaut.
pub fn open_url(url: &str) -> Result<(), String> {
    if !is_openable_url(url) {
        return Err("url_not_allowed".into());
    }
    open_with_system(url)
}

/// Ouvre un dossier dans l'explorateur de fichiers.
fn open_folder(dir: &std::path::Path) -> Result<(), String> {
    if cfg!(target_os = "windows") {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    } else {
        open_with_system(&dir.to_string_lossy())
    }
}

/// Lance l'ouvreur du système SANS passer par un interpréteur de commandes : `cmd /C start`
/// coupait l'adresse au premier `&`.
fn open_with_system(target: &str) -> Result<(), String> {
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", target])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(target).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(target).spawn()
    };
    result.map(|_| ()).map_err(|e| e.to_string())
}

/// Remplace le dossier personnel par `~` (formes `/`, `\` et `\\` des journaux JSON) : un chemin
/// de média contient le nom de l'utilisateur.
fn redact_home(text: &str, home: &str) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    if home.is_empty() {
        return text.to_string();
    }
    let forward = home.replace('\\', "/");
    let backslash = home.replace('/', "\\");
    let escaped = backslash.replace('\\', "\\\\");
    // Le plus long d'abord : `C:\\Users\\a` contient `C:\Users\a` seulement une fois dédoublé.
    [escaped, backslash, forward]
        .iter()
        .fold(text.to_string(), |out, form| {
            out.replace(form.as_str(), "~")
        })
}

fn home_dir() -> Option<String> {
    let var = if cfg!(target_os = "windows") {
        "USERPROFILE"
    } else {
        "HOME"
    };
    std::env::var(var).ok()
}

/// Plafond des journaux joints (l'API en accepte 2 Mo) : la fin du fichier, la plus récente.
const MAX_LOG_BYTES: usize = 1_000_000;

/// Fin d'un texte d'au plus `max` octets, sans couper un caractère en deux.
fn tail_text(bytes: &[u8], max: usize) -> String {
    let start = bytes.len().saturating_sub(max);
    // `from_utf8_lossy` remplace un octet coupé en début de tranche par un caractère de remplacement.
    String::from_utf8_lossy(&bytes[start..]).into_owned()
}

/// Journal le plus récent du dossier des journaux, tronqué à sa fin.
fn read_recent_logs(app: &AppHandle) -> Option<String> {
    let dir = crate::paths::log_dir(app).ok()?;
    let newest = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .max_by_key(|(modified, _)| *modified)?;
    let bytes = std::fs::read(newest.1).ok()?;
    let logs = tail_text(&bytes, MAX_LOG_BYTES);
    Some(match home_dir() {
        Some(home) => redact_home(&logs, &home),
        None => logs,
    })
}

/// Ce qui part avec un retour, montré à l'utilisateur avant l'envoi.
#[derive(Debug, Clone, Serialize, Type)]
pub struct FeedbackContext {
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub plan: Plan,
    pub install_id: String,
    pub signed_in: bool,
    /// L'API Bobine est configurée : sinon le retour s'ouvre dans le navigateur.
    pub via_api: bool,
}

#[tauri::command]
#[specta::specta]
pub fn feedback_context(app: AppHandle) -> FeedbackContext {
    FeedbackContext {
        app_version: app.package_info().version.to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        plan: crate::account::current_plan(),
        install_id: crate::telemetry::install_id(&app),
        signed_in: crate::account::account_status().signed_in,
        via_api: crate::account::config().is_some(),
    }
}

/// Le retour saisi dans la fenêtre « Envoyer un retour ».
#[derive(Debug, Clone, Deserialize, Type)]
pub struct FeedbackInput {
    pub category: FeedbackCategory,
    pub message: String,
    /// Utile sans compte, pour répondre.
    pub contact_email: Option<String>,
    pub attach_logs: bool,
}

/// Où est parti le retour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackOutcome {
    /// Reçu par l'API Bobine.
    Sent,
    /// L'API n'est pas configurée ou n'a pas répondu : formulaire ou issue ouverts dans le navigateur.
    Opened,
}

/// Corps de l'issue de secours : sans journaux (le testeur les joint lui-même) et SANS e-mail,
/// car l'issue est publique. L'adresse ne part que vers l'API privée.
fn fallback_body(input: &FeedbackInput) -> String {
    format!("[{:?}] {}", input.category, input.message.trim())
}

/// Envoie le retour à l'API Bobine ; sans API ou en cas d'échec, ouvre le secours de V10.
#[tauri::command]
#[specta::specta]
pub async fn submit_feedback(
    input: FeedbackInput,
    app: AppHandle,
) -> Result<FeedbackOutcome, String> {
    let version = app.package_info().version.to_string();
    let sent = tauri::async_runtime::spawn_blocking({
        let (input, app, version) = (input.clone(), app.clone(), version.clone());
        move || -> Option<()> {
            let config = crate::account::config()?;
            let logs = if input.attach_logs {
                read_recent_logs(&app)
            } else {
                None
            };
            let body = FeedbackBody {
                category: input.category,
                message: input.message.trim().to_string(),
                contact_email: input
                    .contact_email
                    .map(|e| e.trim().to_string())
                    .filter(|e| !e.is_empty()),
                install_id: crate::telemetry::install_id(&app),
                app_version: version,
                os: std::env::consts::OS.to_string(),
                arch: std::env::consts::ARCH.to_string(),
                plan: crate::account::current_plan(),
                logs,
            };
            // Le jeton est facultatif : un retour sans compte est accepté.
            let token = crate::account::fresh_session().map(|s| s.access_token);
            match crate::account::send(&auth::feedback(&config, token.as_deref(), &body)) {
                Ok(_) => Some(()),
                Err(e) => {
                    tracing::warn!(detail = %e.detail, "retour non reçu par l'API, secours ouvert");
                    None
                }
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    if sent.is_some() {
        return Ok(FeedbackOutcome::Sent);
    }
    let url = feedback_url(FEEDBACK_URL, RELEASE_REPO, &version, &fallback_body(&input))
        .ok_or("no_feedback_target")?;
    open_url(&url)?;
    Ok(FeedbackOutcome::Opened)
}

#[tauri::command]
#[specta::specta]
pub fn open_logs_folder(app: AppHandle) -> Result<(), String> {
    let dir = crate::paths::log_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_folder(&dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attached_logs_keep_the_end_of_the_file_within_the_limit() {
        assert_eq!(tail_text(b"abcdef", 3), "def");
        assert_eq!(tail_text(b"abc", 10), "abc");
    }

    #[test]
    fn attached_logs_never_split_a_character_into_invalid_text() {
        // « é » fait 2 octets : couper au milieu laisse un caractère de remplacement, pas une panique.
        let text = tail_text("aéé".as_bytes(), 3);
        assert!(text.ends_with('é') && text.chars().count() <= 3);
    }

    #[test]
    fn the_public_fallback_body_never_carries_the_email() {
        let input = FeedbackInput {
            category: FeedbackCategory::Idea,
            message: " Une idée ".into(),
            contact_email: Some("a@b.fr".into()),
            attach_logs: true,
        };
        assert_eq!(fallback_body(&input), "[Idea] Une idée");
    }

    #[test]
    fn logs_lose_the_home_directory_in_every_path_form() {
        let logs =
            r#"open C:\Users\jane\v.mp4 and "C:\\Users\\jane\\v.mp4" and C:/Users/jane/v.mp4"#;
        assert_eq!(
            redact_home("a /Users/jane/v.mp4 b", "/Users/jane"),
            "a ~/v.mp4 b"
        );
        let windows = redact_home(logs, r"C:\Users\jane");
        assert!(!windows.contains("jane"), "{windows}");
        assert!(windows.contains("~\\v.mp4") && windows.contains("~/v.mp4"));
    }

    #[test]
    fn only_https_and_local_http_addresses_are_opened() {
        assert!(is_openable_url("https://bobine.app/tarifs?a=1&b=2"));
        assert!(is_openable_url("http://127.0.0.1:3000/tarifs"));
        assert!(is_openable_url("http://localhost:3000"));
        assert!(!is_openable_url("http://example.com"));
        assert!(!is_openable_url("http://localhost.evil.com/"));
        assert!(!is_openable_url("file:///etc/passwd"));
        assert!(!is_openable_url("javascript:alert(1)"));
        assert!(!is_openable_url("calc.exe"));
    }

    #[test]
    fn a_feedback_without_target_is_not_sent() {
        assert_eq!(feedback_url(None, None, "0.1.0", "Bonjour"), None);
    }

    #[test]
    fn a_github_feedback_carries_the_version_and_os_in_the_issue_body() {
        let url = feedback_url(None, Some("bobine/app"), "0.1.0", "Ce qui s'est passé")
            .unwrap_or_default();
        assert!(url.starts_with("https://github.com/bobine/app/issues/new?labels=retour&body="));
        assert!(url.contains("Bobine%200.1.0"));
        assert!(!url.contains(' '));
    }

    #[test]
    fn a_custom_form_receives_the_context_as_a_parameter() {
        let url = feedback_url(
            Some("https://tally.so/r/abc?x=1"),
            Some("bobine/app"),
            "0.1.0",
            "",
        )
        .unwrap_or_default();
        assert!(url.starts_with("https://tally.so/r/abc?x=1&context=Bobine%200.1.0"));
    }
}
