// En release sous Windows, pas de console noire derrière l'app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // L'app relancée pour tester un encodeur (`--probe-encoder <nom>`) s'arrête là.
    if let Some(code) = bobine::encoder_probe::run_from_args() {
        std::process::exit(code);
    }
    // Relancée pour analyser les visages d'un média (`--detect-faces`, `faces.rs`) : idem.
    if let Some(code) = bobine::faces::run_from_args() {
        std::process::exit(code);
    }
    // Relancée pour suivre une zone (`--track-region`, `tracking.rs`) : idem.
    if let Some(code) = bobine::tracking::run_from_args() {
        std::process::exit(code);
    }
    bobine::run();
}
