//! Protocole des programmes natifs d'un plugin (lot P4 de `docs/plugins/plan-v1.md`), PUR : plateforme
//! courante, cadre des messages en lignes JSON, lecture d'une ligne avec plafond. Le lancement et la
//! surveillance du processus sont dans `worker.rs` ; la politique (qui peut lancer quoi) dans l'app.
//!
//! Le worker est lancé avec `--bobine-worker 1`, lit des requêtes sur stdin et écrit sur stdout, une
//! ligne JSON par message :
//! - requête (app → worker) : `{"id":1,"method":"luma","params":{…}}` ;
//! - réponse : `{"id":1,"result":…}` ou `{"id":1,"error":{"code":"bad_params","message":"…"}}` ;
//! - progression : `{"progress":{"id":1,"value":0.4}}` (entre 0 et 1).
//!
//! stderr va au journal de l'app. Le worker s'arrête quand stdin se ferme (l'app est partie).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::io::BufRead;

/// Argument donné au programme natif : `--bobine-worker <version du protocole>`.
pub const WORKER_ARG: &str = "--bobine-worker";
pub const PROTOCOL_VERSION: &str = "1";
/// Variable d'environnement : le dossier de travail du worker (images reçues, fichiers produits).
pub const WORK_DIR_ENV: &str = "BOBINE_WORK_DIR";
/// Plafond d'une ligne du worker : au-delà, il est arrêté (jamais de mémoire sans limite).
pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

/// Codes d'erreur donnés par l'hôte (un worker donne les siens dans ses réponses).
pub mod codes {
    /// L'appel a dépassé son délai : le worker est tué.
    pub const TIMEOUT: &str = "timeout";
    /// Le worker s'est arrêté (plantage, sortie, ligne trop longue) : relancé au prochain appel.
    pub const WORKER_CRASHED: &str = "worker_crashed";
    /// Le worker n'a pas pu être lancé (fichier absent, refus du système).
    pub const SPAWN_FAILED: &str = "spawn_failed";
    /// Un appel est déjà en cours pour ce plugin (un à la fois).
    pub const BUSY: &str = "busy";
    /// Le plugin a été arrêté pendant l'appel (désactivé, désinstallé, app fermée).
    pub const STOPPED: &str = "stopped";
    /// Conditions non remplies : permission, signature, plugin désactivé ou incompatible.
    pub const NOT_ALLOWED: &str = "not_allowed";
    /// Pas de programme natif pour cette plateforme.
    pub const NO_WORKER: &str = "no_worker";
    /// Paramètres refusés par l'hôte.
    pub const INVALID_PARAMS: &str = "invalid_params";
    /// Code d'erreur illisible renvoyé par un worker.
    pub const WORKER_ERROR: &str = "worker_error";
    /// Plus assez de place sur le disque (images de travail ou rendu).
    pub const DISK_FULL: &str = "disk_full";
}

/// La plateforme de ce build, au format des clés de `native` dans le manifeste.
pub fn current_platform() -> Option<&'static str> {
    // `cfg!` est évalué à la compilation : une seule branche est vraie pour un build donné.
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("darwin-arm64")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("darwin-x64")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("windows-x64")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x64")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("linux-arm64")
    } else {
        None
    }
}

/// Erreur d'un appel natif, avec un `code` stable (voir `codes`, ou celui du worker).
#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize, Type)]
#[error("{code}: {message}")]
pub struct NativeError {
    pub code: String,
    pub message: String,
    /// Secondes avant de réessayer (rendu cloud : `too_many_jobs`, `too_many_cancels`), rendu au
    /// plugin dans `error.data.retry_after`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u32>,
}

impl NativeError {
    pub fn new(code: &str, message: impl Into<String>) -> NativeError {
        NativeError {
            code: code.to_owned(),
            message: message.into(),
            retry_after: None,
        }
    }
}

