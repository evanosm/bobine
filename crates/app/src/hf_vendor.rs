//! Fichiers tiers des compositions HyperFrames (0.9) : GSAP et le moteur de page d'HyperFrames.
//! Téléchargés par Bobine au premier usage, version figée, taille et SHA-256 vérifiés AVANT d'être
//! mis en place (`editor_extensions::download`) ; jamais livrés dans le dépôt AGPL (décision de
//! l'utilisateur du 2026-12-09). Servis à l'aperçu en direct (`hf_live`).

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Un fichier figé : nom servi à l'aperçu (sous `__bobine/`), adresse, taille et somme.
pub struct Vendor {
    pub name: &'static str,
    url: &'static str,
    size: u64,
    sha256: &'static str,
}

/// GSAP à la version des pages du banc (court-viral) ; moteur de page de la version de
/// `scripts/hf-render.sh`. Changer de version = nouvelles tailles et sommes (`shasum -a 256`).
pub const FILES: &[Vendor] = &[
    Vendor {
        name: "gsap/gsap.min.js",
        url: "https://cdn.jsdelivr.net/npm/gsap@3.15.0/dist/gsap.min.js",
        size: 72_927,
        sha256: "92bb9a96476f983d212a2bc4f54c889039c1696dd4461d40a736860938570fbb",
    },
    Vendor {
        name: "gsap/CustomEase.min.js",
        url: "https://cdn.jsdelivr.net/npm/gsap@3.15.0/dist/CustomEase.min.js",
        size: 7_143,
        sha256: "466e426a5c60c21c94b15a30a3dffacac9bb39ce8f4e07d071d7d4bb1be43390",
    },
    Vendor {
        name: "runtime.js",
        url: "https://cdn.jsdelivr.net/npm/hyperframes@0.10.21/dist/hyperframe.runtime.iife.js",
        size: 840_518,
        sha256: "84fb4ffd4f98a63ce9cd7e1950b490736ab4fa71549daba9c8e770294f8a2435",
    },
];

static DIR: OnceLock<PathBuf> = OnceLock::new();
/// Un téléchargement à la fois ; un échec n'est pas réessayé avant le prochain lancement.
static FETCHING: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);

/// Dossier des fichiers, posé une fois au lancement (`<données de l'app>/hf-vendor`).
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// Fichier `name` s'il est déjà là (il n'est mis en place qu'une fois vérifié).
pub fn file(name: &str) -> Option<PathBuf> {
    FILES.iter().find(|v| v.name == name)?;
    let path = DIR.get()?.join(name);
    path.is_file().then_some(path)
}

/// Vrai si tous les fichiers sont là.
pub fn ready() -> bool {
    FILES.iter().all(|v| file(v.name).is_some())
}

/// Télécharge en arrière-plan ce qui manque, puis appelle `done` (même en cas d'échec).
pub fn fetch_missing(done: impl Fn() + Send + 'static) {
    if ready() || FAILED.load(Ordering::SeqCst) || FETCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = fetch_all() {
            tracing::warn!(error = %e, "fichiers des compositions HyperFrames non téléchargés");
            FAILED.store(true, Ordering::SeqCst);
        }
        FETCHING.store(false, Ordering::SeqCst);
        done();
    });
}

fn fetch_all() -> Result<(), String> {
    use editor_extensions::download::{Target, agent, download};
    let dir = DIR.get().ok_or("dossier des fichiers HyperFrames absent")?;
    let agent = agent();
    let never = AtomicBool::new(false);
    for vendor in FILES {
        let file = dir.join(vendor.name);
        if file.is_file() {
            continue;
        }
        let partial = dir.join(".partial").join(vendor.name);
        let target = Target {
            url: vendor.url,
            file: &file,
            partial: &partial,
            size: vendor.size,
            sha256: vendor.sha256,
        };
        download(&agent, &target, &allowed, &never, &mut |_| {})
            .map_err(|e| format!("{} : {}", vendor.name, e.message()))?;
    }
    Ok(())
}

/// Adresses permises, redirections comprises : le CDN de jsdelivr seulement.
fn allowed(url: &str) -> bool {
    url.starts_with("https://cdn.jsdelivr.net/npm/")
        || url.starts_with("https://fastly.jsdelivr.net/npm/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_vendor_file_comes_from_the_cdn_at_a_fixed_version_with_a_checksum() {
        for v in FILES {
            assert!(allowed(v.url), "{}", v.url);
            assert!(
                v.url.contains('@') && !v.url.contains("@latest"),
                "{}",
                v.url
            );
            assert_eq!(v.sha256.len(), 64);
            assert!(v.size > 0);
        }
        assert!(!allowed("https://cdn.jsdelivr.net.evil.com/npm/gsap.js"));
        assert!(!allowed("http://cdn.jsdelivr.net/npm/gsap.js"));
    }
}
