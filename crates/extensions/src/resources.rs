//! Ressources d'un plugin (lot 0.6.6-R) : fichiers trop gros pour le paquet (poids de modèles,
//! bibliothèque d'ONNX Runtime), déclarés dans le manifeste SIGNÉ avec leur taille et leur somme
//! SHA-256, puis téléchargés PAR BOBINE au premier usage (`download.rs`), jamais par le plugin.
//!
//! - Validation (`validate`) : HTTPS seulement, hôtes en liste FERMÉE (`ALLOWED_HOSTS`), chemin
//!   relatif sans `..` ni segment caché, taille plafonnée par ressource et au total, somme en
//!   hexadécimal. La somme étant dans le manifeste signé, elle vaut signature.
//! - Rangement (`Store`) : `<extensions>/.resources/<id>/<path>`, gardé entre sessions et mises à
//!   jour (une ressource dont la somme change est retéléchargée), supprimé à la désinstallation.
//!   Fichiers cachés du dossier : `.index.json` (sommes vérifiées, accord de l'utilisateur) et
//!   `.partial/<id de ressource>` (téléchargements en cours, repris au suivant).
//! - Données durables (`data_dir`, `trim_dir`) : `<extensions>/.data/<id>/`, écrites par le programme
//!   natif, gardées entre sessions et mises à jour, plafonnées à `MAX_DATA_BYTES`.

use crate::error::ExtError;
use crate::manifest::{PLATFORMS, is_safe_path};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Hôtes d'où une ressource peut venir, redirections comprises (liste FERMÉE). Vérifié le
/// 2026-11-29 (`curl -sIL` sur une release publique) : `github.com/<dépôt>/releases/download/…`
/// répond 302 vers `release-assets.githubusercontent.com` ; `objects.githubusercontent.com` est
/// l'ancien hôte des fichiers de release, encore servi pour d'anciens liens.
pub const ALLOWED_HOSTS: [&str; 3] = [
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MB: u64 = 1024 * 1024;
/// Plafond d'une ressource et du total d'un plugin pour une plateforme : 512 Mo. Trackine 2.2
/// demande ~67 Mo (EdgeTAM 28,5, XFeat 2,7, ONNX Runtime 35) ; 512 Mo laisse place à un modèle
/// plus lourd (TAPNext f16 : 388 Mo) sans qu'un plugin puisse remplir le disque.
pub const MAX_RESOURCE_BYTES: u64 = 512 * MB;
pub const MAX_TOTAL_BYTES: u64 = 512 * MB;
pub const MAX_RESOURCES: usize = 64;
const MAX_URL_LEN: usize = 2_000;
/// Plafond du dossier de données durable d'un plugin (au-delà, les fichiers les plus anciens
/// partent, comme un cache : `trim_dir`).
pub const MAX_DATA_BYTES: u64 = 1024 * MB;

/// Variables d'environnement du programme natif.
pub const RESOURCES_ENV: &str = "BOBINE_RESOURCES_DIR";
pub const DATA_ENV: &str = "BOBINE_DATA_DIR";
/// Dossiers cachés sous `<données>/extensions` (le registre ne les lit pas).
pub const RESOURCES_DIR: &str = ".resources";
pub const DATA_DIR: &str = ".data";
const INDEX_FILE: &str = ".index.json";
const PARTIAL_DIR: &str = ".partial";

/// Codes d'erreur rendus au plugin par `resources.*` (en plus de `not_allowed`, `invalid_params`).
pub mod codes {
    /// L'utilisateur n'a pas donné son accord (ou l'a refusé).
    pub const REFUSED: &str = "refused";
    /// Réseau coupé, serveur injoignable, réponse inattendue, hôte hors liste.
    pub const NETWORK: &str = "network";
    /// Fichier reçu dont la somme ne correspond pas au manifeste : rien n'est gardé.
    pub const CHECKSUM: &str = "checksum";
    /// Plus assez de place sur le disque.
    pub const DISK_FULL: &str = "disk_full";
    /// Le serveur envoie plus que la taille déclarée : téléchargement coupé.
    pub const TOO_LARGE: &str = "too_large";
    /// Un téléchargement est déjà en cours pour ce plugin.
    pub const BUSY: &str = "busy";
    /// Annulé par l'utilisateur (tâches de fond) ou plugin arrêté.
    pub const CANCELLED: &str = "cancelled";
    /// Id de ressource absent du manifeste (pour cette plateforme).
    pub const UNKNOWN_RESOURCE: &str = "unknown_resource";
}

/// Une ressource déclarée dans `bobine.json` (`resources`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Resource {
    /// Nom court, unique par plateforme : `edgetam`, `onnxruntime`.
    pub id: String,
    /// Chemin relatif dans le dossier des ressources : `edgetam/edgetam_encoder.onnx`.
    pub path: String,
    /// HTTPS, sur un hôte de `ALLOWED_HOSTS`.
    pub url: String,
    /// Taille exacte en octets : plafond de lecture et contrôle.
    pub size: u64,
    /// SHA-256 du fichier, 64 caractères hexadécimaux en minuscules.
    pub sha256: String,
    /// `darwin-arm64`… pour une bibliothèque native ; absent : toutes les plateformes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
}

