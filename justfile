# Commandes du projet. `just` sans argument liste les recettes.
# Conventions : knowledge/00-README.md, section « Conventions de dev ».

set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

bench_file := "bench/media/test-4k30-h264.mp4"

default:
    @just --list

# Garde target/ sous 5 Go (TARGET_CAP_GB) : caches incrémentaux vidés, puis cargo clean ; lancé par les recettes qui compilent
[unix]
target-cap:
    @bash scripts/target-cap.sh

# Garde target/ sous 5 Go (TARGET_CAP_GB) : caches incrémentaux vidés, puis cargo clean ; lancé par les recettes qui compilent
[windows]
target-cap:
    powershell -ExecutionPolicy Bypass -File scripts/target-cap.ps1

# Prépare le poste : outils, FFmpeg LGPL, dépendances front
[windows]
setup:
    powershell -ExecutionPolicy Bypass -File scripts/setup-windows.ps1

# Prépare le poste : outils, FFmpeg, dépendances front
[unix]
setup:
    bash scripts/setup-unix.sh

# Lance l'app en développement (Vite + Tauri, rechargement à chaud du front)
dev: target-cap
    pnpm tauri dev

# L'app de dev avec les services de compte de .env.app (agent par crédits, MCP selon les droits ; `pnpm dev` dans ../genez-suite-web avant)
[windows]
dev-release: target-cap
    if (-not (Test-Path .env.app)) { Write-Error 'Fichier .env.app manquant : copier .env.app.example en .env.app et le remplir.'; exit 1 }
    Get-Content .env.app | Where-Object { $_ -match '^[A-Z_]+=' } | ForEach-Object { $k, $v = $_ -split '=', 2; Set-Item -Path "Env:$k" -Value $v }
    pnpm tauri dev

# L'app de dev avec les services de compte de .env.app (agent par crédits, MCP selon les droits ; `pnpm dev` dans ../genez-suite-web avant)
[unix]
dev-release: target-cap
    #!/usr/bin/env bash
    set -euo pipefail
    [ -f .env.app ] || { echo "Fichier .env.app manquant : copier .env.app.example en .env.app et le remplir." >&2; exit 1; }
    set -a; . ./.env.app; set +a
    pnpm tauri dev

# Tous les tests Rust et TypeScript
test: target-cap
    cargo test --workspace
    pnpm --dir ui typecheck
    pnpm --dir ui test

# Formatage, clippy (warnings = erreurs), Biome, typecheck : ce que vérifie la CI
lint: target-cap
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    pnpm --dir ui lint
    pnpm --dir ui typecheck

# Formate tout le code (Rust et front)
fmt:
    cargo fmt --all
    pnpm --dir ui format

# Régénère les types TS partagés (ui/src/bindings.ts) et le schéma des commandes (schema/commands.json)
schema: target-cap
    cargo test -p bobine export_typescript_bindings
    cargo test -p editor-core --test schema export_command_schema

# Génère les médias de test synthétiques dans bench/media (hors git)
[windows]
media:
    powershell -ExecutionPolicy Bypass -File scripts/make-test-media.ps1

# Génère les médias de test synthétiques dans bench/media (hors git)
[unix]
media:
    bash scripts/make-test-media.sh

# Régénère les médias de test versionnés (crates/media/tests/fixtures, ffmpeg système ; macOS ou Linux)
fixtures:
    bash scripts/make-fixtures.sh

