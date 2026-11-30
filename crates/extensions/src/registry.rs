//! Extensions installées, sur le disque : `<racine>/<id>/<version>/` (les fichiers du paquet) et
//! `<racine>/extensions.json` (ce qui est installé, activé, et les permissions accordées).
//!
//! La vérification de la signature est faite par l'app AVANT `install` (seul le mode
//! développeur installe un paquet non signé). Ici : écrire, lister, activer, désinstaller.

use crate::error::ExtError;
use crate::manifest::{ExtensionKind, Localized, Manifest, Permission};
use crate::package::Package;
use crate::skill::{MAX_ACTIVE_SKILLS, parse_skill};
use crate::theme::Theme;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};

const STATE_FILE: &str = "extensions.json";

/// D'où vient une extension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Source {
    /// Signée, téléchargée depuis la marketplace.
    Marketplace,
    /// Signée, installée depuis un fichier `.bobine-ext`.
    File,
    /// Mode développeur : lue dans ce dossier à chaque chargement, jamais copiée, non signée.
    Dev { path: String },
}

/// Une extension installée, telle que l'UI la montre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Installed {
    pub id: String,
    pub kind: ExtensionKind,
    pub version: String,
    pub name: Localized,
    #[serde(default)]
    pub description: Localized,
    #[serde(default)]
    pub author: String,
    pub enabled: bool,
    pub source: Source,
    /// Permissions accordées à l'installation (celles du manifeste installé).
    pub permissions: Vec<Permission>,
}

/// Un skill lisible : son id, son nom et sa description (dans chaque langue), ses consignes.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillText {
    pub id: String,
    pub name: Localized,
    pub description: Localized,
    pub text: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    installed: Vec<Installed>,
}

/// Le registre, à la racine donnée (`<données>/extensions`).
pub struct Registry {
    root: PathBuf,
}

impl Registry {
    pub fn new(root: impl Into<PathBuf>) -> Registry {
        Registry { root: root.into() }
    }

    pub fn list(&self) -> Result<Vec<Installed>, ExtError> {
        Ok(self.read_state()?.installed)
    }

    /// Permissions que la version `manifest` demande EN PLUS de celles déjà accordées : l'UI les
    /// redemande avant une mise à jour. Toutes, si l'extension n'est pas installée.
    pub fn new_permissions(&self, manifest: &Manifest) -> Result<Vec<Permission>, ExtError> {
        let state = self.read_state()?;
        let granted = state
            .installed
            .iter()
            .find(|e| e.id == manifest.id)
            .map(|e| e.permissions.clone())
            .unwrap_or_default();
        Ok(manifest
            .typed_permissions()
            .into_iter()
            .filter(|p| !granted.contains(p))
            .collect())
    }

    /// Installe (ou met à jour) un paquet. Une mise à jour garde l'état activé ; une nouvelle
    /// extension est activée (on l'installe pour s'en servir), et un thème activé désactive les
    /// autres thèmes.
    pub fn install(&self, package: &Package, source: Source) -> Result<Installed, ExtError> {
        let m = &package.manifest;
        if !matches!(source, Source::Dev { .. }) {
            self.write_files(package)?;
        }
        let mut state = self.read_state()?;
        let previous = state.installed.iter().position(|e| e.id == m.id);
        let enabled = previous.is_none_or(|i| state.installed[i].enabled);
        let entry = Installed {
            id: m.id.clone(),
            kind: m.kind,
            version: m.version.clone(),
            name: m.name.clone(),
            description: m.description.clone(),
            author: m.author.clone(),
            enabled,
            source,
            permissions: m.typed_permissions(),
        };
        match previous {
            Some(i) => state.installed[i] = entry.clone(),
            None => state.installed.push(entry.clone()),
        }
        if entry.enabled {
            enforce_exclusive(&mut state, &entry.id, entry.kind);
        }
        self.write_state(&state)?;
        Ok(entry)
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), ExtError> {
        let mut state = self.read_state()?;
        let index = position(&state, id)?;
        let kind = state.installed[index].kind;
        if enabled && kind == ExtensionKind::Skill {
            let active = state
                .installed
                .iter()
                .filter(|e| e.kind == ExtensionKind::Skill && e.enabled && e.id != id)
                .count();
            if active >= MAX_ACTIVE_SKILLS {
                return Err(ExtError::invalid(
                    "skill",
                    "five skills at most can be active",
                ));
            }
        }
        state.installed[index].enabled = enabled;
        if enabled {
            enforce_exclusive(&mut state, id, kind);
        }
        self.write_state(&state)
    }

