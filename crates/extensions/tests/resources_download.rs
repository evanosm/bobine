//! Téléchargement des ressources de plugin (0.6.6-R) contre un petit serveur HTTP local : chaque
//! connexion reçoit une réponse écrite à la main (corps coupé, trop long, redirection, `Range`).

#![allow(clippy::unwrap_used)] // code de test

use editor_extensions::download::{DownloadError, Target, agent, download, sha256_of};
use editor_extensions::resources::hex;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const SIZE: usize = 200_000;

fn content() -> Vec<u8> {
    (0..SIZE).map(|i| (i % 251) as u8).collect()
}

fn sum(bytes: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}

/// Serveur local : rend son adresse et la liste des en-têtes `Range` reçus.
struct Server {
    base: String,
    ranges: Arc<Mutex<Vec<Option<String>>>>,
}

fn serve() -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").expect("port local");
    let base = format!("http://{}", listener.local_addr().expect("adresse"));
    let ranges = Arc::new(Mutex::new(Vec::new()));
    let seen = ranges.clone();
    let cuts = Arc::new(Mutex::new(0u32));
    let here = base.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let seen = seen.clone();
            let cuts = cuts.clone();
            let base = here.clone();
            std::thread::spawn(move || answer(stream, &base, &seen, &cuts));
        }
    });
    Server { base, ranges }
}

