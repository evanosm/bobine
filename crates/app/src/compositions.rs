//! Compositions HyperFrames (0.9, lot 2) : rendu en cache, comme un proxy.
//!
//! Chaque couple (page, réglages du clip) a SON fichier rendu (ProRes 4444, alpha), nommé par
//! une empreinte de la page (chemin, taille, date) et des valeurs : changer un réglage ou la page
//! donne un autre fichier. Lecteur et export lisent le même fichier (`GraphicLayers`) : l'aperçu
//! est l'export. Tant qu'il manque, le lecteur le demande en arrière-plan et montre l'aperçu en
//! direct (`hf_live`) ; l'export l'attend.

use editor_core::composition::CompositionValues;
use editor_core::ids::ClipId;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};

use crate::timeline::Timeline;

static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Dossier des rendus, posé une fois au lancement (`<cache de l'app>/compositions`).
pub fn set_cache_dir(dir: PathBuf) {
    let _ = CACHE_DIR.set(dir);
}

/// Fichier rendu d'une page avec ces valeurs (qu'il existe ou non) ; `None` sans dossier de cache.
pub fn cache_file(page: &Path, values: Option<&CompositionValues>) -> Option<PathBuf> {
    let dir = CACHE_DIR.get()?;
    Some(dir.join(format!("{:016x}.mov", key(page, values))))
}

/// Export : rend (ou attend) chaque composition de la séquence avant la première image, en
/// parallèle dans la limite de `MAX_RENDERS`. `progress` reçoit l'avancement (0 à 1) toutes les
/// 200 ms. Une composition non rendue fait échouer l'export plutôt que de disparaître de la
/// vidéo. Un export arrêté n'arrête pas les rendus : ils finissent de remplir le cache.
pub fn ensure_all(
    timeline: &Timeline,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    let mut outs: Vec<PathBuf> = Vec::new();
    let clips = timeline.sequence.tracks.iter().flat_map(|t| t.clips.iter());
    for clip in clips {
        let Some(source) = clip.media().and_then(|m| timeline.source(m)) else {
            continue;
        };
        if !source.composition {
            continue;
        }
        let values = clip.props.composition_values.as_deref();
        let out = cache_file(&source.path, values).ok_or("composition_render_failed")?;
        if outs.contains(&out) || out.is_file() {
            continue;
        }
        if job(&out) == Some(Job::Failed) {
            return Err("composition_render_failed".into());
        }
        request(&source.path, values, &out);
        outs.push(out);
    }
    loop {
        let states: Vec<Option<Job>> = outs.iter().map(|out| job(out)).collect();
        if states.contains(&Some(Job::Failed)) {
            return Err("composition_render_failed".into());
        }
        let running: Vec<f32> = states
            .iter()
            .map(|s| match s {
                Some(Job::Waiting) => 0.0,
                Some(Job::Running { progress }) => *progress,
                _ => 1.0,
            })
            .collect();
        if states.iter().all(Option::is_none) {
            return Ok(());
        }
        if cancelled() {
            return Err("cancelled".into());
        }
        progress(running.iter().sum::<f32>() / running.len().max(1) as f32);
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Image d'une composition montrée à `source_time` (temps du média). Même tolérance que les
/// vidéos (`video_pool::FRAME_TOLERANCE`, 1 ms) ; lecteur, aperçu en direct et export la partagent.
pub fn frame_at(source_time: editor_core::Flicks, fps: editor_core::Rational) -> i64 {
    let tolerance = editor_core::time::FLICKS_PER_SECOND / 1000;
    editor_core::Flicks(source_time.0 + tolerance).to_frame_floor(fps)
}

/// Valeurs du clip `clip` de la séquence de `timeline`.
pub fn clip_values<'a>(timeline: &'a Timeline, clip: &ClipId) -> Option<&'a CompositionValues> {
    timeline
        .sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| &c.id == clip)?
        .props
        .composition_values
        .as_deref()
}

/// État des rendus demandés pendant la session, par fichier du cache.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Job {
    /// En file : `MAX_RENDERS` rendus tournent déjà.
    Waiting,
    /// Avancement lu dans la sortie de HyperFrames (0 à 1).
    Running { progress: f32 },
    /// Échoué : pas de nouvel essai avant le prochain lancement (sinon le lecteur relancerait
    /// Chromium en boucle sur une page cassée).
    Failed,
}

/// Rendus HyperFrames en même temps, au plus. Chacun ouvre déjà plusieurs Chromium
/// (`--workers auto`) ; mesuré le 2026-12-09 sur un M1 8 cœurs (bandes du banc WeSur) : deux
/// bandes légères, 49 s à la suite comme en parallèle ; `leaks` (34 s) et `overlay` (168 s),
/// 139 s en parallèle. Deux à la fois ne coûtent rien et gagnent sur les bandes lourdes.
const MAX_RENDERS: usize = 2;

