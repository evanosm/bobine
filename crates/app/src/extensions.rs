//! Extensions (plugins, thèmes, skills) côté app, lot P1 de `docs/plugins/plan-v1.md` : le
//! registre sur le disque (`<données>/extensions`, crate `editor-extensions`), les commandes de
//! l'UI (lister, examiner un fichier, installer, activer, désinstaller), le thème actif et les
//! skills donnés à Bob.
//!
//! Signature : un PLUGIN (du code) ne s'installe que signé par la marketplace, ou en mode
//! développeur (dossier local, bandeau visible). Un thème ou un skill n'exécute rien : il
//! s'installe aussi depuis un fichier non signé, signalé « non vérifié ».

use editor_extensions::manifest::{ExtensionKind, Localized, Permission};
use editor_extensions::{ExtError, Installed, Package, Registry, Source, Theme};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

/// Clé publique Ed25519 de la marketplace Genez (lot P3, 2026-11-26) : elle signe chaque paquet
/// publié. La clé privée n'est dans aucun dépôt (secret du Worker de genez.app, copie locale de
/// l'utilisateur). Une nouvelle clé s'AJOUTE ici avant de remplacer l'ancienne côté serveur.
const MARKETPLACE_KEY_2026: [u8; 32] = [
    0x52, 0xb6, 0x19, 0x62, 0x6e, 0x2b, 0x0f, 0xee, 0x2c, 0x5b, 0x1e, 0xc6, 0x02, 0xd9, 0x11, 0x09,
    0x98, 0x5a, 0xeb, 0x4d, 0xab, 0x10, 0x98, 0xae, 0x2d, 0x32, 0x6b, 0x59, 0x87, 0x07, 0x93, 0x66,
];
pub(crate) const MARKETPLACE_KEYS: &[&[u8]] = &[&MARKETPLACE_KEY_2026];

/// Une archive `.bobine-ext` dépasse rarement quelques Mo ; au-delà du plafond d'un paquet, refus.
const MAX_ARCHIVE_BYTES: u64 = editor_extensions::package::MAX_TOTAL_BYTES;

/// Le registre, derrière un verrou : deux installations ne s'écrivent pas l'une sur l'autre.
pub struct Extensions(Mutex<Option<Registry>>);

impl Extensions {
    pub fn new() -> Extensions {
        Extensions(Mutex::new(None))
    }

    /// Dossier et manifeste d'un plugin activé que cette version de Bobine sait charger : seul un
    /// tel plugin est servi à une iframe (`extension_protocol`).
    pub fn enabled_plugin(
        &self,
        app: &AppHandle,
        id: &str,
    ) -> Result<(PathBuf, editor_extensions::Manifest), ExtError> {
        let version = app_version(app);
        with_registry(app, self, |registry| {
            let (dir, manifest) = registry.enabled_plugin(id)?;
            if manifest.supports(&version) {
                Ok((dir, manifest))
            } else {
                Err(ExtError::NotInstalled { id: id.to_owned() })
            }
        })
    }
}

pub(crate) fn with_registry<T>(
    app: &AppHandle,
    state: &Extensions,
    f: impl FnOnce(&Registry) -> Result<T, ExtError>,
) -> Result<T, ExtError> {
    let mut guard = state.0.lock().unwrap_or_else(|p| p.into_inner());
    if guard.is_none() {
        let root = crate::paths::data_dir(app)
            .map_err(ExtError::io)?
            .join("extensions");
        *guard = Some(Registry::new(root));
    }
    match guard.as_ref() {
        Some(registry) => f(registry),
        None => Err(ExtError::io("no registry")),
    }
}

/// Une extension installée, avec ce que l'UI doit savoir en plus.
#[derive(Debug, Clone, Serialize, Type)]
pub struct ExtensionView {
    pub extension: Installed,
    /// Cette version de Bobine peut la charger (sinon : « Mettre Bobine à jour »).
    pub supported: bool,
    /// Plugin : il a une logique (`main`) à lancer dans son iframe isolée.
    pub has_main: bool,
    /// Plugin : sa page d'interface (chemin dans le paquet), affichée dans ses panneaux.
    pub ui: Option<String>,
    /// Icône du manifeste (chemin dans le paquet, servi par `bobine-ext`), montrée dans les menus.
    pub icon: Option<String>,
    /// Plugin : commandes, panneaux, menus et réglages qu'il ajoute.
    pub contributes: editor_extensions::manifest::Contributions,
}

/// Ce qu'un fichier ou un dossier contient, montré AVANT l'installation.
#[derive(Debug, Clone, Serialize, Type)]
pub struct ExtensionPreview {
    pub id: String,
    pub kind: ExtensionKind,
    pub name: Localized,
    pub description: Localized,
    pub author: String,
    pub version: String,
    /// Version déjà installée, si c'est une mise à jour.
    pub installed_version: Option<String>,
    pub permissions: Vec<Permission>,
    /// Permissions qu'une mise à jour ajoute (à confirmer).
    pub new_permissions: Vec<Permission>,
    /// Signée par la marketplace.
    pub signed: bool,
    /// Installable par ce chemin (un plugin non signé ne l'est qu'en mode développeur).
    pub installable: bool,
    pub supported: bool,
    pub size: u64,
}