/// Un message reçu du worker.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// Réponse à la requête `id` : son résultat ou son erreur.
    Reply {
        id: u64,
        outcome: Result<Value, NativeError>,
    },
    /// Avancement de la requête `id`, entre 0 et 1.
    Progress { id: u64, value: f64 },
}

/// Une ligne de requête, `\n` final compris.
pub fn encode_request(id: u64, method: &str, params: &Value) -> String {
    let request = serde_json::json!({ "id": id, "method": method, "params": params });
    format!("{request}\n")
}

/// Lit un message du worker. `None` : la ligne n'est pas un message du protocole (le worker a
/// écrit autre chose sur stdout) ; l'hôte l'ignore.
pub fn parse_incoming(line: &[u8]) -> Option<Incoming> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let object = value.as_object()?;
    if let Some(progress) = object.get("progress") {
        let id = progress.get("id")?.as_u64()?;
        let raw = progress.get("value")?.as_f64()?;
        // Une valeur hors de [0, 1] (ou NaN) est ramenée dedans : la barre ne recule ni ne déborde.
        let value = if raw.is_finite() {
            raw.clamp(0.0, 1.0)
        } else {
            0.0
        };
        return Some(Incoming::Progress { id, value });
    }
    let id = object.get("id")?.as_u64()?;
    if let Some(error) = object.get("error") {
        return Some(Incoming::Reply {
            id,
            outcome: Err(worker_error(error)),
        });
    }
    let result = object.get("result")?.clone();
    Some(Incoming::Reply {
        id,
        outcome: Ok(result),
    })
}

/// L'erreur décrite par un worker, nettoyée : code court en `snake_case`, message borné.
fn worker_error(error: &Value) -> NativeError {
    let code = error.get("code").and_then(Value::as_str).unwrap_or("");
    let valid = !code.is_empty()
        && code.len() <= 40
        && code
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    let message: String = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(500)
        .collect();
    NativeError {
        code: if valid { code } else { codes::WORKER_ERROR }.to_owned(),
        message,
        retry_after: None,
    }
}

/// Une ligne lue, ou la raison de l'arrêt.
#[derive(Debug, PartialEq)]
pub enum Line {
    Text(Vec<u8>),
    /// La ligne dépasse le plafond : le flux n'est plus fiable, le worker sera arrêté.
    TooLong,
    /// Fin du flux : le worker s'est arrêté.
    End,
}