static JOBS: Mutex<Option<HashMap<PathBuf, Job>>> = Mutex::new(None);
/// Rendus lancés (au plus `MAX_RENDERS`) ; `FREED` réveille un rendu en file.
static RUNNING: Mutex<usize> = Mutex::new(0);
static FREED: Condvar = Condvar::new();

/// Avancement des rendus de la session, pour l'UI (pastille du lecteur).
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct CompositionRenders {
    /// Rendus pas encore finis (en file compris) ; 0 = rien en cours.
    pub pending: u32,
    /// Avancement moyen de ces rendus, de 0 à 1.
    pub progress: f32,
}

type Listener = Box<dyn Fn(CompositionRenders) + Send + Sync>;
static LISTENER: OnceLock<Listener> = OnceLock::new();

/// Posé une fois au lancement : reçoit l'avancement à chaque changement.
pub fn set_listener(listener: Listener) {
    let _ = LISTENER.set(listener);
}

fn job(out: &Path) -> Option<Job> {
    lock_jobs().as_ref()?.get(out).copied()
}

fn set_job(out: &Path, state: Option<Job>) {
    let summary = {
        let mut jobs = lock_jobs();
        let jobs = jobs.get_or_insert_with(HashMap::new);
        match state {
            Some(state) => jobs.insert(out.to_owned(), state),
            None => jobs.remove(out),
        };
        summary(jobs)
    };
    if let Some(listener) = LISTENER.get() {
        listener(summary);
    }
}

fn summary(jobs: &HashMap<PathBuf, Job>) -> CompositionRenders {
    let open: Vec<f32> = jobs
        .values()
        .filter_map(|j| match j {
            Job::Waiting => Some(0.0),
            Job::Running { progress } => Some(*progress),
            Job::Failed => None,
        })
        .collect();
    CompositionRenders {
        pending: open.len() as u32,
        progress: open.iter().sum::<f32>() / open.len().max(1) as f32,
    }
}

fn lock_jobs() -> std::sync::MutexGuard<'static, Option<HashMap<PathBuf, Job>>> {
    // Un fil qui a paniqué en tenant le verrou ne laisse qu'une table : on la reprend.
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lance le rendu de `out` sur un fil à part, une seule fois ; il attend sa place si
/// `MAX_RENDERS` rendus tournent déjà.
pub fn request(page: &Path, values: Option<&CompositionValues>, out: &Path) {
    // Vu et réservé sous le même verrou : deux demandes du même fichier n'en lancent qu'une.
    {
        let mut jobs = lock_jobs();
        let jobs = jobs.get_or_insert_with(HashMap::new);
        if jobs.contains_key(out) {
            return;
        }
        jobs.insert(out.to_owned(), Job::Waiting);
    }
    set_job(out, Some(Job::Waiting));
    let (page, values, out) = (page.to_owned(), values.cloned(), out.to_owned());
    std::thread::spawn(move || {
        take_slot();
        set_job(&out, Some(Job::Running { progress: 0.0 }));
        let done = render(&page, values.as_ref(), &out);
        free_slot();
        finish(&out, done);
    });
}

