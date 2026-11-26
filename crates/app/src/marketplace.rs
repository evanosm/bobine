//! Marketplace des extensions (lot P3 de `docs/plugins/plan-v1.md`) : catalogue, installation et
//! mises à jour depuis l'API de genez.app (`/api/v1/extensions`, contrat dans
//! `genez-suite-web/src/server/api/CONTRACT.md`). Lire le catalogue et installer une extension
//! gratuite ne demandent AUCUN compte (règle US-2.1).
//!
//! Tout paquet téléchargé est vérifié avant d'être montré, puis à nouveau avant d'être installé :
//! signature Ed25519 de la marketplace (`extensions::MARKETPLACE_KEYS`), id et version attendus.
//! Un paquet de la marketplace non signé ou mal signé n'est jamais installé, même un thème.

use crate::extensions::{
    ExtensionPreview, ExtensionView, Extensions, MARKETPLACE_KEYS, app_version, install_package,
    preview_of, with_registry,
};
use editor_extensions::manifest::{ExtensionKind, Localized, Permission, is_extension_id};
use editor_extensions::{ExtError, Package, Source};
use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::Type;
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Manager, State};

/// Une extension du catalogue, telle que l'API la donne.
#[derive(Debug, Clone, Deserialize)]
struct ApiListing {
    id: String,
    kind: ExtensionKind,
    name: Localized,
    #[serde(default)]
    description: Localized,
    #[serde(default)]
    author: String,
    version: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    api: String,
    #[serde(default)]
    engines: Option<String>,
    #[serde(default)]
    downloads: u64,
}

/// Une extension du catalogue, telle que l'UI la montre.
#[derive(Debug, Clone, Serialize, Type)]
pub struct Listing {
    pub id: String,
    pub kind: ExtensionKind,
    pub name: Localized,
    pub description: Localized,
    pub author: String,
    pub version: String,
    pub size: u64,
    /// Permissions en clair (une permission inconnue de cette version est omise).
    pub permissions: Vec<Permission>,
    pub downloads: u64,
    /// Version installée sur cet ordinateur, s'il y en a une.
    pub installed: Option<String>,
    /// Cette version de Bobine peut la charger.
    pub supported: bool,
}

/// Une mise à jour disponible.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ExtensionUpdate {
    pub id: String,
    pub version: String,
}