# Extensions maison (extensions/) : vérifiées, puis un fichier .bobine-ext chacune dans dist/extensions
[unix]
pack-extensions:
    #!/usr/bin/env bash
    set -euo pipefail
    dirs=(extensions/themes/*/)
    cargo run -q -p editor-extensions --example check -- "${dirs[@]}"
    mkdir -p dist/extensions
    for d in "${dirs[@]}"; do
        id=$(jq -r .id "$d/bobine.json"); version=$(jq -r .version "$d/bobine.json")
        out="$PWD/dist/extensions/$id-$version.bobine-ext"
        rm -f "$out"
        (cd "$d" && zip -qrX "$out" . -x '.*')
        echo "$out"
    done

# Plugin d'exemple à programme natif (lot P4) : compile son worker (crate à part, sa propre cible pour ne
# pas bloquer le build de l'app) et le copie dans extensions/plugins/genez.native-demo/bin/ (hors git)
[unix]
native-demo:
    cargo build --release --manifest-path extensions/plugins/genez.native-demo/worker/Cargo.toml --target-dir target/native-demo
    mkdir -p extensions/plugins/genez.native-demo/bin
    cp target/native-demo/release/native-demo-worker extensions/plugins/genez.native-demo/bin/

# Les 20 demandes du parcours principal sur un vrai modèle (payant, ANTHROPIC_API_KEY)
bench-bob-live:
    cargo test -p editor-ai --test live_requests main_path_requests -- --ignored --nocapture

# Banc en duel Bob v2 contre Atelier, noté par le juge vidéo (payant : bench/duel/README.md).
# `just bench-duel` (tout) ou `just bench-duel wesur-pub,gaming-clip`
bench-duel only="": target-cap
    DUEL_ONLY="{{only}}" cargo test --release -p bobine --test duel duel_bench -- --ignored --nocapture

# Banc du dérush sur trois genres, mesuré contre les moments marqués (payant : bench/derush/README.md).
# `just bench-derush` ou `just bench-derush gaming,podcast` ; variables DERUSH_*
bench-derush only="": target-cap
    DERUSH_ONLY="{{only}}" cargo test --release -p bobine --test derush derush_bench -- --ignored --nocapture

# Marques humaines depuis un projet Bobine (gratuit) : `DERUSH_MARKS_PROJECT=~/montage.bobine just bench-derush-marks`
bench-derush-marks:
    cargo test -p bobine --test derush derush_marks_from_project -- --ignored --nocapture

# Banc des effets sur la sélection (payant : bench/effects/README.md).
# `just bench-effects` ou `just bench-effects gaming-glitch` ; variables EFFECTS_*
bench-effects only="": target-cap
    EFFECTS_ONLY="{{only}}" cargo test --release -p bobine --test effects effects_bench -- --ignored --nocapture

# T2 : un geste (transaction + projet sérialisé) sous 16 ms sur 1 h et 500 clips, en release (CI)
bench-dispatch:
    cargo test --release -p editor-core --test dispatch_budget -- --nocapture

# Mesure les budgets (build release) : `just bench` (1 piste) ou `just bench multitrack`
[windows]
bench scenario="single" file=bench_file seconds="60": target-cap
    cargo run -q -p editor-media --release --example decode_bench -- {{file}}
    pnpm --dir ui build
    cargo build -p bobine --release --features tauri/custom-protocol
    $env:EDITOR_BENCH_SCENARIO = '{{scenario}}'; $env:EDITOR_BENCH_FILE = (Resolve-Path '{{file}}').Path; $env:EDITOR_BENCH_MUSIC = (Resolve-Path 'bench/media/test-music.mp3').Path; $env:EDITOR_BENCH_SECONDS = '{{seconds}}'; $env:EDITOR_BENCH_OUT = Join-Path (Get-Location) 'bench/out/{{scenario}}-windows.json'; Start-Process -Wait -FilePath target/release/bobine.exe
    Get-Content bench/out/{{scenario}}-windows.json

# Mesure les budgets (build release) : `just bench` (1 piste) ou `just bench multitrack`
[unix]
bench scenario="single" file=bench_file seconds="60": target-cap
    cargo run -q -p editor-media --release --example decode_bench -- {{file}}
    pnpm --dir ui build
    cargo build -p bobine --release --features tauri/custom-protocol
    EDITOR_BENCH_SCENARIO={{scenario}} EDITOR_BENCH_FILE="$(realpath {{file}})" EDITOR_BENCH_MUSIC="$(realpath bench/media/test-music.mp3)" EDITOR_BENCH_SECONDS={{seconds}} EDITOR_BENCH_OUT="$PWD/bench/out/{{scenario}}-$(uname -s | tr A-Z a-z).json" ./target/release/bobine
    cat bench/out/{{scenario}}-*.json

# Profil Tracy d'une lecture (0.3, feature `profiling`) : capture dans bench/out/profile-<scénario>.tracy
# (ouvrir avec `tracy-profiler`), puis les zones les plus chères. Demande Tracy (`brew install tracy`).
# Mêmes variables que `just bench` (EDITOR_BENCH_QUALITY, EDITOR_BENCH_PROXIES…).
[unix]
profile scenario="single" file=bench_file seconds="20": target-cap
    #!/usr/bin/env bash
    set -euo pipefail
    pnpm --dir ui build
    cargo build -p bobine --release --features profiling,tauri/custom-protocol
    mkdir -p bench/out
    out="bench/out/profile-{{scenario}}.tracy"
    tracy-capture -f -o "$out" &
    capture=$!
    EDITOR_CONFIG_DIR="$PWD/bench/out/profile-config" EDITOR_BENCH_SCENARIO={{scenario}} EDITOR_BENCH_FILE="$(realpath {{file}})" EDITOR_BENCH_MUSIC="$(realpath bench/media/test-music.mp3)" EDITOR_BENCH_SECONDS={{seconds}} EDITOR_BENCH_OUT="$PWD/bench/out/profile-{{scenario}}.json" "${CARGO_TARGET_DIR:-target}/release/bobine"
    wait "$capture"
    # Zones triées par temps total : nom, nombre d'appels, moyenne et total (ns).
    tracy-csvexport "$out" | sort -t, -k6 -g -r | head -25

# Régénère les visuels des installeurs (crates/app/installer/) depuis scripts/installer/art.html (macOS : tiffutil)
installer-art:
    node scripts/installer/render.mjs

# Régénère les icônes de l'app (crates/app/icons/) et du site (../genez-suite-web/src/app/ : favicon, icon.svg, apple-icon)
icons:
    node scripts/icons/render.mjs

# Installeur local (NSIS / dmg / AppImage) dans target/release/bundle, FFmpeg LGPL inclus.
# Sans mises à jour signées ni passerelle MCP : c'est la CI de release qui les ajoute.
[windows]
build: target-cap
    python scripts/release-config.py --local
    pnpm tauri build --config crates/app/tauri.release.conf.json

[unix]
build: target-cap
    python3 scripts/release-config.py --local
    pnpm tauri build --config crates/app/tauri.release.conf.json
