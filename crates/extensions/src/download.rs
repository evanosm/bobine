//! Téléchargement d'une ressource de plugin (lot 0.6.6-R), par Bobine seulement : en flux dans un
//! fichier partiel, taille contrôlée PENDANT la lecture (coupé au-delà de la taille déclarée),
//! somme SHA-256 vérifiée AVANT de renommer le fichier à sa place. Les redirections sont suivies à
//! la main : chaque adresse est revérifiée (`resources::is_allowed_url` en production).
//!
//! Reprise : un téléchargement coupé (réseau, annulation) garde son fichier partiel ; le suivant
//! demande la suite (`Range`), ou repart de zéro si le serveur renvoie tout le fichier. Une somme
//! fausse ou un fichier trop gros ne laisse rien sur le disque.

use crate::resources::{codes, hex};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const MAX_REDIRECTS: usize = 5;
const CHUNK: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    /// Réseau, statut inattendu, hôte refusé, connexion coupée (fichier partiel gardé).
    Network(String),
    /// Somme différente du manifeste : fichier supprimé.
    Checksum,
    /// Plus que la taille déclarée : coupé, fichier supprimé.
    TooLarge,
    /// Disque plein : fichier partiel supprimé (place rendue).
    DiskFull,
    /// Arrêt demandé (fichier partiel gardé pour la reprise).
    Cancelled,
    /// Autre erreur d'écriture.
    Disk(String),
}

impl DownloadError {
    /// Code rendu au plugin.
    pub fn code(&self) -> &'static str {
        match self {
            DownloadError::Network(_) | DownloadError::Disk(_) => codes::NETWORK,
            DownloadError::Checksum => codes::CHECKSUM,
            DownloadError::TooLarge => codes::TOO_LARGE,
            DownloadError::DiskFull => codes::DISK_FULL,
            DownloadError::Cancelled => codes::CANCELLED,
        }
    }

    pub fn message(&self) -> String {
        match self {
            DownloadError::Network(m) => format!("network: {m}"),
            DownloadError::Disk(m) => format!("disk: {m}"),
            DownloadError::Checksum => "the file does not match its sha256".to_owned(),
            DownloadError::TooLarge => "the server sent more than the declared size".to_owned(),
            DownloadError::DiskFull => "not enough disk space".to_owned(),
            DownloadError::Cancelled => "download cancelled".to_owned(),
        }
    }
}

/// Ce qu'il faut télécharger, et où.
pub struct Target<'a> {
    pub url: &'a str,
    /// Place finale (le dossier parent est créé).
    pub file: &'a Path,
    /// Fichier partiel, sur le même disque (renommé en `file` une fois vérifié).
    pub partial: &'a Path,
    pub size: u64,
    pub sha256: &'a str,
}

/// Client HTTP des ressources : redirections NON suivies (vérifiées une à une par `download`),
/// statuts rendus tels quels, délais bornés (connexion, réponse, total de 2 h pour 512 Mo).
pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(2 * 60 * 60)))
        .build()
        .new_agent()
}

/// Télécharge `target` ; `allowed` dit si une adresse (celle du manifeste puis chaque
/// redirection) est permise ; `progress` reçoit les octets reçus du fichier (reprise comprise).
pub fn download(
    agent: &ureq::Agent,
    target: &Target,
    allowed: &dyn Fn(&str) -> bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), DownloadError> {
    if let Some(dir) = target.partial.parent() {
        std::fs::create_dir_all(dir).map_err(disk)?;
    }
    let mut have = std::fs::metadata(target.partial).map_or(0, |m| m.len());
    if have > target.size {
        remove(target.partial);
        have = 0;
    }
    if have < target.size {
        receive(agent, target, have, allowed, cancel, progress)?;
    }
    progress(target.size);
    if sha256_of(target.partial).map_err(disk)? != target.sha256 {
        remove(target.partial);
        return Err(DownloadError::Checksum);
    }
    if let Some(dir) = target.file.parent() {
        std::fs::create_dir_all(dir).map_err(disk)?;
    }
    std::fs::rename(target.partial, target.file).map_err(disk)
}

