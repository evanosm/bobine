//! Processus d'un programme natif de plugin (lot P4) : le lancer avec un environnement vidé, lui
//! envoyer une requête, attendre sa réponse avec un délai, le tuer s'il bloque, plante ou déborde.
//! Rien ici ne décide QUI peut lancer quoi : l'app vérifie avant (plugin activé, signature,
//! permission `native:worker` accordée) et garde les workers vivants (`crates/app/src/native_worker.rs`).
//!
//! Un plantage du worker ne touche pas l'app : c'est un autre processus, ses sorties sont lues dans
//! des threads à part, chaque ligne est plafonnée (`native::MAX_LINE_BYTES`).

use crate::native::{
    Incoming, Line, MAX_LINE_BYTES, NativeError, PROTOCOL_VERSION, WORK_DIR_ENV, WORKER_ARG, codes,
    encode_request, parse_incoming, read_line,
};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// Plafond d'une ligne de stderr gardée pour le journal (le reste de la ligne est sauté).
const MAX_LOG_LINE: usize = 4 * 1024;
/// Au plus tant de lignes de stderr par seconde vont au journal : un worker bavard ne le noie pas.
const MAX_LOG_LINES_PER_SECOND: u32 = 50;
/// Pas d'attente d'une réponse : le drapeau d'arrêt est relu à ce rythme.
const POLL: Duration = Duration::from_millis(100);

/// Ce que le worker écrit hors protocole (stderr, lignes de stdout ignorées), pour le journal.
/// `Arc<dyn Fn>` : une fonction partagée entre threads, fournie par l'app (`tracing`).
pub type LogSink = Arc<dyn Fn(&str) + Send + Sync>;

/// Un worker lancé. Le processus est tué quand cette valeur disparaît (`Drop`).
pub struct WorkerProcess {
    child: Child,
    stdin: ChildStdin,
    /// Lignes de stdout, lues par un thread à part.
    lines: Receiver<Line>,
    next_id: u64,
    log: LogSink,
}

impl WorkerProcess {
    /// Lance `program --bobine-worker 1` dans `work_dir`, environnement vidé sauf `BOBINE_WORK_DIR`,
    /// les dossiers donnés par l'app dans `dirs` (`BOBINE_RESOURCES_DIR`, `BOBINE_DATA_DIR`)
    /// (et `SystemRoot` sous Windows, sans lequel beaucoup de programmes ne démarrent pas).
    pub fn spawn(
        program: &Path,
        work_dir: &Path,
        dirs: &[(&str, &Path)],
        log: LogSink,
    ) -> Result<WorkerProcess, NativeError> {
        ensure_executable(program)?;
        let mut command = Command::new(program);
        command
            .arg(WORKER_ARG)
            .arg(PROTOCOL_VERSION)
            .current_dir(work_dir)
            .env_clear()
            .env(WORK_DIR_ENV, work_dir)
            .envs(dirs.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            if let Some(root) = std::env::var_os("SystemRoot") {
                command.env("SystemRoot", root);
            }
            // CREATE_NO_WINDOW : pas de fenêtre de console qui clignote.
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|e| NativeError::new(codes::SPAWN_FAILED, e.to_string()))?;
        // `take` sort les tubes du `Child` : chacun part dans son thread (ou reste ici pour stdin).
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(NativeError::new(codes::SPAWN_FAILED, "no pipes"));
        };

