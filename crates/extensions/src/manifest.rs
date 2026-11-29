//! Manifeste d'une extension (`bobine.json`) : ce qu'elle est, ce qu'elle demande, ce qu'elle
//! ajoute. Un manifeste reçu est HOSTILE : tout est validé avant installation (identifiant,
//! chemins, permissions, références croisées), et rien n'est exécuté ici.

use crate::error::ExtError;
use crate::resources::Resource;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{BTreeMap, BTreeSet};

/// Nom du manifeste à la racine d'un paquet.
pub const MANIFEST_FILE: &str = "bobine.json";
/// Version de l'API de plugin que cette version de Bobine sait charger.
pub const API_VERSION: &str = "1";

/// Plugin (du code isolé), thème (des couleurs) ou skill (des consignes pour Bob).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionKind {
    Plugin,
    Theme,
    Skill,
}

/// Texte par langue (`fr`, `en`) ; `en` est obligatoire, c'est le repli.
pub type Localized = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Manifest {
    /// `auteur.nom`, en minuscules : `genez.scaline`.
    pub id: String,
    pub kind: ExtensionKind,
    pub name: Localized,
    #[serde(default)]
    pub description: Localized,
    #[serde(default)]
    pub author: String,
    /// Semver : `1.2.0`.
    pub version: String,
    /// Version de l'API de plugin visée (`1`).
    pub api: String,
    #[serde(default)]
    pub engines: Engines,
    /// Permissions demandées, montrées en clair à l'installation (voir `Permission`).
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub contributes: Contributions,
    /// Plugin : le code de la logique (exécuté dans un Worker isolé).
    #[serde(default)]
    pub main: Option<String>,
    /// Plugin : l'interface (iframe isolée), optionnelle.
    #[serde(default)]
    pub ui: Option<String>,
    /// Plugin maison : un programme natif par plateforme (`darwin-arm64`, `windows-x64`…), lancé
    /// hors du processus de Bobine (lot P4).
    #[serde(default)]
    pub native: BTreeMap<String, String>,
    /// Thème : le fichier des tokens.
    #[serde(default)]
    pub theme: Option<String>,
    /// Skill : les consignes pour Bob (Markdown).
    #[serde(default)]
    pub skill: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    /// Plugin : fichiers téléchargés par Bobine au premier usage, avec l'accord de l'utilisateur
    /// (poids de modèles, bibliothèque native), épinglés par leur somme (lot 0.6.6-R).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resources: Vec<Resource>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct Engines {
    /// Versions de Bobine compatibles, au format semver (`>=0.4.0`). Vide : toutes.
    #[serde(default)]
    pub bobine: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct Contributions {
    #[serde(default)]
    pub commands: Vec<CommandContribution>,
    #[serde(default)]
    pub panels: Vec<PanelContribution>,
    /// Menus où les commandes apparaissent : `plugins` (menu Plugins), `clip` (clic droit sur un
    /// clip), `timeline` (clic droit sur la timeline).
    #[serde(default)]
    pub menus: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub settings: Vec<SettingContribution>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CommandContribution {
    pub id: String,
    pub title: Localized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PanelPlace {
    Library,
    Inspector,
    /// Prend toute la zone de l'image tant qu'il est ouvert (0.6.5) ; un seul par plugin.
    Stage,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PanelContribution {
    pub id: String,
    pub title: Localized,
    #[serde(rename = "where")]
    pub place: PanelPlace,
}

/// Réglage déclaré : Bobine en génère le panneau (le plugin n'a pas à dessiner ses réglages).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SettingContribution {
    Toggle {
        id: String,
        label: Localized,
        default: bool,
    },
    Number {
        id: String,
        label: Localized,
        default: f64,
        min: f64,
        max: f64,
    },
    Choice {
        id: String,
        label: Localized,
        default: String,
        choices: Vec<String>,
    },
    Text {
        id: String,
        label: Localized,
        default: String,
    },
}

impl SettingContribution {
    pub fn id(&self) -> &str {
        match self {
            SettingContribution::Toggle { id, .. }
            | SettingContribution::Number { id, .. }
            | SettingContribution::Choice { id, .. }
            | SettingContribution::Text { id, .. } => id,
        }
    }
}

/// Ce qu'une extension peut demander. La liste est FERMÉE : une permission inconnue refuse le
/// manifeste (elle viendrait d'une version plus récente de l'API, ou d'une erreur).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Permission {
    /// Lire le projet (pistes, clips, médias, transcripts).
    ProjectRead,
    /// Modifier le projet, toujours par la Command API (annulable).
    ProjectWrite,
    /// Recevoir les images décodées des clips (suivi, agrandissement).
    MediaFrames,
    /// Parler à ce domaine (HTTPS seulement, par l'app).
    Network { domain: String },
    /// Lancer son programme natif hors processus (plugins maison signés en v1).
    NativeWorker,
    /// Envoyer des clips au rendu cloud de Bobine, payé en crédits (`cloud.render.*`,
    /// `docs/plugins/cloud-gpu.md` §5.1). Réservée aux paquets publiés par un admin, comme
    /// `native:worker` ; l'app la refuse aussi à un paquet installé depuis un fichier.
    CloudRender,
}

impl Permission {
    pub fn parse(text: &str) -> Result<Permission, ExtError> {
        match text {
            "project:read" => Ok(Permission::ProjectRead),
            "project:write" => Ok(Permission::ProjectWrite),
            "media:frames" => Ok(Permission::MediaFrames),
            "native:worker" => Ok(Permission::NativeWorker),
            "cloud:render" => Ok(Permission::CloudRender),
            _ => match text.strip_prefix("network:") {
                Some(domain) if is_domain(domain) => Ok(Permission::Network {
                    domain: domain.to_owned(),
                }),
                _ => Err(ExtError::invalid(
                    "permissions",
                    format!("unknown permission `{text}`"),
                )),
            },
        }
    }
}

impl Manifest {
    /// Lit et valide un manifeste. `files` : les chemins présents dans le paquet, pour vérifier
    /// que chaque fichier cité existe.
    pub fn parse(json: &[u8], files: &BTreeSet<String>) -> Result<Manifest, ExtError> {
        let manifest: Manifest = serde_json::from_slice(json)
            .map_err(|e| ExtError::invalid("bobine.json", e.to_string()))?;
        manifest.validate(files)?;
        Ok(manifest)
    }

    /// Les permissions, typées (déjà validées par `parse`).
    pub fn typed_permissions(&self) -> Vec<Permission> {
        let mut list: Vec<Permission> = self
            .permissions
            .iter()
            .filter_map(|p| Permission::parse(p).ok())
            .collect();
        list.sort();
        list.dedup();
        list
    }

    /// Le texte dans la langue demandée, sinon en anglais.
    pub fn display_name(&self, language: &str) -> &str {
        localized(&self.name, language)
    }

    /// Cette version de Bobine peut-elle charger l'extension ?
    pub fn supports(&self, bobine_version: &str) -> bool {
        if self.api != API_VERSION {
            return false;
        }
        if self.engines.bobine.trim().is_empty() {
            return true;
        }
        match (
            semver::VersionReq::parse(&self.engines.bobine),
            semver::Version::parse(bobine_version),
        ) {
            (Ok(req), Ok(version)) => req.matches(&version),
            _ => false,
        }
    }

    fn validate(&self, files: &BTreeSet<String>) -> Result<(), ExtError> {
        if !is_extension_id(&self.id) {
            return Err(ExtError::invalid(
                "id",
                "expected `author.name` in lowercase letters, digits and dashes",
            ));
        }
        if semver::Version::parse(&self.version).is_err() {
            return Err(ExtError::invalid("version", "expected semver, e.g. 1.2.0"));
        }
        if !self.engines.bobine.trim().is_empty()
            && semver::VersionReq::parse(&self.engines.bobine).is_err()
        {
            return Err(ExtError::invalid(
                "engines.bobine",
                "expected a semver range",
            ));
        }
        check_localized("name", &self.name, 60)?;
        if !self.description.is_empty() {
            check_localized("description", &self.description, 400)?;
        }
        if self.author.chars().count() > 80 {
            return Err(ExtError::invalid("author", "80 characters at most"));
        }
        let mut permissions = Vec::new();
        for p in &self.permissions {
            permissions.push(Permission::parse(p)?);
        }

        // Chaque fichier cité doit exister dans le paquet, sous un chemin sûr.
        let cited = self
            .main
            .iter()
            .chain(&self.ui)
            .chain(&self.theme)
            .chain(&self.skill)
            .chain(&self.icon)
            .chain(self.native.values());
        for path in cited {
            if !is_safe_path(path) || !files.contains(path) {
                return Err(ExtError::invalid(
                    "files",
                    format!("`{path}` is missing or not a relative path inside the package"),
                ));
            }
        }

        match self.kind {
            ExtensionKind::Plugin if self.main.is_none() => {
                return Err(ExtError::invalid(
                    "main",
                    "a plugin needs its `main` script",
                ));
            }
            ExtensionKind::Theme if self.theme.is_none() => {
                return Err(ExtError::invalid("theme", "a theme needs its `theme` file"));
            }
            ExtensionKind::Skill if self.skill.is_none() => {
                return Err(ExtError::invalid("skill", "a skill needs its `skill` file"));
            }
            _ => {}
        }
        // Thèmes et skills n'exécutent rien : ni code, ni contributions, ni permissions.
        if self.kind != ExtensionKind::Plugin
            && (self.main.is_some()
                || self.ui.is_some()
                || !self.native.is_empty()
                || !self.permissions.is_empty()
                || !self.resources.is_empty()
                || self.contributes != Contributions::default())
        {
            return Err(ExtError::invalid(
                "kind",
                "only a plugin can run code, declare permissions, resources or contributions",
            ));
        }
        crate::resources::validate(&self.resources)?;
        if !self.native.is_empty() && !permissions.contains(&Permission::NativeWorker) {
            return Err(ExtError::invalid(
                "native",
                "a native worker needs the `native:worker` permission",
            ));
        }
        for platform in self.native.keys() {
            if !PLATFORMS.contains(&platform.as_str()) {
                return Err(ExtError::invalid(
                    "native",
                    format!("unknown platform `{platform}`"),
                ));
            }
        }
        self.validate_contributions()
    }

    fn validate_contributions(&self) -> Result<(), ExtError> {
        let c = &self.contributes;
        let mut ids = BTreeSet::new();
        for command in &c.commands {
            check_local_id("contributes.commands", &command.id, &mut ids)?;
            check_localized("contributes.commands.title", &command.title, 60)?;
        }
        for panel in &c.panels {
            check_local_id("contributes.panels", &panel.id, &mut ids)?;
            check_localized("contributes.panels.title", &panel.title, 40)?;
        }
        let stages = c.panels.iter().filter(|p| p.place == PanelPlace::Stage);
        if stages.count() > 1 {
            return Err(ExtError::invalid(
                "contributes.panels",
                "a plugin declares at most one `stage` panel",
            ));
        }
        let commands: BTreeSet<&str> = c.commands.iter().map(|x| x.id.as_str()).collect();
        for (menu, entries) in &c.menus {
            if !MENUS.contains(&menu.as_str()) {
                return Err(ExtError::invalid(
                    "contributes.menus",
                    format!("unknown menu `{menu}`"),
                ));
            }
            if let Some(missing) = entries.iter().find(|e| !commands.contains(e.as_str())) {
                return Err(ExtError::invalid(
                    "contributes.menus",
                    format!("`{missing}` is not a declared command"),
                ));
            }
        }
        let mut settings = BTreeSet::new();
        for setting in &c.settings {
            check_local_id("contributes.settings", setting.id(), &mut settings)?;
            let valid = match setting {
                SettingContribution::Toggle { label, .. }
                | SettingContribution::Text { label, .. } => {
                    check_localized("contributes.settings.label", label, 60).is_ok()
                }
                SettingContribution::Number {
                    label,
                    default,
                    min,
                    max,
                    ..
                } => {
                    check_localized("contributes.settings.label", label, 60).is_ok()
                        && min.is_finite()
                        && max.is_finite()
                        && min <= default
                        && default <= max
                }
                SettingContribution::Choice {
                    label,
                    default,
                    choices,
                    ..
                } => {
                    check_localized("contributes.settings.label", label, 60).is_ok()
                        && choices.contains(default)
                }
            };
            if !valid {
                return Err(ExtError::invalid(
                    "contributes.settings",
                    format!(
                        "setting `{}`: label, range or default is invalid",
                        setting.id()
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// Plateformes des programmes natifs.
pub const PLATFORMS: [&str; 5] = [
    "darwin-arm64",
    "darwin-x64",
    "windows-x64",
    "linux-x64",
    "linux-arm64",
];
const MENUS: [&str; 3] = ["plugins", "clip", "timeline"];

pub fn localized<'a>(text: &'a Localized, language: &str) -> &'a str {
    let short = language.split(['-', '_']).next().unwrap_or(language);
    text.get(short)
        .or_else(|| text.get("en"))
        .map(String::as_str)
        .unwrap_or("")
}

fn check_localized(field: &str, text: &Localized, max: usize) -> Result<(), ExtError> {
    let english = text.get("en").map(|s| s.trim()).unwrap_or("");
    if english.is_empty() {
        return Err(ExtError::invalid(field, "an `en` text is required"));
    }
    for (language, value) in text {
        let known = language.len() == 2 && language.chars().all(|c| c.is_ascii_lowercase());
        if !known || value.chars().count() > max || value.chars().any(char::is_control) {
            return Err(ExtError::invalid(
                field,
                format!(
                    "`{language}`: two-letter language, {max} characters at most, no control characters"
                ),
            ));
        }
    }
    Ok(())
}

fn check_local_id(field: &str, id: &str, seen: &mut BTreeSet<String>) -> Result<(), ExtError> {
    let valid = !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid || !seen.insert(id.to_owned()) {
        return Err(ExtError::invalid(
            field,
            format!("id `{id}` is invalid or repeated"),
        ));
    }
    Ok(())
}

/// `auteur.nom` : deux segments en minuscules, chiffres et tirets, 64 caractères au plus.
pub fn is_extension_id(id: &str) -> bool {
    let segment = |s: &str| {
        !s.is_empty()
            && !s.starts_with('-')
            && !s.ends_with('-')
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    let parts: Vec<&str> = id.split('.').collect();
    id.len() <= 64 && parts.len() == 2 && parts.iter().all(|p| segment(p))
}

/// Chemin relatif sous la racine du paquet : ni absolu, ni `..`, ni `\`, ni lecteur Windows.
pub fn is_safe_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 200
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.contains(':')
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn is_domain(domain: &str) -> bool {
    let labels: Vec<&str> = domain.split('.').collect();
    domain.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn plugin_json() -> serde_json::Value {
        serde_json::json!({
            "id": "genez.scaline",
            "kind": "plugin",
            "name": {"fr": "Scaline", "en": "Scaline"},
            "version": "1.2.0",
            "api": "1",
            "engines": {"bobine": ">=0.4.0"},
            "permissions": ["project:read", "project:write", "media:frames", "native:worker"],
            "contributes": {
                "commands": [{"id": "upscale", "title": {"fr": "Agrandir en 4K", "en": "Upscale to 4K"}}],
                "panels": [{"id": "scaline", "title": {"en": "Scaline"}, "where": "library"}],
                "menus": {"clip": ["upscale"]},
                "settings": [{"type": "choice", "id": "model", "label": {"en": "Model"}, "default": "fast", "choices": ["fast", "quality"]}]
            },
            "main": "dist/main.js",
            "native": {"darwin-arm64": "bin/worker"}
        })
    }

    fn parse(value: &serde_json::Value, present: &[&str]) -> Result<Manifest, ExtError> {
        Manifest::parse(value.to_string().as_bytes(), &files(present))
    }

    #[test]
    fn a_complete_plugin_manifest_is_accepted_with_typed_permissions() {
        let m = parse(&plugin_json(), &["dist/main.js", "bin/worker"]).unwrap();
        assert_eq!(m.display_name("fr-FR"), "Scaline");
        assert_eq!(
            m.typed_permissions(),
            vec![
                Permission::ProjectRead,
                Permission::ProjectWrite,
                Permission::MediaFrames,
                Permission::NativeWorker
            ]
        );
        assert!(m.supports("0.4.1"));
        assert!(!m.supports("0.3.3"));
    }

    #[test]
    fn a_cited_file_missing_from_the_package_refuses_the_manifest() {
        let error = parse(&plugin_json(), &["dist/main.js"]).unwrap_err();
        assert_eq!(error.field(), Some("files"));
    }

    #[test]
    fn paths_that_leave_the_package_are_refused() {
        for path in [
            "../x.js",
            "/etc/passwd",
            "a/../../b",
            "C:/x.js",
            "a\\b.js",
            "./a.js",
            "",
        ] {
            assert!(!is_safe_path(path), "{path}");
        }
        assert!(is_safe_path("dist/main.js"));
    }

    #[test]
    fn an_unknown_permission_refuses_the_manifest() {
        let mut json = plugin_json();
        json["permissions"] = serde_json::json!(["files:all"]);
        assert_eq!(
            parse(&json, &["dist/main.js", "bin/worker"])
                .unwrap_err()
                .field(),
            Some("permissions")
        );
        assert_eq!(
            Permission::parse("network:api.example.com").unwrap(),
            Permission::Network {
                domain: "api.example.com".into()
            }
        );
        assert!(Permission::parse("network:localhost").is_err());
        assert!(Permission::parse("network:http://x.com").is_err());
    }

    #[test]
    fn the_cloud_render_permission_is_known_and_typed() {
        let mut json = plugin_json();
        json["permissions"] = serde_json::json!(["cloud:render", "native:worker"]);
        let m = parse(&json, &["dist/main.js", "bin/worker"]).unwrap();
        assert_eq!(
            m.typed_permissions(),
            vec![Permission::NativeWorker, Permission::CloudRender]
        );
        assert!(Permission::parse("cloud:upload").is_err());
        assert!(Permission::parse("cloud").is_err());
    }

    #[test]
    fn a_native_worker_needs_its_permission() {
        let mut json = plugin_json();
        json["permissions"] = serde_json::json!(["project:read"]);
        assert_eq!(
            parse(&json, &["dist/main.js", "bin/worker"])
                .unwrap_err()
                .field(),
            Some("native")
        );
    }

    #[test]
    fn a_theme_or_a_skill_cannot_run_code_or_ask_permissions() {
        let theme = serde_json::json!({
            "id": "someone.night", "kind": "theme", "name": {"en": "Night"},
            "version": "1.0.0", "api": "1", "theme": "theme.json",
            "permissions": ["project:read"]
        });
        assert_eq!(
            parse(&theme, &["theme.json"]).unwrap_err().field(),
            Some("kind")
        );
        let skill = serde_json::json!({
            "id": "someone.podcast", "kind": "skill", "name": {"en": "Podcast"},
            "version": "1.0.0", "api": "1", "skill": "skill.md"
        });
        assert!(parse(&skill, &["skill.md"]).is_ok());
    }

    #[test]
    fn a_plugin_declares_resources_but_a_theme_cannot() {
        let resource = serde_json::json!({
            "id": "edgetam", "path": "edgetam/edgetam.json", "size": 2048,
            "url": "https://github.com/evanosm/bobine-trackine/releases/download/ia-1/edgetam.json",
            "sha256": "fa585fab".repeat(8)
        });
        let mut plugin = plugin_json();
        plugin["resources"] = serde_json::json!([resource]);
        let m = parse(&plugin, &["dist/main.js", "bin/worker"]).unwrap();
        assert_eq!(m.resources[0].size, 2048);
        plugin["resources"][0]["url"] = "http://github.com/x/y".into();
        assert_eq!(
            parse(&plugin, &["dist/main.js", "bin/worker"])
                .unwrap_err()
                .field(),
            Some("resources")
        );
        let theme = serde_json::json!({
            "id": "someone.night", "kind": "theme", "name": {"en": "Night"},
            "version": "1.0.0", "api": "1", "theme": "theme.json", "resources": [resource]
        });
        assert_eq!(
            parse(&theme, &["theme.json"]).unwrap_err().field(),
            Some("kind")
        );
    }

    #[test]
    fn ids_names_menus_and_settings_are_checked() {
        for id in ["Genez.Scaline", "scaline", "a.b.c", "-a.b", "a.b-"] {
            assert!(!is_extension_id(id), "{id}");
        }
        let mut json = plugin_json();
        json["name"] = serde_json::json!({"fr": "Sans anglais"});
        assert_eq!(
            parse(&json, &["dist/main.js", "bin/worker"])
                .unwrap_err()
                .field(),
            Some("name")
        );

        let mut json = plugin_json();
        json["contributes"]["menus"] = serde_json::json!({"clip": ["missing"]});
        assert_eq!(
            parse(&json, &["dist/main.js", "bin/worker"])
                .unwrap_err()
                .field(),
            Some("contributes.menus")
        );

        let mut json = plugin_json();
        json["contributes"]["settings"][0]["default"] = serde_json::json!("slow");
        assert_eq!(
            parse(&json, &["dist/main.js", "bin/worker"])
                .unwrap_err()
                .field(),
            Some("contributes.settings")
        );
    }

    #[test]
    fn an_extension_for_another_api_version_is_not_loaded() {
        let mut json = plugin_json();
        json["api"] = serde_json::json!("2");
        let m = parse(&json, &["dist/main.js", "bin/worker"]).unwrap();
        assert!(!m.supports("9.0.0"));
    }

    #[test]
    fn a_stage_panel_is_accepted_but_only_one_per_plugin() {
        let mut json = plugin_json();
        json["contributes"]["panels"] = serde_json::json!([
            {"id": "scaline", "title": {"en": "Scaline"}, "where": "library"},
            {"id": "atelier", "title": {"en": "Workshop"}, "where": "stage"}
        ]);
        let m = parse(&json, &["dist/main.js", "bin/worker"]).unwrap();
        assert_eq!(m.contributes.panels[1].place, PanelPlace::Stage);

        json["contributes"]["panels"][0]["where"] = serde_json::json!("stage");
        assert_eq!(
            parse(&json, &["dist/main.js", "bin/worker"])
                .unwrap_err()
                .field(),
            Some("contributes.panels")
        );
    }
}
