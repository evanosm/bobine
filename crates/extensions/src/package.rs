//! Paquet d'une extension : ses fichiers en mémoire, lus depuis un dossier (mode développeur) ou
//! une archive `.bobine-ext` (zip). Un paquet reçu est HOSTILE : taille et nombre de fichiers
//! plafonnés, chemins vérifiés (pas de sortie du dossier), liens symboliques ignorés.
//!
//! Signature : la marketplace signe en Ed25519 l'empreinte SHA-256 du contenu (fichier
//! `bobine.sig`, base64url) ; l'app vérifie avec les clés publiques de Genez avant d'installer.

use crate::error::ExtError;
use crate::manifest::{MANIFEST_FILE, Manifest, is_safe_path};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{Context, SHA256};
use ring::signature::{ED25519, UnparsedPublicKey};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;

/// Signature du paquet, exclue de l'empreinte.
pub const SIGNATURE_FILE: &str = "bobine.sig";
/// Plafonds d'un paquet (un worker natif par plateforme tient dedans ; les modèles d'IA se
/// téléchargent à part, au premier usage).
pub const MAX_FILES: usize = 2_000;
pub const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Package {
    pub manifest: Manifest,
    /// Chemin relatif (`/`) → contenu.
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Package {
    /// Lit un dossier (mode développeur). Les liens symboliques et fichiers cachés sont ignorés.
    pub fn from_dir(root: &Path) -> Result<Package, ExtError> {
        let mut files = BTreeMap::new();
        let mut total = 0u64;
        collect(root, root, &mut files, &mut total)?;
        Package::from_files(files)
    }

    /// Lit une archive zip en mémoire.
    pub fn from_zip(bytes: &[u8]) -> Result<Package, ExtError> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| ExtError::package(format!("not a zip archive: {e}")))?;
        if archive.len() > MAX_FILES {
            return Err(ExtError::package("too many files"));
        }
        let mut files = BTreeMap::new();
        let mut total = 0u64;
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| ExtError::package(e.to_string()))?;
            if entry.is_dir() {
                continue;
            }
            if entry.is_symlink() {
                return Err(ExtError::package("symbolic links are not allowed"));
            }
            let name = entry
                .name()
                .map_err(|e| ExtError::package(e.to_string()))?
                .into_owned();
            if !is_safe_path(&name) {
                return Err(ExtError::package(format!("unsafe path `{name}`")));
            }
            // La taille annoncée peut mentir : on lit au plus le plafond + 1 octet.
            let mut data = Vec::new();
            (&mut entry)
                .take(MAX_FILE_BYTES + 1)
                .read_to_end(&mut data)
                .map_err(|e| ExtError::package(e.to_string()))?;
            add(&mut files, &mut total, name, data)?;
        }
        Package::from_files(files)
    }

    fn from_files(files: BTreeMap<String, Vec<u8>>) -> Result<Package, ExtError> {
        let json = files
            .get(MANIFEST_FILE)
            .ok_or_else(|| ExtError::package("bobine.json is missing at the root"))?;
        let names: BTreeSet<String> = files.keys().cloned().collect();
        let manifest = Manifest::parse(json, &names)?;
        Ok(Package { manifest, files })
    }

    /// Empreinte SHA-256 du contenu, signature exclue : chemins triés, chacun suivi de sa taille
    /// et de ses octets (deux paquets différents n'ont jamais la même suite d'octets hachée).
    pub fn digest(&self) -> [u8; 32] {
        let mut context = Context::new(&SHA256);
        for (path, data) in self.files.iter().filter(|(p, _)| *p != SIGNATURE_FILE) {
            context.update(path.as_bytes());
            context.update(&[0]);
            context.update(&(data.len() as u64).to_le_bytes());
            context.update(data);
        }
        let mut out = [0u8; 32];
        out.copy_from_slice(context.finish().as_ref());
        out
    }

    /// Vérifie `bobine.sig` avec l'une des clés publiques (Ed25519, 32 octets).
    pub fn verify(&self, public_keys: &[&[u8]]) -> Result<(), ExtError> {
        let encoded = self.files.get(SIGNATURE_FILE).ok_or(ExtError::Signature)?;
        let text = std::str::from_utf8(encoded).map_err(|_| ExtError::Signature)?;
        let signature = URL_SAFE_NO_PAD
            .decode(text.trim())
            .map_err(|_| ExtError::Signature)?;
        let digest = self.digest();
        let valid = public_keys.iter().any(|key| {
            UnparsedPublicKey::new(&ED25519, key)
                .verify(&digest, &signature)
                .is_ok()
        });
        if valid {
            Ok(())
        } else {
            Err(ExtError::Signature)
        }
    }

    /// Taille totale des fichiers.
    pub fn size(&self) -> u64 {
        self.files.values().map(|d| d.len() as u64).sum()
    }
}