        let (sender, lines) = channel();
        std::thread::Builder::new()
            .name("native-worker-stdout".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    let line = read_line(&mut reader, MAX_LINE_BYTES).unwrap_or(Line::End);
                    let last = !matches!(line, Line::Text(_));
                    // L'hôte a pu abandonner le worker (tué) : plus personne n'écoute, on s'arrête.
                    if sender.send(line).is_err() || last {
                        break;
                    }
                }
            })
            .map_err(|e| NativeError::new(codes::SPAWN_FAILED, e.to_string()))?;

        let stderr_log = log.clone();
        std::thread::Builder::new()
            .name("native-worker-stderr".into())
            .spawn(move || forward_stderr(BufReader::new(stderr), &stderr_log))
            .map_err(|e| NativeError::new(codes::SPAWN_FAILED, e.to_string()))?;

        Ok(WorkerProcess {
            child,
            stdin,
            lines,
            next_id: 1,
            log,
        })
    }

    /// Le processus tourne-t-il encore ?
    pub fn is_running(&mut self) -> bool {
        // `try_wait` ne bloque pas : `Ok(None)` = pas encore terminé.
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Envoie une requête et attend sa réponse au plus `timeout`. `on_progress` reçoit les
    /// avancements (0 à 1). Délai dépassé, `stop` levé, plantage ou ligne trop longue : le worker
    /// est TUÉ et l'erreur le dit (`timeout`, `stopped`, `worker_crashed`) ; l'appelant le relance
    /// au prochain appel. Une erreur renvoyée par le worker lui-même le laisse vivant.
    pub fn call(
        &mut self,
        method: &str,
        params: &Value,
        timeout: Duration,
        stop: &AtomicBool,
        on_progress: &mut dyn FnMut(f64),
    ) -> Result<Value, NativeError> {
        let id = self.next_id;
        self.next_id += 1;
        let request = encode_request(id, method, params);
        if let Err(e) = self
            .stdin
            .write_all(request.as_bytes())
            .and_then(|()| self.stdin.flush())
        {
            let status = self.kill();
            return Err(NativeError::new(
                codes::WORKER_CRASHED,
                format!("cannot write to the worker ({e}), {status}"),
            ));
        }
        let deadline = Instant::now() + timeout;
        loop {
            if stop.load(Ordering::SeqCst) {
                self.kill();
                return Err(NativeError::new(codes::STOPPED, "the plugin was stopped"));
            }
            let now = Instant::now();
            if now >= deadline {
                self.kill();
                return Err(NativeError::new(
                    codes::TIMEOUT,
                    format!("no answer after {} s", timeout.as_secs()),
                ));
            }
            match self.lines.recv_timeout(POLL.min(deadline - now)) {
                Ok(Line::Text(bytes)) => match parse_incoming(&bytes) {
                    Some(Incoming::Reply { id: reply, outcome }) if reply == id => return outcome,
                    Some(Incoming::Progress { id: of, value }) if of == id => on_progress(value),
                    // Message d'une autre requête : impossible ici (une seule à la fois), ignoré.
                    Some(_) => {}
                    None => (self.log)(&format!(
                        "stdout (hors protocole) : {}",
                        shorten(&String::from_utf8_lossy(&bytes))
                    )),
                },
                Ok(Line::TooLong) => {
                    let status = self.kill();
                    return Err(NativeError::new(
                        codes::WORKER_CRASHED,
                        format!("a line longer than {MAX_LINE_BYTES} bytes, {status}"),
                    ));
                }
                Ok(Line::End) | Err(RecvTimeoutError::Disconnected) => {
                    let status = self.kill();
                    return Err(NativeError::new(
                        codes::WORKER_CRASHED,
                        format!("the worker stopped, {status}"),
                    ));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Tue le processus (sans effet s'il est déjà terminé) et dit comment il s'est terminé.
    pub fn kill(&mut self) -> String {
        let _ = self.child.kill();
        // `wait` récupère le statut et libère le processus (pas de zombie sous Unix).
        match self.child.wait() {
            Ok(status) => status.to_string(),
            Err(e) => e.to_string(),
        }
    }
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Un fichier installé depuis une archive perd son droit d'exécution : on le rend exécutable.
#[cfg(unix)]
fn ensure_executable(program: &Path) -> Result<(), NativeError> {
    // `PermissionsExt` donne accès au mode Unix (rwx) des permissions d'un fichier.
    use std::os::unix::fs::PermissionsExt;
    let meta = std::fs::metadata(program)
        .map_err(|e| NativeError::new(codes::SPAWN_FAILED, e.to_string()))?;
    if !meta.is_file() {
        return Err(NativeError::new(codes::SPAWN_FAILED, "not a regular file"));
    }
    let mut permissions = meta.permissions();
    if permissions.mode() & 0o100 == 0 {
        permissions.set_mode(permissions.mode() | 0o755);
        std::fs::set_permissions(program, permissions)
            .map_err(|e| NativeError::new(codes::SPAWN_FAILED, e.to_string()))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn ensure_executable(program: &Path) -> Result<(), NativeError> {
    if program.is_file() {
        Ok(())
    } else {
        Err(NativeError::new(codes::SPAWN_FAILED, "not a regular file"))
    }
}

/// Recopie stderr dans le journal, ligne par ligne, coupée et limitée en débit.
fn forward_stderr(mut reader: impl BufRead, log: &LogSink) {
    let mut window = Instant::now();
    let mut count = 0u32;
    loop {
        let text = match read_line(&mut reader, MAX_LOG_LINE) {
            Ok(Line::Text(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
            Ok(Line::TooLong) => {
                if skip_rest_of_line(&mut reader).is_err() {
                    return;
                }
                "(ligne trop longue, coupée)".to_owned()
            }
            Ok(Line::End) | Err(_) => return,
        };
        if window.elapsed() >= Duration::from_secs(1) {
            window = Instant::now();
            count = 0;
        }
        count += 1;
        if count <= MAX_LOG_LINES_PER_SECOND {
            log(&format!("stderr : {}", shorten(&text)));
        }
    }
}

fn skip_rest_of_line(reader: &mut impl BufRead) -> std::io::Result<()> {
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(());
        }
        match chunk.iter().position(|&b| b == b'\n') {
            Some(i) => {
                reader.consume(i + 1);
                return Ok(());
            }
            None => {
                let n = chunk.len();
                reader.consume(n);
            }
        }
    }
}

/// Texte pour le journal : sans caractères de contrôle, 300 caractères au plus.
fn shorten(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(300).collect()
}