impl Resource {
    pub fn applies_to(&self, platform: &str) -> bool {
        self.platform.as_deref().is_none_or(|p| p == platform)
    }
}

/// Vérifie la liste `resources` d'un manifeste.
pub fn validate(list: &[Resource]) -> Result<(), ExtError> {
    let refuse = |message: String| Err(ExtError::invalid("resources", message));
    if list.len() > MAX_RESOURCES {
        return refuse(format!("{MAX_RESOURCES} resources at most"));
    }
    for r in list {
        if !is_resource_id(&r.id) {
            return refuse(format!(
                "id `{}`: lowercase letters, digits and dashes, 40 characters at most",
                r.id
            ));
        }
        if !is_resource_path(&r.path) {
            return refuse(format!(
                "`{}`: a relative path, without `..` nor hidden segment",
                r.path
            ));
        }
        if !is_allowed_url(&r.url) {
            return refuse(format!(
                "`{}`: HTTPS on {} only",
                r.id,
                ALLOWED_HOSTS.join(", ")
            ));
        }
        if r.size == 0 || r.size > MAX_RESOURCE_BYTES {
            return refuse(format!(
                "`{}`: size between 1 byte and {} MB",
                r.id,
                MAX_RESOURCE_BYTES / MB
            ));
        }
        if !is_sha256(&r.sha256) {
            return refuse(format!(
                "`{}`: sha256 is 64 lowercase hexadecimal characters",
                r.id
            ));
        }
        if let Some(p) = &r.platform
            && !PLATFORMS.contains(&p.as_str())
        {
            return refuse(format!("`{}`: unknown platform `{p}`", r.id));
        }
    }
    // Par plateforme : ids et chemins uniques, aucun chemin dans un autre, total plafonné.
    for platform in PLATFORMS {
        let here: Vec<&Resource> = list.iter().filter(|r| r.applies_to(platform)).collect();
        let mut ids = BTreeSet::new();
        let mut paths = BTreeSet::new();
        let mut total = 0u64;
        for r in &here {
            if !ids.insert(r.id.as_str()) || !paths.insert(r.path.as_str()) {
                return refuse(format!("`{}`: id or path repeated for {platform}", r.id));
            }
            total += r.size;
        }
        for a in &here {
            if here
                .iter()
                .any(|b| b.path.starts_with(&format!("{}/", a.path)))
            {
                return refuse(format!("`{}` is both a file and a folder", a.path));
            }
        }
        if total > MAX_TOTAL_BYTES {
            return refuse(format!(
                "{} MB at most in all for {platform}",
                MAX_TOTAL_BYTES / MB
            ));
        }
    }
    Ok(())
}