/// Le registre a changé : l'UI relit la liste, le thème et les menus.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ExtensionsChanged;

fn read_package(path: &Path) -> Result<Package, ExtError> {
    let meta = std::fs::metadata(path).map_err(ExtError::io)?;
    if meta.is_dir() {
        return Package::from_dir(path);
    }
    if !meta.is_file() || meta.len() > MAX_ARCHIVE_BYTES {
        return Err(ExtError::package("not a regular file, or too big"));
    }
    Package::from_zip(&std::fs::read(path).map_err(ExtError::io)?)
}

pub(crate) fn app_version(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Installable ? Un plugin demande une signature, sauf en mode développeur.
fn allowed(kind: ExtensionKind, signed: bool, dev: bool) -> bool {
    signed || dev || kind != ExtensionKind::Plugin
}

#[tauri::command]
#[specta::specta]
pub async fn list_extensions(
    app: AppHandle,
    state: State<'_, Extensions>,
) -> Result<Vec<ExtensionView>, ExtError> {
    let version = app_version(&app);
    with_registry(&app, &state, |registry| {
        Ok(registry
            .list()?
            .into_iter()
            .map(|installed| {
                // Le manifeste seul (sans lire les fichiers) : un plugin peut peser lourd.
                let manifest = registry
                    .dir_of(&installed.id)
                    .and_then(|dir| editor_extensions::package::manifest_in_dir(&dir))
                    .ok();
                ExtensionView {
                    extension: installed,
                    supported: manifest.as_ref().is_some_and(|m| m.supports(&version)),
                    has_main: manifest.as_ref().is_some_and(|m| m.main.is_some()),
                    ui: manifest.as_ref().and_then(|m| m.ui.clone()),
                    icon: manifest.as_ref().and_then(|m| m.icon.clone()),
                    contributes: manifest.map(|m| m.contributes).unwrap_or_default(),
                }
            })
            .collect())
    })
}

/// Examine un fichier `.bobine-ext` ou un dossier (`dev`) avant de l'installer.
#[tauri::command]
#[specta::specta]
pub async fn inspect_extension(
    path: String,
    dev: bool,
    app: AppHandle,
    state: State<'_, Extensions>,
) -> Result<ExtensionPreview, ExtError> {
    let package = tauri::async_runtime::spawn_blocking(move || read_package(Path::new(&path)))
        .await
        .map_err(ExtError::io)??;
    preview_of(&app, &state, &package, dev)
}

/// Ce qu'un paquet contient et demande, montré avant l'installation (fichier ou marketplace).
pub(crate) fn preview_of(
    app: &AppHandle,
    state: &Extensions,
    package: &Package,
    dev: bool,
) -> Result<ExtensionPreview, ExtError> {
    let signed = package.verify(MARKETPLACE_KEYS).is_ok();
    let m = &package.manifest;
    let version = app_version(app);
    with_registry(app, state, |registry| {
        let installed_version = registry
            .list()?
            .into_iter()
            .find(|e| e.id == m.id)
            .map(|e| e.version);
        Ok(ExtensionPreview {
            id: m.id.clone(),
            kind: m.kind,
            name: m.name.clone(),
            description: m.description.clone(),
            author: m.author.clone(),
            version: m.version.clone(),
            installed_version,
            permissions: m.typed_permissions(),
            new_permissions: registry.new_permissions(m)?,
            signed,
            installable: allowed(m.kind, signed, dev),
            supported: m.supports(&version),
            size: package.size(),
        })
    })
}

/// Installe après confirmation de l'utilisateur (l'UI a montré `inspect_extension`).
#[tauri::command]
#[specta::specta]
pub async fn install_extension(
    path: String,
    dev: bool,
    app: AppHandle,
    state: State<'_, Extensions>,
) -> Result<ExtensionView, ExtError> {
    let source_path = PathBuf::from(&path);
    let package = tauri::async_runtime::spawn_blocking(move || read_package(&source_path))
        .await
        .map_err(ExtError::io)??;
    let signed = package.verify(MARKETPLACE_KEYS).is_ok();
    if !allowed(package.manifest.kind, signed, dev) {
        return Err(ExtError::Signature);
    }
    let source = if dev {
        if !Path::new(&path).is_dir() {
            return Err(ExtError::package("developer mode loads a folder"));
        }
        Source::Dev { path }
    } else {
        Source::File
    };
    install_package(&app, &state, &package, source)
}

/// Installe un paquet déjà vérifié par l'appelant (signature ou mode développeur).
pub(crate) fn install_package(
    app: &AppHandle,
    state: &Extensions,
    package: &Package,
    source: Source,
) -> Result<ExtensionView, ExtError> {
    let version = app_version(app);
    let supported = package.manifest.supports(&version);
    // Une mise à jour remplace peut-être le programme natif : l'ancien worker s'arrête avant
    // (sous Windows, un exécutable lancé ne peut pas être supprimé).
    crate::native_worker::stop(app, &package.manifest.id);
    let installed = with_registry(app, state, |registry| registry.install(package, source))?;
    // Ressources gardées entre les versions, sauf celles que la nouvelle ne déclare plus.
    crate::plugin_resources::prune(app, &installed.id, &package.manifest.resources);
    tracing::info!(id = %installed.id, version = %installed.version, kind = ?installed.kind, source = ?installed.source, "extension installée");
    changed(app);
    Ok(ExtensionView {
        extension: installed,
        supported,
        has_main: package.manifest.main.is_some(),
        ui: package.manifest.ui.clone(),
        icon: package.manifest.icon.clone(),
        contributes: package.manifest.contributes.clone(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn set_extension_enabled(
    id: String,
    enabled: bool,
    app: AppHandle,
    state: State<'_, Extensions>,
) -> Result<(), ExtError> {
    with_registry(&app, &state, |registry| registry.set_enabled(&id, enabled))?;
    if !enabled {
        crate::native_worker::stop(&app, &id);
        crate::cloud_render::cancel_plugin(&app, &id);
    }
    changed(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn uninstall_extension(
    id: String,
    app: AppHandle,
    state: State<'_, Extensions>,
) -> Result<(), ExtError> {
    crate::native_worker::stop(&app, &id);
    crate::cloud_render::cancel_plugin(&app, &id);
    with_registry(&app, &state, |registry| registry.uninstall(&id))?;
    tracing::info!(%id, "extension désinstallée");
    changed(&app);
    Ok(())
}

/// Le thème actif (tokens clairs et sombres), appliqué par l'UI ; `None` : le thème de Bobine.
#[tauri::command]
#[specta::specta]
pub async fn active_theme(
    app: AppHandle,
    state: State<'_, Extensions>,
) -> Result<Option<Theme>, ExtError> {
    let version = app_version(&app);
    with_registry(&app, &state, |registry| {
        Ok(registry.active_theme(&version)?.map(|(_, theme)| theme))
    })
}

/// Les tokens d'un thème installé SANS l'activer (vignettes du sélecteur de thème) ; `None` si ce
/// n'est pas un thème ou si cette version de Bobine ne sait pas le charger.
#[tauri::command]
#[specta::specta]
pub async fn extension_theme(
    id: String,
    app: AppHandle,
    state: State<'_, Extensions>,
) -> Result<Option<Theme>, ExtError> {
    let version = app_version(&app);
    with_registry(&app, &state, |registry| registry.theme(&id, &version))
}

/// Consignes des skills choisis dans la conversation (`chosen`) pour Bob, nom dans la langue de
/// l'interface. Une erreur de lecture ne bloque jamais une demande : Bob répond simplement sans skill.
pub fn active_skills(
    app: &AppHandle,
    language: &str,
    chosen: &[String],
) -> Vec<editor_ai::agent::SkillPrompt> {
    let state = app.state::<Extensions>();
    let version = app_version(app);
    with_registry(app, &state, |registry| {
        registry.active_skills(&version, chosen)
    })
    .unwrap_or_default()
    .into_iter()
    .map(|(_, name, text)| editor_ai::agent::SkillPrompt {
        name: editor_extensions::manifest::localized(&name, language).to_owned(),
        instructions: text,
    })
    .collect()
}

/// Tous les skills activés et compatibles, pour un client MCP (prompts et `get_skill`), en
/// anglais : c'est une IA qui les lit. Erreur de lecture = aucun skill, jamais un échec.
pub fn mcp_skills(app: &AppHandle) -> Vec<editor_ai::mcp::McpSkill> {
    let state = app.state::<Extensions>();
    let version = app_version(app);
    with_registry(app, &state, |registry| registry.enabled_skills(&version))
        .unwrap_or_default()
        .into_iter()
        .map(|s| editor_ai::mcp::McpSkill {
            name: editor_extensions::manifest::localized(&s.name, "en").to_owned(),
            description: editor_extensions::manifest::localized(&s.description, "en").to_owned(),
            id: s.id,
            instructions: s.text,
        })
        .collect()
}

fn changed(app: &AppHandle) {
    if let Err(e) = ExtensionsChanged.emit(app) {
        tracing::warn!(error = %e, "événement ExtensionsChanged non émis");
    }
}

#[cfg(test)]
mod tests {
    use super::allowed;
    use editor_extensions::ExtensionKind;

    #[test]
    fn an_unsigned_plugin_installs_only_in_developer_mode() {
        assert!(!allowed(ExtensionKind::Plugin, false, false));
        assert!(allowed(ExtensionKind::Plugin, false, true));
        assert!(allowed(ExtensionKind::Plugin, true, false));
    }

    #[test]
    fn themes_and_skills_run_no_code_and_install_unsigned() {
        assert!(allowed(ExtensionKind::Theme, false, false));
        assert!(allowed(ExtensionKind::Skill, false, false));
    }
}