fn add(
    files: &mut BTreeMap<String, Vec<u8>>,
    total: &mut u64,
    name: String,
    data: Vec<u8>,
) -> Result<(), ExtError> {
    let size = data.len() as u64;
    if size > MAX_FILE_BYTES {
        return Err(ExtError::package(format!("`{name}` is too big")));
    }
    *total += size;
    if *total > MAX_TOTAL_BYTES {
        return Err(ExtError::package("package is too big"));
    }
    if files.len() >= MAX_FILES {
        return Err(ExtError::package("too many files"));
    }
    // Deux entrées de même nom (zip forgé) : refus, sinon laquelle est signée ?
    if files.insert(name.clone(), data).is_some() {
        return Err(ExtError::package(format!("`{name}` appears twice")));
    }
    Ok(())
}

fn collect(
    root: &Path,
    dir: &Path,
    files: &mut BTreeMap<String, Vec<u8>>,
    total: &mut u64,
) -> Result<(), ExtError> {
    walk(root, dir, &mut |relative, path| {
        let data = std::fs::read(path).map_err(ExtError::io)?;
        add(files, total, relative, data)
    })
}

/// Le manifeste d'un dossier installé, validé contre la LISTE de ses fichiers, sans les lire :
/// servir une page d'un plugin ne doit pas charger ses programmes natifs (des centaines de Mo).
pub fn manifest_in_dir(root: &Path) -> Result<Manifest, ExtError> {
    let mut names = BTreeSet::new();
    walk(root, root, &mut |relative, _| {
        if names.len() >= MAX_FILES {
            return Err(ExtError::package("too many files"));
        }
        names.insert(relative);
        Ok(())
    })?;
    let json = std::fs::read(root.join(MANIFEST_FILE)).map_err(ExtError::io)?;
    Manifest::parse(&json, &names)
}