/// Lit une ligne (sans le `\n`, ni le `\r` d'un worker Windows), en gardant au plus `max` octets.
/// Contrairement à `read_line`, une ligne géante ne remplit jamais la mémoire.
pub fn read_line(reader: &mut impl BufRead, max: usize) -> std::io::Result<Line> {
    let mut line = Vec::new();
    loop {
        // `fill_buf` donne ce qui est déjà en mémoire tampon (ou lit un bloc) sans le consommer.
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(if line.is_empty() {
                Line::End
            } else {
                Line::Text(line)
            });
        }
        let (used, done) = match chunk.iter().position(|&b| b == b'\n') {
            Some(i) => (i + 1, true),
            None => (chunk.len(), false),
        };
        let content = if done { &chunk[..used - 1] } else { chunk };
        if line.len() + content.len() > max {
            return Ok(Line::TooLong);
        }
        line.extend_from_slice(content);
        reader.consume(used);
        if done {
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            return Ok(Line::Text(line));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::io::Cursor;

    #[test]
    fn this_build_has_a_known_platform() {
        let platform = current_platform().expect("plateforme connue");
        assert!(crate::manifest::PLATFORMS.contains(&platform));
    }

    #[test]
    fn a_request_is_one_json_line() {
        let line = encode_request(7, "luma", &json!({ "frames": "frames-1.json" }));
        assert!(line.ends_with('\n'));
        assert_eq!(line.matches('\n').count(), 1);
        let value: Value = serde_json::from_str(line.trim_end()).expect("JSON");
        assert_eq!(
            value,
            json!({ "id": 7, "method": "luma", "params": { "frames": "frames-1.json" } })
        );
    }

    #[test]
    fn a_reply_carries_its_result_or_its_error() {
        assert_eq!(
            parse_incoming(br#"{"id":3,"result":{"luma":0.5}}"#),
            Some(Incoming::Reply {
                id: 3,
                outcome: Ok(json!({ "luma": 0.5 }))
            })
        );
        assert_eq!(
            parse_incoming(br#"{"id":3,"error":{"code":"bad_params","message":"no frames"}}"#),
            Some(Incoming::Reply {
                id: 3,
                outcome: Err(NativeError::new("bad_params", "no frames"))
            })
        );
    }

    #[test]
    fn a_null_result_is_still_a_reply() {
        assert_eq!(
            parse_incoming(br#"{"id":1,"result":null}"#),
            Some(Incoming::Reply {
                id: 1,
                outcome: Ok(Value::Null)
            })
        );
    }

    #[test]
    fn progress_is_kept_between_zero_and_one() {
        assert_eq!(
            parse_incoming(br#"{"progress":{"id":2,"value":0.25}}"#),
            Some(Incoming::Progress { id: 2, value: 0.25 })
        );
        assert_eq!(
            parse_incoming(br#"{"progress":{"id":2,"value":7}}"#),
            Some(Incoming::Progress { id: 2, value: 1.0 })
        );
        assert_eq!(
            parse_incoming(br#"{"progress":{"id":2,"value":-1}}"#),
            Some(Incoming::Progress { id: 2, value: 0.0 })
        );
    }

    #[test]
    fn a_line_outside_the_protocol_is_ignored() {
        assert_eq!(parse_incoming(b"hello"), None);
        assert_eq!(parse_incoming(b"[1,2]"), None);
        assert_eq!(parse_incoming(br#"{"id":-1,"result":1}"#), None);
        assert_eq!(parse_incoming(br#"{"id":1}"#), None);
    }

    #[test]
    fn a_strange_worker_error_code_is_replaced_and_its_message_bounded() {
        let long = "x".repeat(2000);
        let line = format!(r#"{{"id":1,"error":{{"code":"Bad Code!","message":"{long}"}}}}"#);
        let Some(Incoming::Reply {
            outcome: Err(e), ..
        }) = parse_incoming(line.as_bytes())
        else {
            panic!("erreur attendue");
        };
        assert_eq!(e.code, codes::WORKER_ERROR);
        assert_eq!(e.message.chars().count(), 500);
    }

    #[test]
    fn lines_are_read_one_by_one_without_their_line_endings() {
        let mut input = Cursor::new(b"one\r\ntwo\nthree".to_vec());
        assert_eq!(
            read_line(&mut input, 100).expect("lu"),
            Line::Text(b"one".to_vec())
        );
        assert_eq!(
            read_line(&mut input, 100).expect("lu"),
            Line::Text(b"two".to_vec())
        );
        assert_eq!(
            read_line(&mut input, 100).expect("lu"),
            Line::Text(b"three".to_vec())
        );
        assert_eq!(read_line(&mut input, 100).expect("lu"), Line::End);
    }

    #[test]
    fn a_giant_line_is_refused_without_reading_it_all() {
        // Petite mémoire tampon : la ligne arrive en plusieurs morceaux, comme d'un vrai tube.
        let data = vec![b'a'; 10_000];
        let mut input = std::io::BufReader::with_capacity(64, Cursor::new(data));
        assert_eq!(read_line(&mut input, 1000).expect("lu"), Line::TooLong);
    }

    #[test]
    fn a_line_exactly_at_the_limit_is_accepted() {
        let mut data = vec![b'a'; 100];
        data.push(b'\n');
        let mut input = std::io::BufReader::with_capacity(16, Cursor::new(data));
        assert_eq!(
            read_line(&mut input, 100).expect("lu"),
            Line::Text(vec![b'a'; 100])
        );
    }
}