fn api_base() -> Result<String, ExtError> {
    let config = crate::account::config().ok_or(ExtError::Unavailable)?;
    Ok(format!(
        "{}/v1/extensions",
        config.api_url.trim_end_matches('/')
    ))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

fn network(error: impl std::fmt::Display) -> ExtError {
    ExtError::Network {
        message: error.to_string(),
    }
}

/// Un id et une version sûrs à mettre dans une URL (rien d'autre n'y entre).
fn check_target(id: &str, version: &str) -> Result<(), ExtError> {
    if !is_extension_id(id) || semver::Version::parse(version).is_err() {
        return Err(ExtError::invalid("id", "unknown extension or version"));
    }
    Ok(())
}

/// Requête de recherche : `q` et `kind` encodés pour l'URL.
fn search_url(base: &str, query: &str, kind: Option<ExtensionKind>) -> String {
    let mut params = form_urlencoded::Serializer::new(String::new());
    let query = query.trim();
    if !query.is_empty() {
        params.append_pair("q", &query.chars().take(100).collect::<String>());
    }
    if let Some(kind) = kind {
        let name = match kind {
            ExtensionKind::Plugin => "plugin",
            ExtensionKind::Theme => "theme",
            ExtensionKind::Skill => "skill",
        };
        params.append_pair("kind", name);
    }
    let params = params.finish();
    if params.is_empty() {
        base.to_owned()
    } else {
        format!("{base}?{params}")
    }
}

fn to_listing(api: ApiListing, installed: Option<String>, bobine: &str) -> Listing {
    let supported = api.api == editor_extensions::manifest::API_VERSION
        && api.engines.as_deref().is_none_or(|range| {
            range.trim().is_empty()
                || matches!(
                    (semver::VersionReq::parse(range), semver::Version::parse(bobine)),
                    (Ok(req), Ok(v)) if req.matches(&v)
                )
        });
    Listing {
        id: api.id,
        kind: api.kind,
        name: api.name,
        description: api.description,
        author: api.author,
        version: api.version,
        size: api.size,
        permissions: api
            .permissions
            .iter()
            .filter_map(|p| Permission::parse(p).ok())
            .collect(),
        downloads: api.downloads,
        installed,
        supported,
    }
}

/// Cherche dans le catalogue (texte et sorte facultatifs).
#[tauri::command]
#[specta::specta]
pub async fn marketplace_search(
    query: String,
    kind: Option<ExtensionKind>,
    app: AppHandle,
    state: State<'_, Extensions>,
) -> Result<Vec<Listing>, ExtError> {
    let url = search_url(&api_base()?, &query, kind);
    let items =
        tauri::async_runtime::spawn_blocking(move || -> Result<Vec<ApiListing>, ExtError> {
            let mut response = agent().get(&url).call().map_err(network)?;
            if !response.status().is_success() {
                return Err(network(format!("status {}", response.status())));
            }
            #[derive(Deserialize)]
            struct Page {
                items: Vec<ApiListing>,
            }
            let page: Page = response.body_mut().read_json().map_err(network)?;
            Ok(page.items)
        })
        .await
        .map_err(ExtError::io)??;
    let bobine = app_version(&app);
    let installed = with_registry(&app, &state, |registry| registry.list())?;
    Ok(items
        .into_iter()
        .map(|item| {
            let version = installed
                .iter()
                .find(|e| e.id == item.id)
                .map(|e| e.version.clone());
            to_listing(item, version, &bobine)
        })
        .collect())
}

/// Dossier des paquets téléchargés en attente de confirmation.
fn downloads_dir(app: &AppHandle) -> Result<PathBuf, ExtError> {
    Ok(crate::paths::data_dir(app)
        .map_err(ExtError::io)?
        .join("extensions")
        .join(".downloads"))
}

fn download_path(app: &AppHandle, id: &str, version: &str) -> Result<PathBuf, ExtError> {
    Ok(downloads_dir(app)?.join(format!("{id}-{version}.bobine-ext")))
}

/// Lit un paquet de la marketplace et le vérifie : signature, id et version attendus.
fn verified(bytes: &[u8], id: &str, version: &str) -> Result<Package, ExtError> {
    let package = Package::from_zip(bytes)?;
    package.verify(MARKETPLACE_KEYS)?;
    if package.manifest.id != id || package.manifest.version != version {
        return Err(ExtError::invalid(
            "id",
            "the package is not the one requested",
        ));
    }
    Ok(package)
}

/// Télécharge une extension et la vérifie, puis dit ce qu'elle contient et demande (sans
/// l'installer : l'utilisateur confirme d'abord, `marketplace_install`).
#[tauri::command]
#[specta::specta]
pub async fn marketplace_fetch(
    id: String,
    version: String,
    app: AppHandle,
    state: State<'_, Extensions>,
) -> Result<ExtensionPreview, ExtError> {
    check_target(&id, &version)?;
    let url = format!("{}/{id}/versions/{version}/package", api_base()?);
    let path = download_path(&app, &id, &version)?;
    let (target_id, target_version) = (id.clone(), version.clone());
    let package = tauri::async_runtime::spawn_blocking(move || -> Result<Package, ExtError> {
        let mut response = agent().get(&url).call().map_err(network)?;
        if !response.status().is_success() {
            return Err(network(format!("status {}", response.status())));
        }
        // La taille annoncée peut mentir : lecture plafonnée au maximum d'un paquet.
        let bytes = response
            .body_mut()
            .with_config()
            .limit(editor_extensions::package::MAX_TOTAL_BYTES)
            .read_to_vec()
            .map_err(network)?;
        let package = verified(&bytes, &target_id, &target_version)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(ExtError::io)?;
        }
        std::fs::write(&path, &bytes).map_err(ExtError::io)?;
        Ok(package)
    })
    .await
    .map_err(ExtError::io)??;
    preview_of(&app, &state, &package, false)
}

/// Installe l'extension téléchargée par `marketplace_fetch`, après confirmation.
#[tauri::command]
#[specta::specta]
pub async fn marketplace_install(
    id: String,
    version: String,
    app: AppHandle,
    state: State<'_, Extensions>,
) -> Result<ExtensionView, ExtError> {
    check_target(&id, &version)?;
    let path = download_path(&app, &id, &version)?;
    let bytes = std::fs::read(&path).map_err(ExtError::io)?;
    // Vérifié à nouveau : le fichier a pu changer sur le disque depuis l'aperçu.
    let package = verified(&bytes, &id, &version)?;
    let view = install_package(&app, &state, &package, Source::Marketplace)?;
    let _ = std::fs::remove_file(&path);
    Ok(view)
}