/// Parcourt les fichiers d'un dossier de paquet : `visit(chemin relatif, chemin complet)`.
/// Fichiers cachés, `node_modules` et liens symboliques ignorés ; chemins et tailles vérifiés.
fn walk(
    root: &Path,
    dir: &Path,
    visit: &mut dyn FnMut(String, &Path) -> Result<(), ExtError>,
) -> Result<(), ExtError> {
    let entries = std::fs::read_dir(dir).map_err(ExtError::io)?;
    for entry in entries {
        let entry = entry.map_err(ExtError::io)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // Fichiers cachés (`.git`, `.DS_Store`) et `node_modules` : jamais dans un paquet.
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        // `file_type` ne suit pas les liens : un lien symbolique n'est ni fichier ni dossier ici.
        let kind = entry.file_type().map_err(ExtError::io)?;
        let path = entry.path();
        if kind.is_dir() {
            walk(root, &path, visit)?;
        } else if kind.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(ExtError::io)?
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if !is_safe_path(&relative) {
                return Err(ExtError::package(format!("unsafe path `{relative}`")));
            }
            let size = entry.metadata().map_err(ExtError::io)?.len();
            if size > MAX_FILE_BYTES {
                return Err(ExtError::package(format!("`{relative}` is too big")));
            }
            visit(relative, &path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::io::Write;

    pub fn skill_files() -> Vec<(&'static str, Vec<u8>)> {
        vec![
            (
                "bobine.json",
                serde_json::json!({
                    "id": "someone.podcast", "kind": "skill",
                    "name": {"fr": "Podcast", "en": "Podcast"},
                    "version": "1.0.0", "api": "1", "skill": "skill.md"
                })
                .to_string()
                .into_bytes(),
            ),
            ("skill.md", b"Coupe les blancs au-dela de 0,8 s.".to_vec()),
        ]
    }

    pub fn zip_of(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut out);
            let options = zip::write::SimpleFileOptions::default();
            for (name, data) in entries {
                writer.start_file(*name, options).unwrap();
                writer.write_all(data).unwrap();
            }
            writer.finish().unwrap();
        }
        out.into_inner()
    }

    pub fn signed(entries: &[(&str, Vec<u8>)], key: &Ed25519KeyPair) -> Vec<(String, Vec<u8>)> {
        let unsigned = Package::from_zip(&zip_of(entries)).unwrap();
        let signature = URL_SAFE_NO_PAD.encode(key.sign(&unsigned.digest()).as_ref());
        let mut all: Vec<(String, Vec<u8>)> = entries
            .iter()
            .map(|(n, d)| ((*n).to_owned(), d.clone()))
            .collect();
        all.push((SIGNATURE_FILE.to_owned(), signature.into_bytes()));
        all
    }

    pub fn key() -> Ed25519KeyPair {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
    }

    fn as_refs(list: &[(String, Vec<u8>)]) -> Vec<(&str, Vec<u8>)> {
        list.iter().map(|(n, d)| (n.as_str(), d.clone())).collect()
    }

    #[test]
    fn a_zip_package_is_read_and_its_manifest_validated() {
        let package = Package::from_zip(&zip_of(&skill_files())).unwrap();
        assert_eq!(package.manifest.id, "someone.podcast");
        assert_eq!(package.files.len(), 2);
    }

    #[test]
    fn a_zip_entry_that_leaves_the_package_is_refused() {
        let mut entries = skill_files();
        entries.push(("../../evil.sh", b"rm".to_vec()));
        assert!(matches!(
            Package::from_zip(&zip_of(&entries)),
            Err(ExtError::Package { .. })
        ));
    }

    #[test]
    fn a_package_without_manifest_is_refused() {
        let entries = vec![("skill.md", b"x".to_vec())];
        assert!(matches!(
            Package::from_zip(&zip_of(&entries)),
            Err(ExtError::Package { .. })
        ));
    }

    #[test]
    fn a_signed_package_verifies_and_any_change_breaks_the_signature() {
        let signer = key();
        let public = signer.public_key().as_ref().to_vec();
        let signed = signed(&skill_files(), &signer);
        let package = Package::from_zip(&zip_of(&as_refs(&signed))).unwrap();
        assert!(package.verify(&[&public]).is_ok());

        // Un octet de plus dans les consignes : la signature ne vaut plus.
        let mut tampered = signed.clone();
        if let Some(entry) = tampered.iter_mut().find(|(n, _)| n == "skill.md") {
            entry.1.push(b'!');
        }
        let package = Package::from_zip(&zip_of(&as_refs(&tampered))).unwrap();
        assert_eq!(package.verify(&[&public]), Err(ExtError::Signature));

        // Une autre clé ne la reconnaît pas ; sans signature, refus aussi.
        let other = key();
        let package = Package::from_zip(&zip_of(&as_refs(&signed))).unwrap();
        assert_eq!(
            package.verify(&[other.public_key().as_ref()]),
            Err(ExtError::Signature)
        );
        let unsigned = Package::from_zip(&zip_of(&skill_files())).unwrap();
        assert_eq!(unsigned.verify(&[&public]), Err(ExtError::Signature));
    }

    #[test]
    fn a_folder_package_skips_hidden_files_and_node_modules() {
        let dir = std::env::temp_dir().join(format!("bobine-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
        for (name, data) in skill_files() {
            std::fs::write(dir.join(name), data).unwrap();
        }
        std::fs::write(dir.join(".git/config"), b"x").unwrap();
        std::fs::write(dir.join("node_modules/x/index.js"), b"x").unwrap();
        let package = Package::from_dir(&dir).unwrap();
        assert_eq!(
            package.files.keys().cloned().collect::<Vec<_>>(),
            vec!["bobine.json".to_owned(), "skill.md".to_owned()]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
