//! Protocole des programmes natifs, de bout en bout, avec un vrai processus (lot P4). Ce binaire de
//! test est AUSSI le worker : relancé avec `--bobine-worker 1`, il répond au protocole (voir
//! `worker_main`). Sans réseau, sans fichier hors d'un dossier temporaire.

use editor_extensions::native::{NativeError, WORK_DIR_ENV, WORKER_ARG, codes};
use editor_extensions::resources::{DATA_ENV, RESOURCES_ENV};
use editor_extensions::worker::{LogSink, WorkerProcess};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(WORKER_ARG) {
        worker_main();
        return;
    }
    let tests: [(&str, fn()); 10] = [
        (
            "a_worker_receives_its_resources_and_data_folders",
            a_worker_receives_its_resources_and_data_folders,
        ),
        ("a_worker_answers_a_request", a_worker_answers_a_request),
        (
            "a_worker_receives_a_clean_environment_and_its_work_dir",
            a_worker_receives_a_clean_environment_and_its_work_dir,
        ),
        (
            "progress_reaches_the_caller_before_the_result",
            progress_reaches_the_caller_before_the_result,
        ),
        (
            "a_worker_error_keeps_the_worker_alive",
            a_worker_error_keeps_the_worker_alive,
        ),
        (
            "a_slow_call_times_out_and_kills_the_worker",
            a_slow_call_times_out_and_kills_the_worker,
        ),
        (
            "a_crash_is_an_error_not_a_panic",
            a_crash_is_an_error_not_a_panic,
        ),
        (
            "a_giant_line_kills_the_worker",
            a_giant_line_kills_the_worker,
        ),
        (
            "a_stop_request_ends_a_running_call",
            a_stop_request_ends_a_running_call,
        ),
        (
            "stderr_and_stray_stdout_go_to_the_log",
            stderr_and_stray_stdout_go_to_the_log,
        ),
    ];
    for (name, test) in tests {
        test();
        println!("test {name} ... ok");
    }
    // Les workers sont arrêtés : leurs dossiers de travail peuvent partir.
    let _ = std::fs::remove_dir_all(test_root());
    println!("{} tests ok", tests.len());
}

// --- Le worker de test ---------------------------------------------------------------------------

fn worker_main() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { return };
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = request["id"].clone();
        let params = &request["params"];
        let reply = match request["method"].as_str().unwrap_or("") {
            "ping" => json!({ "id": id, "result": "pong" }),
            "echo" => json!({ "id": id, "result": params }),
            "env" => {
                let vars: Vec<String> = std::env::vars().map(|(k, _)| k).collect();
                let cwd = std::env::current_dir().map(|d| d.display().to_string());
                json!({ "id": id, "result": {
                    "vars": vars,
                    "work_dir": std::env::var(WORK_DIR_ENV).ok(),
                    "resources": std::env::var(RESOURCES_ENV).ok(),
                    "data": std::env::var(DATA_ENV).ok(),
                    "cwd": cwd.ok(),
                }})
            }
            "progress" => {
                for value in [0.25, 0.5, 0.75] {
                    let _ = writeln!(
                        out,
                        "{}",
                        json!({ "progress": { "id": id, "value": value } })
                    );
                }
                json!({ "id": id, "result": "done" })
            }
            "fail" => json!({ "id": id, "error": { "code": "bad_params", "message": "nope" } }),
            "sleep" => {
                std::thread::sleep(Duration::from_millis(params["ms"].as_u64().unwrap_or(0)));
                json!({ "id": id, "result": "awake" })
            }
            "crash" => std::process::exit(3),
            "giant" => {
                let _ = out.write_all(&vec![b'x'; 9 * 1024 * 1024]);
                let _ = out.write_all(b"\n");
                let _ = out.flush();
                continue;
            }
            "chatty" => {
                eprintln!("bonjour du worker");
                let _ = writeln!(out, "pas du JSON");
                json!({ "id": id, "result": true })
            }
            _ => json!({ "id": id, "error": { "code": "unknown_method", "message": "?" } }),
        };
        let _ = writeln!(out, "{reply}");
        let _ = out.flush();
    }
}

// --- Aides --------------------------------------------------------------------------------------

fn test_root() -> PathBuf {
    std::env::temp_dir().join(format!("bobine-native-test-{}", std::process::id()))
}

/// Dossier de travail propre à un test, sous le dossier temporaire du système.
fn work_dir(name: &str) -> PathBuf {
    let dir = test_root().join(name);
    std::fs::create_dir_all(&dir).expect("dossier de travail");
    dir
}

fn quiet() -> LogSink {
    Arc::new(|_: &str| {})
}

fn spawn(name: &str, log: LogSink) -> WorkerProcess {
    let exe = std::env::current_exe().expect("binaire du test");
    let dir = work_dir(name);
    let (resources, data) = (dir.join("resources"), dir.join("data"));
    let dirs = [
        (RESOURCES_ENV, resources.as_path()),
        (DATA_ENV, data.as_path()),
    ];
    WorkerProcess::spawn(&exe, &dir, &dirs, log).expect("worker lancé")
}

