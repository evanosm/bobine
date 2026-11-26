//! Mises à jour (knowledge/07) : « Une mise à jour à signature falsifiée est refusée (test
//! automatisé). » Le VRAI plugin `tauri-plugin-updater` tourne sur le runtime simulé de
//! Tauri, face à un petit serveur HTTP local qui sert `latest.json` et le paquet.
//!
//! Fixtures (`tests/fixtures/updater`) : un paquet factice signé avec une clé de TEST (la clé
//! privée n'est pas dans le dépôt) et le même paquet signé par une autre clé.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri_plugin_updater::UpdaterExt;

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/updater")
        .join(name);
    std::fs::read(path).unwrap()
}

fn text(name: &str) -> String {
    String::from_utf8(fixture(name)).unwrap().trim().to_string()
}

/// Serveur local : `latest.json` annonce la version 9.9.9, `update.bin` est le paquet servi.
fn serve(package: Vec<u8>, signature: String) -> String {
    let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
    let port = server.server_addr().to_ip().unwrap().port();
    let base = format!("http://127.0.0.1:{port}");
    let target = tauri_plugin_updater::target().unwrap();
    let manifest = json!({
        "version": "9.9.9",
        "notes": "Notes de test",
        "pub_date": "2026-11-18T00:00:00Z",
        "platforms": {target: {"signature": signature, "url": format!("{base}/update.bin")}}
    })
    .to_string();
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            let body = if request.url() == "/latest.json" {
                manifest.clone().into_bytes()
            } else {
                package.clone()
            };
            let _ = request.respond(tiny_http::Response::from_data(body));
        }
    });
    base
}

/// Télécharge la mise à jour annoncée par le serveur, comme le fait l'app.
fn download(base: &str) -> Result<Vec<u8>, String> {
    let mut context = mock_context(noop_assets());
    context.config_mut().plugins.0.insert(
        "updater".into(),
        json!({
            "pubkey": text("test.key.pub"),
            "endpoints": [format!("{base}/latest.json")],
            // Serveur de test en HTTP local ; l'app, elle, n'accepte que HTTPS.
            "dangerousInsecureTransportProtocol": true
        }),
    );
    let app = mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .unwrap();
    let updater = app.updater().map_err(|e| e.to_string())?;
    tauri::async_runtime::block_on(async {
        let update = updater
            .check()
            .await
            .map_err(|e| e.to_string())?
            .ok_or("no update announced")?;
        assert_eq!(update.version, "9.9.9");
        update
            .download(|_, _| {}, || {})
            .await
            .map_err(|e| e.to_string())
    })
}

#[test]
fn genuine_update_is_downloaded_and_verified() {
    let base = serve(fixture("update.bin"), text("update.bin.sig"));
    assert_eq!(download(&base).unwrap(), fixture("update.bin"));
}

#[test]
fn tampered_package_is_refused() {
    let mut package = fixture("update.bin");
    package[0] ^= 0x01;
    let base = serve(package, text("update.bin.sig"));
    let error = download(&base).unwrap_err();
    assert!(error.to_lowercase().contains("signature"), "{error}");
}

#[test]
fn signature_from_another_key_is_refused() {
    let base = serve(fixture("update.bin"), text("update.bin.other-key.sig"));
    assert!(download(&base).is_err());
}