    pub fn uninstall(&self, id: &str) -> Result<(), ExtError> {
        let mut state = self.read_state()?;
        let index = position(&state, id)?;
        let entry = state.installed.remove(index);
        if !matches!(entry.source, Source::Dev { .. }) {
            let dir = self.root.join(&entry.id);
            if dir.exists() {
                std::fs::remove_dir_all(&dir).map_err(ExtError::io)?;
            }
        }
        // Ressources téléchargées et données durables partent avec le plugin (mode dev compris).
        crate::resources::remove_plugin_files(&self.root, &entry.id)?;
        self.write_state(&state)
    }

    /// Racine du registre (`<données>/extensions`).
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Supprime ressources et données des extensions qui ne sont plus installées.
    pub fn remove_orphan_files(&self) -> Result<(), ExtError> {
        let installed = self
            .read_state()?
            .installed
            .into_iter()
            .map(|e| e.id)
            .collect();
        crate::resources::remove_orphans(&self.root, &installed);
        Ok(())
    }

    /// Le dossier des fichiers d'une extension installée (dossier source en mode développeur).
    pub fn dir_of(&self, id: &str) -> Result<PathBuf, ExtError> {
        let state = self.read_state()?;
        let entry = &state.installed[position(&state, id)?];
        Ok(match &entry.source {
            Source::Dev { path } => PathBuf::from(path),
            _ => self.root.join(&entry.id).join(&entry.version),
        })
    }

    /// Relit le paquet installé (validé à nouveau : le disque peut avoir changé).
    pub fn package(&self, id: &str) -> Result<Package, ExtError> {
        Package::from_dir(&self.dir_of(id)?)
    }

    /// Ce qu'il faut pour servir un plugin à son iframe : son dossier et son manifeste (validé
    /// contre la liste de ses fichiers, sans les lire), s'il est installé ET activé.
    pub fn enabled_plugin(&self, id: &str) -> Result<(PathBuf, Manifest), ExtError> {
        let state = self.read_state()?;
        let entry = &state.installed[position(&state, id)?];
        if !entry.enabled || entry.kind != ExtensionKind::Plugin {
            return Err(ExtError::NotInstalled { id: id.to_owned() });
        }
        let dir = self.dir_of(id)?;
        let manifest = crate::package::manifest_in_dir(&dir)?;
        Ok((dir, manifest))
    }

    /// Le thème actif, s'il y en a un que cette version de Bobine (`bobine_version`) sait charger.
    pub fn active_theme(&self, bobine_version: &str) -> Result<Option<(String, Theme)>, ExtError> {
        let state = self.read_state()?;
        let Some(entry) = state
            .installed
            .iter()
            .find(|e| e.kind == ExtensionKind::Theme && e.enabled)
        else {
            return Ok(None);
        };
        Ok(self
            .theme(&entry.id, bobine_version)?
            .map(|theme| (entry.id.clone(), theme)))
    }

    /// Les tokens d'un thème installé, activé ou non (vignettes du sélecteur de thème) ; `None`
    /// si ce n'est pas un thème ou si cette version de Bobine ne sait pas le charger.
    pub fn theme(&self, id: &str, bobine_version: &str) -> Result<Option<Theme>, ExtError> {
        let state = self.read_state()?;
        if state.installed[position(&state, id)?].kind != ExtensionKind::Theme {
            return Ok(None);
        }
        let package = self.package(id)?;
        if !package.manifest.supports(bobine_version) {
            return Ok(None);
        }
        let file = package.manifest.theme.as_deref().unwrap_or_default();
        let bytes = package
            .files
            .get(file)
            .ok_or_else(|| ExtError::invalid("theme", "file missing"))?;
        Ok(Some(Theme::parse(bytes)?))
    }