fn is_resource_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Chemin sûr du paquet, et aucun segment caché : `.index.json` et `.partial/` sont à Bobine.
fn is_resource_path(path: &str) -> bool {
    is_safe_path(path) && path.split('/').all(|part| !part.starts_with('.'))
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// URL permise : `https://<hôte de la liste>/<chemin>`, sans port, identifiant ni espace. Lue
/// pour l'URL du manifeste ET pour chaque redirection.
pub fn is_allowed_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => return false,
    };
    url.len() <= MAX_URL_LEN
        && ALLOWED_HOSTS.contains(&host)
        && path.len() > 1
        && !url.contains('#')
        && url.chars().all(|c| c.is_ascii_graphic())
}

/// Les ressources de cette plateforme.
pub fn for_platform<'a>(list: &'a [Resource], platform: &str) -> Vec<&'a Resource> {
    list.iter().filter(|r| r.applies_to(platform)).collect()
}

/// Version des ressources de cette plateforme : l'accord de l'utilisateur vaut pour elle. Une
/// mise à jour qui change une ressource (somme, taille, chemin, ajout) redemande l'accord.
pub fn consent_key(list: &[&Resource]) -> String {
    let mut sorted: Vec<&&Resource> = list.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    let mut text = String::new();
    for r in sorted {
        text.push_str(&format!("{}\n{}\n{}\n{}\n", r.id, r.path, r.size, r.sha256));
    }
    hex(ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `.index.json` du dossier des ressources d'un plugin.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    /// Chemin → somme vérifiée au téléchargement.
    #[serde(default)]
    verified: BTreeMap<String, String>,
    /// `consent_key` accepté par l'utilisateur.
    #[serde(default)]
    consent: Option<String>,
}

/// Le dossier des ressources d'un plugin : `<extensions>/.resources/<id>/`.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// `root` : `<données>/extensions` ; `id` : déjà validé (`is_extension_id`).
    pub fn new(root: &Path, id: &str) -> Store {
        Store {
            dir: root.join(RESOURCES_DIR).join(id),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Le fichier d'une ressource (chemin validé par `validate`).
    pub fn file(&self, r: &Resource) -> PathBuf {
        self.dir.join(&r.path)
    }

    /// Le fichier partiel d'un téléchargement (repris au suivant).
    pub fn partial(&self, r: &Resource) -> PathBuf {
        self.dir.join(PARTIAL_DIR).join(&r.id)
    }

    fn read_index(&self) -> Index {
        std::fs::read(self.dir.join(INDEX_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn write_index(&self, index: &Index) -> Result<(), ExtError> {
        std::fs::create_dir_all(&self.dir).map_err(ExtError::io)?;
        let json = serde_json::to_vec_pretty(index).map_err(ExtError::io)?;
        let tmp = self.dir.join(".index.json.tmp");
        std::fs::write(&tmp, json).map_err(ExtError::io)?;
        std::fs::rename(&tmp, self.dir.join(INDEX_FILE)).map_err(ExtError::io)
    }

    /// Prête : téléchargée avec CETTE somme, et le fichier est là avec la bonne taille.
    pub fn is_ready(&self, r: &Resource) -> bool {
        self.read_index().verified.get(&r.path) == Some(&r.sha256)
            && std::fs::symlink_metadata(self.file(r))
                .is_ok_and(|m| m.is_file() && m.len() == r.size)
    }

    /// Octets déjà reçus d'un téléchargement interrompu.
    pub fn partial_len(&self, r: &Resource) -> u64 {
        std::fs::metadata(self.partial(r)).map_or(0, |m| m.len())
    }

    /// Appelé après un téléchargement vérifié et renommé à sa place.
    pub fn mark_ready(&self, r: &Resource) -> Result<(), ExtError> {
        let mut index = self.read_index();
        index.verified.insert(r.path.clone(), r.sha256.clone());
        self.write_index(&index)
    }

    /// Une ressource n'est plus prête (avant de la retélécharger ou à sa suppression).
    pub fn forget(&self, r: &Resource) -> Result<(), ExtError> {
        let mut index = self.read_index();
        if index.verified.remove(&r.path).is_some() {
            self.write_index(&index)?;
        }
        Ok(())
    }

    /// Supprime une ressource (fichier, partiel, entrée de l'index).
    pub fn remove(&self, r: &Resource) -> Result<(), ExtError> {
        self.forget(r)?;
        for file in [self.file(r), self.partial(r)] {
            match std::fs::remove_file(&file) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(ExtError::io(e)),
            }
        }
        remove_empty_parents(&self.dir, &self.file(r));
        Ok(())
    }

    pub fn consent(&self) -> Option<String> {
        self.read_index().consent
    }

    pub fn set_consent(&self, key: &str) -> Result<(), ExtError> {
        let mut index = self.read_index();
        index.consent = Some(key.to_owned());
        self.write_index(&index)
    }

    /// Retire ce qui n'est plus déclaré pour cette plateforme (après une mise à jour) : fichiers,
    /// partiels et entrées de l'index. Les ressources encore déclarées restent, même si leur somme
    /// a changé (`is_ready` dira non : retéléchargée au prochain `fetch`).
    pub fn prune(&self, declared: &[&Resource]) -> Result<(), ExtError> {
        if !self.dir.exists() {
            return Ok(());
        }
        let keep_files: BTreeSet<PathBuf> = declared.iter().map(|r| self.file(r)).collect();
        let keep_partials: BTreeSet<PathBuf> = declared.iter().map(|r| self.partial(r)).collect();
        let mut files = Vec::new();
        walk(&self.dir, &mut files, 20_000);
        for (path, _, _) in files {
            let ours = path == self.dir.join(INDEX_FILE);
            if !ours && !keep_files.contains(&path) && !keep_partials.contains(&path) {
                let _ = std::fs::remove_file(&path);
                remove_empty_parents(&self.dir, &path);
            }
        }
        let mut index = self.read_index();
        let paths: BTreeSet<&str> = declared.iter().map(|r| r.path.as_str()).collect();
        let before = index.verified.len();
        index
            .verified
            .retain(|path, _| paths.contains(path.as_str()));
        if index.verified.len() != before {
            self.write_index(&index)?;
        }
        Ok(())
    }
}

/// Dossier de données durable d'un plugin : `<extensions>/.data/<id>/`.
pub fn data_dir(root: &Path, id: &str) -> PathBuf {
    root.join(DATA_DIR).join(id)
}

/// Supprime ressources et données d'un plugin (désinstallation).
pub fn remove_plugin_files(root: &Path, id: &str) -> Result<(), ExtError> {
    for dir in [Store::new(root, id).dir, data_dir(root, id)] {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(ExtError::io(e)),
        }
    }
    Ok(())
}

/// Supprime ressources et données des plugins qui ne sont plus installés (désinstallation
/// coupée, dossier recopié d'une autre machine).
pub fn remove_orphans(root: &Path, installed: &BTreeSet<String>) {
    for base in [RESOURCES_DIR, DATA_DIR] {
        let Ok(entries) = std::fs::read_dir(root.join(base)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !installed.contains(&name) {
                let path = entry.path();
                // Un dossier verrouillé (Windows) sera retiré à la prochaine passe.
                let _ = if path.is_dir() {
                    std::fs::remove_dir_all(&path)
                } else {
                    std::fs::remove_file(&path)
                };
            }
        }
    }
}

/// Garde `dir` sous `cap` octets : au-delà, les fichiers les plus anciens (date de modification)
/// sont supprimés. Rend le nombre d'octets supprimés. Les liens ne sont jamais suivis.
pub fn trim_dir(dir: &Path, cap: u64) -> u64 {
    let mut files = Vec::new();
    walk(dir, &mut files, 100_000);
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    if total <= cap {
        return 0;
    }
    files.sort_by_key(|(_, _, modified)| *modified);
    let mut removed = 0;
    for (path, size, _) in files {
        if total <= cap {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= size;
            removed += size;
            remove_empty_parents(dir, &path);
        }
    }
    removed
}

/// Fichiers (et liens) sous `dir`, sans suivre les liens : (chemin, taille, date). `limit` borne
/// le parcours d'un dossier écrit par un programme natif.
fn walk(dir: &Path, out: &mut Vec<(PathBuf, u64, std::time::SystemTime)>, limit: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= limit {
            return;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            walk(&path, out, limit);
        } else {
            let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            out.push((path, meta.len(), modified));
        }
    }
}

/// Retire les dossiers vides entre `file` et `root` (exclu).
fn remove_empty_parents(root: &Path, file: &Path) {
    let mut current = file.parent();
    while let Some(dir) = current {
        if dir == root || !dir.starts_with(root) || std::fs::remove_dir(dir).is_err() {
            return;
        }
        current = dir.parent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn resource(id: &str, path: &str) -> Resource {
        Resource {
            id: id.to_owned(),
            path: path.to_owned(),
            url: format!("https://github.com/genez/x/releases/download/ia-1/{id}"),
            size: 1_000,
            sha256: "a".repeat(64),
            platform: None,
        }
    }

    fn field_error(list: &[Resource]) -> bool {
        validate(list).is_err_and(|e| e.field() == Some("resources"))
    }

    #[test]
    fn a_resource_on_a_github_release_is_accepted() {
        assert!(validate(&[resource("edgetam", "edgetam/encoder.onnx")]).is_ok());
    }

    #[test]
    fn a_resource_over_plain_http_or_on_another_host_is_refused() {
        for url in [
            "http://github.com/a/b",
            "https://evil.example/a",
            "https://github.com.evil.example/a",
            // Identifiant dans l'URL ; coupé en deux pour que l'export public ne le prenne pas
            // pour une adresse e-mail (`concat!` recolle les morceaux à la compilation).
            concat!("https://user", "@github.com/a"),
            "https://github.com:8443/a",
            "https://github.com",
            "https://github.com/",
            "https://github.com/a b",
            "ftp://github.com/a",
        ] {
            let mut r = resource("x", "x.bin");
            r.url = url.to_owned();
            assert!(field_error(&[r]), "{url} accepté");
        }
        assert!(is_allowed_url(
            "https://release-assets.githubusercontent.com/github-production-release-asset/1/2?sig=x"
        ));
    }

    #[test]
    fn a_path_that_leaves_the_folder_or_is_hidden_is_refused() {
        for path in [
            "../x",
            "a/../../x",
            "/etc/passwd",
            "C:/x",
            "a\\b",
            ".index.json",
            "a/.partial/x",
            "",
        ] {
            assert!(field_error(&[resource("x", path)]), "{path} accepté");
        }
    }

    #[test]
    fn an_empty_or_oversized_resource_is_refused_and_the_total_is_capped() {
        let mut empty = resource("x", "x");
        empty.size = 0;
        assert!(field_error(&[empty]));
        let mut huge = resource("x", "x");
        huge.size = MAX_RESOURCE_BYTES + 1;
        assert!(field_error(&[huge]));
        let mut a = resource("a", "a");
        a.size = MAX_RESOURCE_BYTES;
        let mut b = resource("b", "b");
        b.size = 1;
        assert!(field_error(&[a.clone(), b.clone()]));
        // Deux bibliothèques pour deux plateformes ne s'additionnent pas.
        a.platform = Some("darwin-arm64".into());
        b.platform = Some("windows-x64".into());
        assert!(validate(&[a, b]).is_ok());
    }

    #[test]
    fn a_malformed_sha256_is_refused() {
        for sha in ["abc", &"A".repeat(64), &"g".repeat(64), &"a".repeat(65)] {
            let mut r = resource("x", "x");
            r.sha256 = sha.to_owned();
            assert!(field_error(&[r]), "{sha} accepté");
        }
    }

    #[test]
    fn one_id_may_have_one_file_per_platform_but_never_two_on_the_same_one() {
        let mut mac = resource("onnxruntime", "onnxruntime/libonnxruntime.dylib");
        mac.platform = Some("darwin-arm64".into());
        let mut win = resource("onnxruntime", "onnxruntime/onnxruntime.dll");
        win.platform = Some("windows-x64".into());
        assert!(validate(&[mac.clone(), win]).is_ok());
        let everywhere = resource("onnxruntime", "other");
        assert!(field_error(&[mac, everywhere]));
        assert!(field_error(&[resource("a", "x/y"), resource("b", "x/y")]));
        assert!(field_error(&[resource("a", "x"), resource("b", "x/y")]));
        let mut odd = resource("a", "x");
        odd.platform = Some("amiga".into());
        assert!(field_error(&[odd]));
    }

    #[test]
    fn the_consent_key_changes_when_a_resource_changes() {
        let a = resource("a", "a");
        let mut b = resource("b", "b");
        let key = consent_key(&[&a, &b]);
        assert_eq!(key, consent_key(&[&b, &a]));
        b.sha256 = "b".repeat(64);
        assert_ne!(key, consent_key(&[&a, &b]));
    }

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("bobine-resources-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(store: &Store, r: &Resource, bytes: usize) {
        let file = store.file(r);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, vec![0u8; bytes]).unwrap();
        store.mark_ready(r).unwrap();
    }

    #[test]
    fn a_resource_is_ready_only_with_the_declared_sum_and_size() {
        let root = temp("ready");
        let store = Store::new(&root, "genez.trackine");
        let r = resource("edgetam", "edgetam/encoder.onnx");
        assert!(!store.is_ready(&r));
        put(&store, &r, 1_000);
        assert!(store.is_ready(&r));
        // Nouvelle version du plugin : même chemin, autre somme → à retélécharger.
        let mut updated = r.clone();
        updated.sha256 = "b".repeat(64);
        assert!(!store.is_ready(&updated));
        let mut resized = r.clone();
        resized.size = 999;
        assert!(!store.is_ready(&resized));
        store.remove(&r).unwrap();
        assert!(!store.file(&r).exists());
        assert!(!store.dir().join("edgetam").exists(), "dossier vide laissé");
    }

    #[test]
    fn pruning_removes_what_the_new_version_no_longer_declares() {
        let root = temp("prune");
        let store = Store::new(&root, "genez.trackine");
        let kept = resource("xfeat", "xfeat/xfeat.onnx");
        let gone = resource("old", "old/model.onnx");
        put(&store, &kept, 1_000);
        put(&store, &gone, 1_000);
        std::fs::create_dir_all(store.dir().join(".partial")).unwrap();
        std::fs::write(store.partial(&gone), b"part").unwrap();
        store.set_consent("k").unwrap();
        store.prune(&[&kept]).unwrap();
        assert!(store.is_ready(&kept));
        assert!(!store.file(&gone).exists() && !store.partial(&gone).exists());
        assert_eq!(store.consent().as_deref(), Some("k"));
    }

    #[test]
    fn the_data_folder_drops_its_oldest_files_beyond_its_cap() {
        let dir = temp("trim");
        std::fs::create_dir_all(dir.join("tracks")).unwrap();
        std::fs::write(dir.join("tracks/old.bin"), vec![0u8; 600]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("new.bin"), vec![0u8; 600]).unwrap();
        assert_eq!(trim_dir(&dir, 2_000), 0);
        assert_eq!(trim_dir(&dir, 1_000), 600);
        assert!(!dir.join("tracks").exists() && dir.join("new.bin").exists());
    }

    #[test]
    fn orphan_resources_and_data_are_removed() {
        let root = temp("orphans");
        for id in ["genez.kept", "genez.gone"] {
            std::fs::create_dir_all(Store::new(&root, id).dir()).unwrap();
            std::fs::create_dir_all(data_dir(&root, id)).unwrap();
        }
        remove_orphans(&root, &BTreeSet::from(["genez.kept".to_owned()]));
        assert!(Store::new(&root, "genez.kept").dir().exists());
        assert!(data_dir(&root, "genez.kept").exists());
        assert!(!Store::new(&root, "genez.gone").dir().exists());
        assert!(!data_dir(&root, "genez.gone").exists());
    }
}