/// Télécharge, vérifie et installe la dernière version publiée de `id`, sans confirmation : pour
/// les plugins maison installés par défaut (`default_plugins.rs`). Bloquant (réseau).
/// `NotInstalled` si la marketplace ne l'a pas ou si cette version de Bobine ne peut pas la charger.
pub(crate) fn install_latest(app: &AppHandle, id: &str) -> Result<ExtensionView, ExtError> {
    if !is_extension_id(id) {
        return Err(ExtError::invalid("id", "unknown extension"));
    }
    let base = api_base()?;
    let mut response = agent()
        .get(&format!("{base}/{id}"))
        .call()
        .map_err(network)?;
    let unknown = || ExtError::NotInstalled { id: id.to_owned() };
    if response.status().as_u16() == 404 {
        return Err(unknown());
    }
    if !response.status().is_success() {
        return Err(network(format!("status {}", response.status())));
    }
    #[derive(Deserialize)]
    struct Detail {
        listing: ApiListing,
    }
    let detail: Detail = response.body_mut().read_json().map_err(network)?;
    let listing = to_listing(detail.listing, None, &app_version(app));
    if listing.id != id || !listing.supported {
        return Err(unknown());
    }
    let version = listing.version;
    check_target(id, &version)?;
    let mut response = agent()
        .get(&format!("{base}/{id}/versions/{version}/package"))
        .call()
        .map_err(network)?;
    if !response.status().is_success() {
        return Err(network(format!("status {}", response.status())));
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(editor_extensions::package::MAX_TOTAL_BYTES)
        .read_to_vec()
        .map_err(network)?;
    let package = verified(&bytes, id, &version)?;
    install_package(
        app,
        &app.state::<Extensions>(),
        &package,
        Source::Marketplace,
    )
}

/// Mises à jour disponibles pour les extensions installées depuis la marketplace ou un fichier
/// (jamais celles du mode développeur).
#[tauri::command]
#[specta::specta]
pub async fn marketplace_updates(
    app: AppHandle,
    state: State<'_, Extensions>,
) -> Result<Vec<ExtensionUpdate>, ExtError> {
    let url = format!("{}/updates", api_base()?);
    let installed: Vec<_> = with_registry(&app, &state, |registry| registry.list())?
        .into_iter()
        .filter(|e| !matches!(e.source, Source::Dev { .. }))
        .map(|e| json!({ "id": e.id, "version": e.version }))
        .collect();
    if installed.is_empty() {
        return Ok(Vec::new());
    }
    let body = json!({ "bobine": app_version(&app), "installed": installed });
    tauri::async_runtime::spawn_blocking(move || -> Result<Vec<ExtensionUpdate>, ExtError> {
        let mut response = agent().post(&url).send_json(body).map_err(network)?;
        if !response.status().is_success() {
            return Err(network(format!("status {}", response.status())));
        }
        #[derive(Deserialize)]
        struct Updates {
            updates: Vec<ExtensionUpdate>,
        }
        let updates: Updates = response.body_mut().read_json().map_err(network)?;
        Ok(updates
            .updates
            .into_iter()
            .filter(|u| check_target(&u.id, &u.version).is_ok())
            .collect())
    })
    .await
    .map_err(ExtError::io)?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(api: &str, engines: Option<&str>) -> ApiListing {
        ApiListing {
            id: "genez.rose".into(),
            kind: ExtensionKind::Theme,
            name: [("en".to_string(), "Rose".to_string())].into(),
            description: Localized::new(),
            author: "Genez".into(),
            version: "1.0.0".into(),
            size: 3190,
            permissions: vec!["project:read".into(), "files:all".into()],
            api: api.into(),
            engines: engines.map(str::to_owned),
            downloads: 0,
        }
    }

    #[test]
    fn a_search_builds_an_encoded_url() {
        assert_eq!(
            search_url("https://x/api/v1/extensions", "", None),
            "https://x/api/v1/extensions"
        );
        assert_eq!(
            search_url(
                "https://x/api/v1/extensions",
                " rose & co ",
                Some(ExtensionKind::Theme)
            ),
            "https://x/api/v1/extensions?q=rose+%26+co&kind=theme"
        );
    }

    #[test]
    fn only_a_known_id_and_semver_reach_an_url() {
        assert!(check_target("genez.rose", "1.0.0").is_ok());
        assert!(check_target("../etc", "1.0.0").is_err());
        assert!(check_target("genez.rose", "1.0.0/../../x").is_err());
    }

    #[test]
    fn a_listing_says_whether_this_bobine_can_load_it_and_hides_unknown_permissions() {
        let ok = to_listing(listing("1", None), Some("0.9.0".into()), "0.3.5");
        assert!(ok.supported);
        assert_eq!(ok.permissions, vec![Permission::ProjectRead]);
        assert_eq!(ok.installed.as_deref(), Some("0.9.0"));
        assert!(!to_listing(listing("2", None), None, "0.3.5").supported);
        assert!(!to_listing(listing("1", Some(">=9.0.0")), None, "0.3.5").supported);
        assert!(to_listing(listing("1", Some(">=0.3.0")), None, "0.3.5").supported);
    }

    #[test]
    fn a_package_from_the_marketplace_must_be_signed_and_be_the_one_requested() {
        // Paquet non signé : refusé, même si c'est un thème.
        let mut out = std::io::Cursor::new(Vec::new());
        {
            use std::io::Write;
            let mut zip = zip::ZipWriter::new(&mut out);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("bobine.json", options).ok();
            zip.write_all(
                br##"{"id":"genez.rose","kind":"theme","name":{"en":"Rose"},"version":"1.0.0","api":"1","theme":"theme.json"}"##,
            )
            .ok();
            zip.start_file("theme.json", options).ok();
            zip.write_all(br##"{"dark":{"--color-bg":"#101010"}}"##)
                .ok();
            zip.finish().ok();
        }
        let bytes = out.into_inner();
        assert_eq!(
            verified(&bytes, "genez.rose", "1.0.0").err(),
            Some(ExtError::Signature)
        );
    }
}
