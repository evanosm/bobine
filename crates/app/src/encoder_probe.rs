//! Test des encodeurs dans un processus enfant. Ouvrir un encodeur appelle un pilote ou une
//! bibliothèque native (NVENC, AMF, Quick Sync, Kvazaar…) qui peut faire planter le processus :
//! en 0.3.1, le test de Kvazaar fermait l'app sous Windows dès l'ouverture de l'export. L'app
//! se relance donc elle-même avec `--probe-encoder <nom>` pour chaque encodeur ; un enfant qui
//! plante, échoue ou dépasse le délai rend l'encodeur indisponible, et l'app reste debout.

use editor_media::EncoderInfo;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const ARG: &str = "--probe-encoder";
/// Un pilote bloqué ne doit pas geler l'écran d'export.
const TIMEOUT: Duration = Duration::from_secs(15);

/// Appelé par `main` avant tout : si l'app a été lancée pour tester un encodeur, le teste et
/// renvoie le code de sortie (0 = utilisable). `None` = lancement normal de l'app.
pub fn run_from_args() -> Option<i32> {
    exit_code(std::env::args().skip(1))
}

fn exit_code(mut args: impl Iterator<Item = String>) -> Option<i32> {
    if args.next().as_deref() != Some(ARG) {
        return None;
    }
    let ok = args
        .next()
        .is_some_and(|name| editor_media::probe_encoder(&name));
    Some(if ok { 0 } else { 1 })
}

/// Fait passer les tests d'encodeurs de l'app par un processus enfant.
pub fn install() {
    editor_media::set_encoder_probe(probe_in_child);
}

fn probe_in_child(info: &EncoderInfo) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut command = Command::new(exe);
    command
        .arg(ARG)
        .arg(&info.name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        // Trait d'extension de Windows : drapeaux de création du processus.
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW : pas de console qui clignote pendant le test.
        command.creation_flags(0x0800_0000);
    }
    // Le binaire peut être en train d'être remplacé (mise à jour installée pendant que l'app
    // tourne, recompilation en dev) : un lancement raté n'est pas un encodeur absent. Sans ces
    // essais, tous les encodeurs passaient « indisponibles » pour toute la session (2026-12-03).
    let mut child = None;
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(300));
        }
        if let Ok(spawned) = command.spawn() {
            child = Some(spawned);
            break;
        }
    }
    let Some(mut child) = child else {
        return false;
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if started.elapsed() < TIMEOUT => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::exit_code;

    fn args(list: &[&str]) -> impl Iterator<Item = String> {
        list.iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn a_normal_launch_does_not_probe_an_encoder() {
        assert_eq!(exit_code(args(&[])), None);
        assert_eq!(exit_code(args(&["projet.bobine"])), None);
    }

    #[test]
    fn a_probe_launch_without_a_known_encoder_exits_with_failure() {
        assert_eq!(exit_code(args(&["--probe-encoder"])), Some(1));
        assert_eq!(
            exit_code(args(&["--probe-encoder", "encodeur-inconnu"])),
            Some(1)
        );
    }
}
