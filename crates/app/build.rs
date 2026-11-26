fn main() {
    // Sous Windows, Tauri a besoin du manifeste « Common Controls v6 ». tauri-build l'embarque
    // seulement dans le binaire de l'app : les binaires de test plantent alors au lancement
    // (STATUS_ENTRYPOINT_NOT_FOUND). On désactive celui de tauri-build et on embarque le même
    // manifeste pour TOUTES les cibles (app et tests).
    let mut attributes = tauri_build::Attributes::new();
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        attributes = attributes
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' \
             name='Microsoft.Windows.Common-Controls' version='6.0.0.0' \
             processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        copy_ffmpeg_dlls();
    }
    // macOS : les dylib FFmpeg sont livrées dans `Contents/Frameworks` du bundle (M7) ; le
    // binaire de l'app doit savoir les y chercher (`@rpath`).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks");
        link_clang_runtime();
    }
    // Linux : les .so FFmpeg sont livrées dans le dossier des ressources (`/usr/lib/Bobine`, ou
    // `usr/lib/Bobine` de l'AppImage), à côté de `usr/bin/bobine`. DT_RPATH (et non RUNPATH,
    // d'où `--disable-new-dtags`) vaut aussi pour les dépendances entre bibliothèques
    // (libavformat → libavcodec).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-bins=-Wl,--disable-new-dtags,-rpath,$ORIGIN/../lib/Bobine");
    }
    // Police de l'interface servie aux panneaux de plugin (`extension_protocol.rs`) : absente d'un
    // build depuis le dépôt public (licence de Satoshi), le panneau retombe alors sur le système.
    println!("cargo::rustc-check-cfg=cfg(ui_font)");
    println!("cargo:rerun-if-changed=../../ui/src/assets/fonts/Satoshi-Variable.woff2");
    if std::path::Path::new("../../ui/src/assets/fonts/Satoshi-Variable.woff2").is_file() {
        println!("cargo:rustc-cfg=ui_font");
    }
    if let Err(e) = tauri_build::try_build(attributes) {
        panic!("tauri-build : {e:#}");
    }
}

/// Copie les DLL FFmpeg (liaison dynamique, LGPL) à côté de l'exécutable, pour que l'app
/// et les tests se lancent sans dépendre du PATH. L'installeur les embarque de la même façon
/// (`tauri.windows.conf.json`, ressources copiées à côté de l'exécutable).
/// macOS : whisper (ggml Metal) teste la version du système avec `@available`, qui appelle
/// `__isPlatformVersionAtLeast` de compiler-rt. rustc lie sans les bibliothèques par défaut de
/// clang : la release (cible macOS 12, `minimumSystemVersion`) échouait à l'édition de liens.
fn link_clang_runtime() {
    let output = std::process::Command::new("xcrun")
        .args(["clang", "-print-file-name=libclang_rt.osx.a"])
        .output();
    let Ok(output) = output else { return };
    let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    // Sans chemin absolu, clang n'a pas trouvé la bibliothèque : on laisse l'édition de liens dire pourquoi.
    if std::path::Path::new(&path).is_absolute() {
        println!("cargo:rustc-link-arg={path}");
    }
}

fn copy_ffmpeg_dlls() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    let Ok(ffmpeg_dir) = std::env::var("FFMPEG_DIR") else {
        println!("cargo:warning=FFMPEG_DIR absent : DLL FFmpeg non copiées (lancer `just setup`)");
        return;
    };
    let bin = std::path::Path::new(&ffmpeg_dir).join("bin");
    // OUT_DIR est quelque part sous target/<profil>/ (la profondeur exacte dépend de la
    // version de Cargo) : on remonte jusqu'au dossier qui porte le nom du profil.
    let profile = std::env::var("PROFILE").unwrap_or_default();
    let Some(profile_dir) = std::env::var("OUT_DIR").ok().and_then(|out| {
        std::path::Path::new(&out)
            .ancestors()
            .find(|p| p.file_name().is_some_and(|name| name == profile.as_str()))
            .map(|p| p.to_path_buf())
    }) else {
        println!("cargo:warning=dossier du profil introuvable : DLL FFmpeg non copiées");
        return;
    };
    let Ok(entries) = std::fs::read_dir(&bin) else {
        println!("cargo:warning=dossier introuvable : {}", bin.display());
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "dll") {
            for dest_dir in [profile_dir.clone(), profile_dir.join("deps")] {
                let dest = dest_dir.join(entry.file_name());
                if !dest.exists() {
                    let _ = std::fs::copy(&path, dest);
                }
            }
        }
    }
}