    /// Les skills choisis dans la conversation de Bob (`chosen`, des ids) : (id, nom, consignes).
    /// Seuls comptent ceux qui sont installés, activés et compatibles, 5 au plus ; un id inconnu,
    /// un skill désactivé, illisible ou trop récent pour cette version de Bobine est sauté sans
    /// bloquer la demande.
    pub fn active_skills(
        &self,
        bobine_version: &str,
        chosen: &[String],
    ) -> Result<Vec<(String, Localized, String)>, ExtError> {
        Ok(self
            .skills_where(bobine_version, |id| chosen.iter().any(|c| c == id))?
            .into_iter()
            .take(MAX_ACTIVE_SKILLS)
            .map(|s| (s.id, s.name, s.text))
            .collect())
    }

    /// Tous les skills installés, activés et compatibles, pour un client MCP (2026-11-30) : il n'a
    /// pas de sélecteur par conversation ; il les liste et charge celui qu'il lui faut.
    pub fn enabled_skills(&self, bobine_version: &str) -> Result<Vec<SkillText>, ExtError> {
        self.skills_where(bobine_version, |_| true)
    }

    fn skills_where(
        &self,
        bobine_version: &str,
        keep: impl Fn(&str) -> bool,
    ) -> Result<Vec<SkillText>, ExtError> {
        let state = self.read_state()?;
        let mut out = Vec::new();
        for entry in state
            .installed
            .iter()
            .filter(|e| e.kind == ExtensionKind::Skill && e.enabled && keep(&e.id))
        {
            let Ok(package) = self.package(&entry.id) else {
                continue;
            };
            if !package.manifest.supports(bobine_version) {
                continue;
            }
            let file = package.manifest.skill.as_deref().unwrap_or_default();
            if let Some(text) = package.files.get(file).and_then(|b| parse_skill(b).ok()) {
                out.push(SkillText {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    description: entry.description.clone(),
                    text,
                });
            }
        }
        Ok(out)
    }