/// Suit les redirections permises et écrit le corps dans le fichier partiel, à partir de `from`.
fn receive(
    agent: &ureq::Agent,
    target: &Target,
    mut from: u64,
    allowed: &dyn Fn(&str) -> bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), DownloadError> {
    let mut url = target.url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        if !allowed(&url) {
            return Err(DownloadError::Network(
                "address or redirection outside the allowed hosts".to_owned(),
            ));
        }
        let mut request = agent.get(&url);
        if from > 0 {
            request = request.header("Range", format!("bytes={from}-"));
        }
        let response = request.call().map_err(network)?;
        let status = response.status().as_u16();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        match status {
            301 | 302 | 303 | 307 | 308 => {
                // Une redirection relative ou absente est refusée (GitHub donne une URL complète).
                url = header("location").unwrap_or_default();
            }
            200 => return write_body(response, target, 0, cancel, progress),
            206 => {
                let expected = format!("bytes {from}-");
                if !header("content-range").is_some_and(|r| r.starts_with(&expected)) {
                    remove(target.partial);
                    return Err(DownloadError::Network("unexpected range".to_owned()));
                }
                return write_body(response, target, from, cancel, progress);
            }
            // La suite demandée n'existe pas (fichier partiel faux) : on repart de zéro.
            416 if from > 0 => {
                remove(target.partial);
                from = 0;
                url = target.url.to_owned();
            }
            _ => return Err(DownloadError::Network(format!("status {status}"))),
        }
    }
    Err(DownloadError::Network("too many redirections".to_owned()))
}

fn write_body(
    response: ureq::http::Response<ureq::Body>,
    target: &Target,
    from: u64,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), DownloadError> {
    let announced = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if announced.is_some_and(|len| from.saturating_add(len) > target.size) {
        remove(target.partial);
        return Err(DownloadError::TooLarge);
    }
    let mut file = if from == 0 {
        std::fs::File::create(target.partial)
    } else {
        std::fs::OpenOptions::new()
            .append(true)
            .open(target.partial)
    }
    .map_err(|e| written(e, target.partial))?;
    let mut reader = response.into_body().into_reader();
    let mut buffer = vec![0u8; CHUNK];
    let mut done = from;
    progress(done);
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(DownloadError::Cancelled);
        }
        let n = reader.read(&mut buffer).map_err(network)?;
        if n == 0 {
            break;
        }
        if done + n as u64 > target.size {
            drop(file);
            remove(target.partial);
            return Err(DownloadError::TooLarge);
        }
        file.write_all(&buffer[..n])
            .map_err(|e| written(e, target.partial))?;
        done += n as u64;
        progress(done);
    }
    file.sync_all().map_err(|e| written(e, target.partial))?;
    if done != target.size {
        return Err(DownloadError::Network(
            "connection closed before the end".to_owned(),
        ));
    }
    Ok(())
}

/// SHA-256 d'un fichier, en hexadécimal minuscule.
pub fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut context = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = vec![0u8; CHUNK];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        context.update(&buffer[..n]);
    }
    Ok(hex(context.finish().as_ref()))
}

fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
}

fn network(error: impl std::fmt::Display) -> DownloadError {
    DownloadError::Network(error.to_string())
}

fn disk(error: std::io::Error) -> DownloadError {
    if is_full(&error) {
        DownloadError::DiskFull
    } else {
        DownloadError::Disk(error.to_string())
    }
}

/// Erreur d'écriture du fichier partiel : disque plein → partiel supprimé (place rendue).
fn written(error: std::io::Error, partial: &Path) -> DownloadError {
    let error = disk(error);
    if error == DownloadError::DiskFull {
        remove(partial);
    }
    error
}

pub fn is_full(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded
    )
}