fn answer(mut stream: TcpStream, base: &str, seen: &Mutex<Vec<Option<String>>>, cuts: &Mutex<u32>) {
    let mut reader = BufReader::new(stream.try_clone().expect("flux"));
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let mut range: Option<u64> = None;
    let mut raw_range = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
            raw_range = Some(value.trim().to_owned());
            range = value.trim().trim_end_matches('-').parse().ok();
        }
    }
    seen.lock().unwrap().push(raw_range);
    let body = content();
    let ok = |stream: &mut TcpStream, from: u64| {
        let part = &body[from as usize..];
        let head = if from > 0 {
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{SIZE}\r\nConnection: close\r\n\r\n",
                part.len(),
                SIZE - 1
            )
        } else {
            format!("HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\nConnection: close\r\n\r\n")
        };
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(part);
    };
    match path.as_str() {
        "/ok" => ok(&mut stream, range.unwrap_or(0)),
        "/redirect" => {
            let head = format!(
                "HTTP/1.1 302 Found\r\nLocation: {base}/ok\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(head.as_bytes());
        }
        "/elsewhere" => {
            let _ = stream.write_all(
                b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.2:9/ok\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
        // Sans longueur annoncée, puis plus que la taille déclarée.
        "/endless" => {
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(&body);
            let _ = stream.write_all(&body);
        }
        // La longueur annoncée dépasse déjà la taille déclarée.
        "/announced-big" => {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                SIZE * 2
            );
            let _ = stream.write_all(head.as_bytes());
        }
        // Premier appel : coupé à la moitié ; ensuite, la suite (`Range`).
        "/cut" => {
            let mut count = cuts.lock().unwrap();
            *count += 1;
            if *count == 1 {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body[..SIZE / 2]);
            } else {
                drop(count);
                ok(&mut stream, range.unwrap_or(0));
            }
        }
        _ => {
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    }
    let _ = stream.flush();
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bobine-download-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Seulement le serveur local (en production : `resources::is_allowed_url`).
fn local(server: &Server) -> impl Fn(&str) -> bool + '_ {
    move |url: &str| url.starts_with(&server.base)
}

fn get(
    server: &Server,
    path: &str,
    dir: &std::path::Path,
    sha: &str,
    cancel: &AtomicBool,
) -> Result<(), DownloadError> {
    let url = format!("{}{path}", server.base);
    let file = dir.join("model/model.onnx");
    let partial = dir.join(".partial/model");
    download(
        &agent(),
        &Target {
            url: &url,
            file: &file,
            partial: &partial,
            size: SIZE as u64,
            sha256: sha,
        },
        &local(server),
        cancel,
        &mut |_| {},
    )
}

#[test]
fn a_verified_download_lands_in_place_and_leaves_no_partial_file() {
    let server = serve();
    let dir = temp("ok");
    get(
        &server,
        "/ok",
        &dir,
        &sum(&content()),
        &AtomicBool::new(false),
    )
    .expect("téléchargé");
    let file = dir.join("model/model.onnx");
    assert_eq!(sha256_of(&file).unwrap(), sum(&content()));
    assert!(!dir.join(".partial/model").exists());
}

#[test]
fn a_wrong_sum_keeps_nothing_on_disk() {
    let server = serve();
    let dir = temp("sum");
    let error = get(
        &server,
        "/ok",
        &dir,
        &"0".repeat(64),
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert_eq!(error, DownloadError::Checksum);
    assert!(!dir.join("model/model.onnx").exists());
    assert!(!dir.join(".partial/model").exists());
}

#[test]
fn a_server_sending_more_than_the_declared_size_is_cut() {
    let server = serve();
    for path in ["/endless", "/announced-big"] {
        let dir = temp(&format!("big{}", path.len()));
        let error = get(
            &server,
            path,
            &dir,
            &sum(&content()),
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert_eq!(error, DownloadError::TooLarge, "{path}");
        assert!(!dir.join(".partial/model").exists());
        assert!(!dir.join("model/model.onnx").exists());
    }
}

#[test]
fn a_redirection_is_followed_only_to_an_allowed_address() {
    let server = serve();
    let dir = temp("elsewhere");
    let error = get(
        &server,
        "/elsewhere",
        &dir,
        &sum(&content()),
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert!(matches!(error, DownloadError::Network(_)), "{error:?}");
    assert!(!dir.join("model/model.onnx").exists());
    // Une redirection permise mène au fichier.
    let dir = temp("redirect");
    get(
        &server,
        "/redirect",
        &dir,
        &sum(&content()),
        &AtomicBool::new(false),
    )
    .expect("suivie");
    assert!(dir.join("model/model.onnx").exists());
}

#[test]
fn a_cut_download_resumes_where_it_stopped() {
    let server = serve();
    let dir = temp("cut");
    let sha = sum(&content());
    let first = get(&server, "/cut", &dir, &sha, &AtomicBool::new(false)).unwrap_err();
    assert!(matches!(first, DownloadError::Network(_)), "{first:?}");
    let kept = std::fs::metadata(dir.join(".partial/model"))
        .expect("partiel gardé")
        .len();
    assert!(kept > 0 && kept < SIZE as u64);
    get(&server, "/cut", &dir, &sha, &AtomicBool::new(false)).expect("repris");
    assert_eq!(sha256_of(&dir.join("model/model.onnx")).unwrap(), sha);
    let ranges = server.ranges.lock().unwrap().clone();
    assert_eq!(ranges.last().cloned().flatten(), Some(format!("{kept}-")));
}

#[test]
fn a_cancelled_download_stops_then_resumes_later() {
    let server = serve();
    let dir = temp("cancel");
    let sha = sum(&content());
    let cancel = AtomicBool::new(false);
    let url = format!("{}/ok", server.base);
    let file = dir.join("model/model.onnx");
    let partial = dir.join(".partial/model");
    let target = Target {
        url: &url,
        file: &file,
        partial: &partial,
        size: SIZE as u64,
        sha256: &sha,
    };
    let error = download(&agent(), &target, &local(&server), &cancel, &mut |done| {
        if done > 0 {
            cancel.store(true, Ordering::SeqCst);
        }
    })
    .unwrap_err();
    assert_eq!(error, DownloadError::Cancelled);
    assert!(!file.exists());
    cancel.store(false, Ordering::SeqCst);
    download(&agent(), &target, &local(&server), &cancel, &mut |_| {}).expect("repris");
    assert_eq!(sha256_of(&file).unwrap(), sha);
}

/// Hôtes réels d'une release GitHub publique (réseau) : `cargo test -p editor-extensions --test
/// resources_download -- --ignored`. Vérifié le 2026-11-29 (github.com → release-assets).
#[test]
#[ignore = "réseau"]
fn a_real_github_release_downloads_through_the_allowed_hosts() {
    let dir = temp("github");
    let file = dir.join("model.safetensors");
    let partial = dir.join(".partial/model");
    download(
        &agent(),
        &Target {
            url: "https://github.com/evanosm/bobine-scaline/releases/download/modeles-1/realesr-animevideov3.safetensors",
            file: &file,
            partial: &partial,
            size: 1_247_336,
            sha256: "b8478fcaa9e3681a1f2bf47a56d5f0edf2a7e7fe35b26b9ccb0e177960fac07d",
        },
        &editor_extensions::resources::is_allowed_url,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .expect("téléchargé depuis GitHub");
    assert!(file.exists());
}
