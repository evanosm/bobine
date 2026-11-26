// En release sous Windows, pas de console noire derrière l'app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // L'app relancée pour tester un encodeur (`--probe-encoder <nom>`) s'arrête là.
    if let Some(code) = editor_app::encoder_probe::run_from_args() {
        std::process::exit(code);
    }
    editor_app::run();
}