fn call(
    worker: &mut WorkerProcess,
    method: &str,
    params: Value,
    timeout: Duration,
) -> Result<Value, NativeError> {
    worker.call(
        method,
        &params,
        timeout,
        &AtomicBool::new(false),
        &mut |_| {},
    )
}

const LONG: Duration = Duration::from_secs(20);

// --- Tests ---------------------------------------------------------------------------------------

fn a_worker_answers_a_request() {
    let mut worker = spawn("ping", quiet());
    assert_eq!(
        call(&mut worker, "ping", Value::Null, LONG),
        Ok(json!("pong"))
    );
    // Le même worker sert l'appel suivant (gardé vivant).
    assert_eq!(
        call(&mut worker, "echo", json!({ "a": [1, 2] }), LONG),
        Ok(json!({ "a": [1, 2] }))
    );
    assert!(worker.is_running());
}

fn a_worker_receives_a_clean_environment_and_its_work_dir() {
    let mut worker = spawn("env", quiet());
    let result = call(&mut worker, "env", Value::Null, LONG).expect("réponse");
    let vars: Vec<&str> = result["vars"]
        .as_array()
        .expect("liste")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(vars.contains(&WORK_DIR_ENV));
    assert!(
        !vars.contains(&"HOME") && !vars.contains(&"PATH"),
        "environnement non vidé : {vars:?}"
    );
    let expected = work_dir("env");
    assert_eq!(
        result["work_dir"].as_str().map(PathBuf::from),
        Some(expected.clone())
    );
    let cwd = PathBuf::from(result["cwd"].as_str().expect("dossier courant"));
    assert_eq!(cwd.canonicalize().ok(), expected.canonicalize().ok());
}

fn a_worker_receives_its_resources_and_data_folders() {
    let mut worker = spawn("dirs", quiet());
    let result = call(&mut worker, "env", Value::Null, LONG).expect("réponse");
    let dir = work_dir("dirs");
    assert_eq!(
        result["resources"].as_str().map(PathBuf::from),
        Some(dir.join("resources"))
    );
    assert_eq!(
        result["data"].as_str().map(PathBuf::from),
        Some(dir.join("data"))
    );
}

fn progress_reaches_the_caller_before_the_result() {
    let mut worker = spawn("progress", quiet());
    let mut seen = Vec::new();
    let result = worker.call(
        "progress",
        &Value::Null,
        LONG,
        &AtomicBool::new(false),
        &mut |v| seen.push(v),
    );
    assert_eq!(result, Ok(json!("done")));
    assert_eq!(seen, vec![0.25, 0.5, 0.75]);
}

fn a_worker_error_keeps_the_worker_alive() {
    let mut worker = spawn("fail", quiet());
    assert_eq!(
        call(&mut worker, "fail", Value::Null, LONG),
        Err(NativeError::new("bad_params", "nope"))
    );
    assert!(worker.is_running());
    assert_eq!(
        call(&mut worker, "ping", Value::Null, LONG),
        Ok(json!("pong"))
    );
}

fn a_slow_call_times_out_and_kills_the_worker() {
    let mut worker = spawn("timeout", quiet());
    let started = Instant::now();
    let error = call(
        &mut worker,
        "sleep",
        json!({ "ms": 5000 }),
        Duration::from_millis(300),
    )
    .expect_err("délai");
    assert_eq!(error.code, codes::TIMEOUT);
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(!worker.is_running());
}

fn a_crash_is_an_error_not_a_panic() {
    let mut worker = spawn("crash", quiet());
    let error = call(&mut worker, "crash", Value::Null, LONG).expect_err("plantage");
    assert_eq!(error.code, codes::WORKER_CRASHED);
    assert!(!worker.is_running());
    // Un worker neuf repart (ce que fait l'app au prochain appel).
    let mut again = spawn("crash", quiet());
    assert_eq!(
        call(&mut again, "ping", Value::Null, LONG),
        Ok(json!("pong"))
    );
}

fn a_giant_line_kills_the_worker() {
    let mut worker = spawn("giant", quiet());
    let error = call(&mut worker, "giant", Value::Null, LONG).expect_err("ligne trop longue");
    assert_eq!(error.code, codes::WORKER_CRASHED);
    assert!(!worker.is_running());
}

fn a_stop_request_ends_a_running_call() {
    let mut worker = spawn("stop", quiet());
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    let started = Instant::now();
    let error = worker
        .call("sleep", &json!({ "ms": 10_000 }), LONG, &stop, &mut |_| {})
        .expect_err("arrêté");
    assert_eq!(error.code, codes::STOPPED);
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(!worker.is_running());
}

fn stderr_and_stray_stdout_go_to_the_log() {
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = lines.clone();
    let log: LogSink = Arc::new(move |line: &str| {
        sink.lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(line.to_owned());
    });
    let mut worker = spawn("chatty", log);
    assert_eq!(
        call(&mut worker, "chatty", Value::Null, LONG),
        Ok(json!(true))
    );
    // stderr est lu par un autre thread : on lui laisse un instant.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let got = lines.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let stderr = got.iter().any(|l| l.contains("bonjour du worker"));
        let stdout = got.iter().any(|l| l.contains("pas du JSON"));
        if stderr && stdout {
            break;
        }
        assert!(Instant::now() < deadline, "journal incomplet : {got:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
