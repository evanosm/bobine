//! Valide des dossiers d'extension : `cargo run --example check -- <dossier>...`.
fn main() {
    let mut failed = false;
    for dir in std::env::args().skip(1) {
        match editor_extensions::Package::from_dir(std::path::Path::new(&dir)) {
            Ok(package) => {
                let m = &package.manifest;
                let theme = m
                    .theme
                    .as_ref()
                    .and_then(|f| package.files.get(f))
                    .map(|bytes| editor_extensions::Theme::parse(bytes));
                match theme {
                    Some(Err(e)) => {
                        failed = true;
                        println!("{dir}: thème refusé : {e}");
                    }
                    _ => println!(
                        "{dir}: ok ({} {}, {} fichiers)",
                        m.id,
                        m.version,
                        package.files.len()
                    ),
                }
            }
            Err(e) => {
                failed = true;
                println!("{dir}: refusé : {e}");
            }
        }
    }
    if failed {
        std::process::exit(1);
    }
}