/// Export : rend `out` s'il manque et attend la fin (celle d'un rendu déjà lancé comprise).
/// Faux si le rendu a échoué.
pub fn ensure(page: &Path, values: Option<&CompositionValues>, out: &Path) -> bool {
    if out.is_file() && job(out).is_none() {
        return true;
    }
    request(page, values, out);
    loop {
        match job(out) {
            Some(Job::Failed) => return false,
            None => return out.is_file(),
            Some(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
}

fn take_slot() {
    let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    while *running >= MAX_RENDERS {
        running = FREED.wait(running).unwrap_or_else(|e| e.into_inner());
    }
    *running += 1;
}

fn free_slot() {
    let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    *running = running.saturating_sub(1);
    FREED.notify_one();
}

fn finish(out: &Path, done: Result<(), String>) {
    match done {
        Ok(()) => {
            set_job(out, None);
            // Le lecteur passe de l'aperçu en direct au rendu sans attendre la prochaine image.
            crate::hf_live::wake();
        }
        Err(e) => {
            tracing::warn!(error = %e, "rendu de composition échoué");
            set_job(out, Some(Job::Failed));
        }
    }
}

/// Programme de rendu HyperFrames (`hyperframes render`). shortcut: lu dans
/// `BOBINE_HF_RENDER` (dev : `scripts/hf-render.sh`) ; le programme compilé livré avec l'app
/// et son Chromium téléchargé au premier rendu viennent au lot 2f.
fn renderer() -> Option<PathBuf> {
    std::env::var_os("BOBINE_HF_RENDER").map(PathBuf::from)
}

/// Les compositions sont-elles utilisables ici (programme de rendu présent) ?
pub fn available() -> bool {
    renderer().is_some()
}

/// Rend la page en ProRes 4444 (alpha) à 30 i/s, la cadence de `probe_composition`. Écrit
/// d'abord à côté puis renomme : le lecteur n'ouvre jamais un fichier à moitié écrit.
fn render(page: &Path, values: Option<&CompositionValues>, out: &Path) -> Result<(), String> {
    let program = renderer().ok_or("programme de rendu HyperFrames absent")?;
    let dir = page.parent().ok_or("page sans dossier")?;
    let name = page.file_name().ok_or("page sans nom")?;
    std::fs::create_dir_all(out.parent().ok_or("cache sans dossier")?)
        .map_err(|e| e.to_string())?;
    let part = out.with_extension("part.mov");
    let values = values.map_or("{}".to_owned(), |v| {
        serde_json::to_string(v).unwrap_or_else(|_| "{}".into())
    });
    // Sans `--quiet` et hors d'un terminal, HyperFrames écrit son avancement en lignes
    // `@hf-progress {"pct":42,…}` sur sa sortie standard.
    // Le rendu cède le processeur à l'aperçu en direct (`hf_live`) : il passe après, sans s'arrêter.
    let mut command = if cfg!(unix) {
        let mut nice = std::process::Command::new("nice");
        nice.args(["-n", "10"]).arg(program);
        nice
    } else {
        std::process::Command::new(program)
    };
    let mut child = command
        .arg("render")
        .arg(dir)
        .arg("--composition")
        .arg(name)
        .args(["--format", "mov", "--fps", "30"])
        // Une page reçue est hostile : rien hors de son dossier, Chromium dans son bac à sable.
        .arg("--refuse-outside-files")
        .env("HYPERFRAMES_CHROME_SANDBOX", "1")
        .args(["--variables", &values])
        .arg("--output")
        .arg(&part)
        // Aucune mesure envoyée par HyperFrames, pas de recherche de mise à jour.
        .env("HYPERFRAMES_NO_TELEMETRY", "1")
        .env("DO_NOT_TRACK", "1")
        .env("HYPERFRAMES_NO_UPDATE_CHECK", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    // Erreurs lues sur un fil à part : un tube plein bloquerait le rendu.
    let stderr = child.stderr.take().map(|err| {
        std::thread::spawn(move || {
            use std::io::BufRead;
            let mut tail: Vec<String> = Vec::new();
            for line in std::io::BufReader::new(err).lines().map_while(Result::ok) {
                tail.push(line);
                if tail.len() > 5 {
                    tail.remove(0);
                }
            }
            tail.join(" | ")
        })
    });
    if let Some(stdout) = child.stdout.take() {
        use std::io::BufRead;
        let mut shown = 0u32;
        for line in std::io::BufReader::new(stdout)
            .lines()
            .map_while(Result::ok)
        {
            let Some(pct) = progress_pct(&line) else {
                continue;
            };
            if pct != shown {
                shown = pct;
                set_job(
                    out,
                    Some(Job::Running {
                        progress: pct as f32 / 100.0,
                    }),
                );
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let tail = stderr.and_then(|t| t.join().ok()).unwrap_or_default();
    if !status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(format!("{status} : {tail}"));
    }
    std::fs::rename(&part, out).map_err(|e| e.to_string())
}

/// Pourcentage d'une ligne `@hf-progress {"pct":42,…}` de HyperFrames, borné à 0..=100.
fn progress_pct(line: &str) -> Option<u32> {
    let json = line.strip_prefix("@hf-progress ")?;
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    Some(value.get("pct")?.as_f64()?.clamp(0.0, 100.0).round() as u32)
}

/// Empreinte stable (FNV-1a 64) : chemin, taille et date de la page, valeurs en JSON (clés
/// triées, `BTreeMap`). La date suffit : une page réécrite change de date.
fn key(page: &Path, values: Option<&CompositionValues>) -> u64 {
    let meta = std::fs::metadata(page).ok();
    let modified = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let mut text = format!(
        "{}\n{}\n{modified}\n",
        page.display(),
        meta.map_or(0, |m| m.len())
    );
    if let Some(values) = values {
        text.push_str(&serde_json::to_string(values).unwrap_or_default());
    }
    fnv64(&text)
}

/// FNV-1a 64 bits : empreinte stable d'un texte (noms du cache, jetons de l'aperçu).
pub(crate) fn fnv64(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::composition::CompositionValue;

    #[test]
    fn another_value_or_page_gives_another_render() {
        let page = Path::new("/n'existe/pas/page.html");
        let mut values = CompositionValues::new();
        values.insert("title".into(), CompositionValue::Text("A".into()));
        let a = key(page, Some(&values));
        assert_eq!(a, key(page, Some(&values)));
        values.insert("title".into(), CompositionValue::Text("B".into()));
        assert_ne!(a, key(page, Some(&values)));
        assert_ne!(a, key(Path::new("/autre.html"), None));
    }

    #[test]
    fn only_hyperframes_progress_lines_give_a_percentage() {
        let line = r#"@hf-progress {"stage":"capture","pct":42}"#;
        assert_eq!(progress_pct(line), Some(42));
        assert_eq!(progress_pct(r#"@hf-progress {"pct":130}"#), Some(100));
        assert_eq!(progress_pct("  ████░░  42%  capture"), None);
        assert_eq!(progress_pct("@hf-progress pas du json"), None);
    }
}