    /// Écrit les fichiers dans un dossier temporaire, puis le renomme : une installation coupée
    /// au milieu ne laisse jamais une version à moitié écrite. Les anciennes versions partent.
    fn write_files(&self, package: &Package) -> Result<(), ExtError> {
        let m = &package.manifest;
        let base = self.root.join(&m.id);
        let tmp = base.join(format!(".{}.partial", m.version));
        let target = base.join(&m.version);
        if tmp.exists() {
            std::fs::remove_dir_all(&tmp).map_err(ExtError::io)?;
        }
        for (path, data) in &package.files {
            // Les chemins sont validés par `Package` : relatifs, sans `..`.
            let file = tmp.join(path);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent).map_err(ExtError::io)?;
            }
            std::fs::write(&file, data).map_err(ExtError::io)?;
            #[cfg(unix)]
            if m.native.values().any(|p| p == path) {
                use std::os::unix::fs::PermissionsExt;
                // Le programme natif doit pouvoir être lancé (rwxr-xr-x).
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))
                    .map_err(ExtError::io)?;
            }
        }
        if target.exists() {
            std::fs::remove_dir_all(&target).map_err(ExtError::io)?;
        }
        std::fs::rename(&tmp, &target).map_err(ExtError::io)?;
        for old in std::fs::read_dir(&base).map_err(ExtError::io)?.flatten() {
            if old.path() != target {
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
        Ok(())
    }

    fn read_state(&self) -> Result<State, ExtError> {
        match std::fs::read(self.root.join(STATE_FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(ExtError::io),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
            Err(e) => Err(ExtError::io(e)),
        }
    }

    fn write_state(&self, state: &State) -> Result<(), ExtError> {
        std::fs::create_dir_all(&self.root).map_err(ExtError::io)?;
        let json = serde_json::to_vec_pretty(state).map_err(ExtError::io)?;
        write_atomic(&self.root.join(STATE_FILE), &json)
    }
}

/// Un seul thème actif à la fois.
fn enforce_exclusive(state: &mut State, id: &str, kind: ExtensionKind) {
    if kind == ExtensionKind::Theme {
        for other in state.installed.iter_mut() {
            if other.kind == ExtensionKind::Theme && other.id != id {
                other.enabled = false;
            }
        }
    }
}

fn position(state: &State, id: &str) -> Result<usize, ExtError> {
    state
        .installed
        .iter()
        .position(|e| e.id == id)
        .ok_or_else(|| ExtError::NotInstalled { id: id.to_owned() })
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<(), ExtError> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, data).map_err(ExtError::io)?;
    std::fs::rename(&tmp, path).map_err(ExtError::io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::tests::{skill_files, zip_of};

    fn temp_registry(name: &str) -> (Registry, PathBuf) {
        let root = std::env::temp_dir().join(format!("bobine-reg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        (Registry::new(&root), root)
    }

    fn package(entries: &[(&str, Vec<u8>)]) -> Package {
        Package::from_zip(&zip_of(entries)).unwrap()
    }

    fn theme_files(id: &str, version: &str) -> Vec<(&'static str, Vec<u8>)> {
        vec![
            (
                "bobine.json",
                serde_json::json!({
                    "id": id, "kind": "theme", "name": {"en": id},
                    "version": version, "api": "1", "theme": "theme.json"
                })
                .to_string()
                .into_bytes(),
            ),
            (
                "theme.json",
                br##"{"light": {"--color-bg": "#ffffff"}, "dark": {"--color-bg": "#101010"}}"##
                    .to_vec(),
            ),
        ]
    }

    #[test]
    fn an_installed_skill_is_listed_enabled_and_given_to_bob_when_chosen() {
        let (registry, root) = temp_registry("skill");
        let installed = registry
            .install(&package(&skill_files()), Source::File)
            .unwrap();
        assert!(installed.enabled);
        assert!(root.join("someone.podcast/1.0.0/skill.md").exists());
        assert!(
            registry.active_skills("1.0.0", &[]).unwrap().is_empty(),
            "an installed skill nobody chose is not given to Bob"
        );
        let chosen = vec!["someone.podcast".to_string()];
        let skills = registry.active_skills("1.0.0", &chosen).unwrap();
        assert_eq!(skills.len(), 1);
        assert!(skills[0].2.starts_with("Coupe les blancs"));

        registry.set_enabled("someone.podcast", false).unwrap();
        assert!(registry.active_skills("1.0.0", &chosen).unwrap().is_empty());
        registry.uninstall("someone.podcast").unwrap();
        assert!(registry.list().unwrap().is_empty());
        assert!(!root.join("someone.podcast").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn plugin_with_resource(version: &str, sha: &str) -> Package {
        package(&[
            (
                "bobine.json",
                serde_json::json!({
                    "id": "genez.trackine", "kind": "plugin", "name": {"en": "Trackine"},
                    "version": version, "api": "1", "main": "main.js",
                    "resources": [{
                        "id": "xfeat", "path": "xfeat/xfeat.onnx", "size": 4, "sha256": sha,
                        "url": "https://github.com/genez/trackine/releases/download/ia-1/xfeat.onnx"
                    }]
                })
                .to_string()
                .into_bytes(),
            ),
            ("main.js", b"//".to_vec()),
        ])
    }

    #[test]
    fn resources_and_data_survive_an_update_and_leave_with_the_plugin() {
        use crate::resources::{Store, data_dir};
        let (registry, root) = temp_registry("resources");
        let first = plugin_with_resource("1.0.0", &"a".repeat(64));
        registry.install(&first, Source::Marketplace).unwrap();
        let store = Store::new(&root, "genez.trackine");
        let r = &first.manifest.resources[0];
        std::fs::create_dir_all(store.file(r).parent().unwrap()).unwrap();
        std::fs::write(store.file(r), b"onnx").unwrap();
        store.mark_ready(r).unwrap();
        let data = data_dir(&root, "genez.trackine");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("tracks.json"), b"[]").unwrap();

        // Mise à jour avec la même ressource : rien à retélécharger, données gardées.
        let second = plugin_with_resource("1.1.0", &"a".repeat(64));
        registry.install(&second, Source::Marketplace).unwrap();
        assert!(store.is_ready(&second.manifest.resources[0]));
        assert!(data.join("tracks.json").exists());
        // Une somme qui change : la ressource n'est plus prête (retéléchargée au prochain usage).
        let third = plugin_with_resource("1.2.0", &"b".repeat(64));
        registry.install(&third, Source::Marketplace).unwrap();
        assert!(!store.is_ready(&third.manifest.resources[0]));

        registry.uninstall("genez.trackine").unwrap();
        assert!(!store.dir().exists() && !data.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn skill_files_for(id: &str) -> Vec<(&'static str, Vec<u8>)> {
        vec![
            (
                "bobine.json",
                serde_json::json!({
                    "id": id, "kind": "skill", "name": {"en": id},
                    "version": "1.0.0", "api": "1", "skill": "skill.md"
                })
                .to_string()
                .into_bytes(),
            ),
            ("skill.md", format!("Consignes de {id}.").into_bytes()),
        ]
    }

    fn ids(skills: &[(String, Localized, String)]) -> Vec<&str> {
        skills.iter().map(|(id, _, _)| id.as_str()).collect()
    }

    #[test]
    fn bob_gets_only_the_chosen_skills_that_are_enabled_and_ignores_unknown_ids() {
        let (registry, root) = temp_registry("chosen");
        for id in ["a.cut", "b.tiktok", "c.podcast"] {
            registry
                .install(&package(&skill_files_for(id)), Source::File)
                .unwrap();
        }
        registry.set_enabled("c.podcast", false).unwrap();
        let chosen: Vec<String> = ["b.tiktok", "c.podcast", "gone.skill"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let skills = registry.active_skills("1.0.0", &chosen).unwrap();
        assert_eq!(ids(&skills), vec!["b.tiktok"]);
        assert_eq!(skills[0].2, "Consignes de b.tiktok.");

        registry.uninstall("b.tiktok").unwrap();
        assert!(
            registry.active_skills("1.0.0", &chosen).unwrap().is_empty(),
            "an uninstalled skill leaves the choice without an error"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bob_never_gets_more_than_five_skills_even_if_more_are_chosen() {
        let (registry, root) = temp_registry("cap");
        let all: Vec<String> = (0..6).map(|i| format!("s{i}.skill")).collect();
        // Une installation active le skill sans compter les autres : six peuvent être activés.
        for id in &all {
            registry
                .install(&package(&skill_files_for(id)), Source::File)
                .unwrap();
        }
        assert!(registry.list().unwrap().iter().all(|e| e.enabled));
        let skills = registry.active_skills("1.0.0", &all).unwrap();
        assert_eq!(skills.len(), MAX_ACTIVE_SKILLS);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_one_theme_is_active_and_an_update_keeps_the_choice() {
        let (registry, root) = temp_registry("theme");
        registry
            .install(&package(&theme_files("a.light", "1.0.0")), Source::File)
            .unwrap();
        registry
            .install(&package(&theme_files("b.dark", "1.0.0")), Source::File)
            .unwrap();
        let (active, theme) = registry.active_theme("1.0.0").unwrap().unwrap();
        assert_eq!(active, "b.dark");
        assert_eq!(theme.dark["--color-bg"], "#101010");

        registry.set_enabled("a.light", true).unwrap();
        assert_eq!(
            registry.active_theme("1.0.0").unwrap().unwrap().0,
            "a.light"
        );

        // Mise à jour de b : elle reste désactivée, l'ancienne version disparaît.
        registry
            .install(&package(&theme_files("b.dark", "1.1.0")), Source::File)
            .unwrap();
        let b = registry
            .list()
            .unwrap()
            .into_iter()
            .find(|e| e.id == "b.dark")
            .unwrap();
        assert!(!b.enabled);
        assert_eq!(b.version, "1.1.0");
        assert!(!root.join("b.dark/1.0.0").exists());
        assert!(root.join("b.dark/1.1.0/theme.json").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_update_that_asks_more_permissions_is_detected() {
        let (registry, root) = temp_registry("perms");
        let plugin = |permissions: serde_json::Value| {
            vec![
                (
                    "bobine.json",
                    serde_json::json!({
                        "id": "dev.counter", "kind": "plugin", "name": {"en": "Counter"},
                        "version": "1.0.0", "api": "1", "main": "main.js",
                        "permissions": permissions
                    })
                    .to_string()
                    .into_bytes(),
                ),
                ("main.js", b"export {}".to_vec()),
            ]
        };
        let first = package(&plugin(serde_json::json!(["project:read"])));
        assert_eq!(
            registry.new_permissions(&first.manifest).unwrap(),
            vec![Permission::ProjectRead]
        );
        registry.install(&first, Source::Marketplace).unwrap();
        let second = package(&plugin(serde_json::json!([
            "project:read",
            "project:write"
        ])));
        assert_eq!(
            registry.new_permissions(&second.manifest).unwrap(),
            vec![Permission::ProjectWrite]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_dev_extension_is_read_in_place_and_never_copied() {
        let (registry, root) = temp_registry("dev");
        let source = std::env::temp_dir().join(format!("bobine-dev-src-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&source);
        std::fs::create_dir_all(&source).unwrap();
        for (name, data) in skill_files() {
            std::fs::write(source.join(name), data).unwrap();
        }
        let package = Package::from_dir(&source).unwrap();
        registry
            .install(
                &package,
                Source::Dev {
                    path: source.display().to_string(),
                },
            )
            .unwrap();
        assert!(!root.join("someone.podcast").exists());
        // Le développeur change ses consignes : Bob voit la nouvelle version sans réinstaller.
        std::fs::write(source.join("skill.md"), b"Nouvelle consigne.").unwrap();
        let chosen = vec!["someone.podcast".to_string()];
        assert_eq!(
            registry.active_skills("1.0.0", &chosen).unwrap()[0].2,
            "Nouvelle consigne."
        );
        registry.uninstall("someone.podcast").unwrap();
        assert!(
            source.join("skill.md").exists(),
            "uninstalling never deletes the dev folder"
        );
        std::fs::remove_dir_all(&source).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn unknown_extensions_answer_not_installed() {
        let (registry, _root) = temp_registry("unknown");
        assert_eq!(
            registry.set_enabled("x.y", true),
            Err(ExtError::NotInstalled { id: "x.y".into() })
        );
    }

    #[test]
    fn a_theme_made_for_a_newer_bobine_is_installed_but_not_applied() {
        let (registry, root) = temp_registry("newer");
        let files = vec![
            (
                "bobine.json",
                serde_json::json!({
                    "id": "a.future", "kind": "theme", "name": {"en": "Future"},
                    "version": "1.0.0", "api": "1", "theme": "theme.json",
                    "engines": {"bobine": ">=9.0.0"}
                })
                .to_string()
                .into_bytes(),
            ),
            (
                "theme.json",
                br##"{"dark": {"--color-bg": "#101010"}}"##.to_vec(),
            ),
        ];
        registry.install(&package(&files), Source::File).unwrap();
        assert!(registry.active_theme("0.3.3").unwrap().is_none());
        assert!(registry.active_theme("9.1.0").unwrap().is_some());
        assert!(registry.theme("a.future", "0.3.3").unwrap().is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn activating_a_theme_disables_every_other_theme() {
        let (registry, root) = temp_registry("exclusive");
        for id in ["a.one", "b.two", "c.three"] {
            registry
                .install(&package(&theme_files(id, "1.0.0")), Source::File)
                .unwrap();
        }
        registry
            .install(&package(&skill_files()), Source::File)
            .unwrap();
        registry.set_enabled("a.one", true).unwrap();
        let enabled: Vec<String> = registry
            .list()
            .unwrap()
            .into_iter()
            .filter(|e| e.enabled)
            .map(|e| e.id)
            .collect();
        // Le skill n'est pas un thème : il reste actif.
        assert_eq!(enabled, ["a.one", "someone.podcast"]);

        // Tout désactiver = revenir au thème de Bobine.
        registry.set_enabled("a.one", false).unwrap();
        assert!(registry.active_theme("1.0.0").unwrap().is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_tokens_of_an_inactive_theme_are_read_without_activating_it() {
        let (registry, root) = temp_registry("preview");
        registry
            .install(&package(&theme_files("a.one", "1.0.0")), Source::File)
            .unwrap();
        registry
            .install(&package(&theme_files("b.two", "1.0.0")), Source::File)
            .unwrap();
        let theme = registry.theme("a.one", "1.0.0").unwrap().unwrap();
        assert_eq!(theme.light["--color-bg"], "#ffffff");
        assert_eq!(registry.active_theme("1.0.0").unwrap().unwrap().0, "b.two");

        registry
            .install(&package(&skill_files()), Source::File)
            .unwrap();
        assert!(
            registry
                .theme("someone.podcast", "1.0.0")
                .unwrap()
                .is_none()
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
