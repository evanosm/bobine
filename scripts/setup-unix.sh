#!/usr/bin/env bash
# Prépare un poste de dev macOS ou Linux. Idempotent.
#   bash scripts/setup-unix.sh
set -euo pipefail
cd "$(dirname "$0")/.."

need() { command -v "$1" >/dev/null 2>&1; }

case "$(uname -s)" in
  Darwin)
    need brew || { echo "Installer Homebrew : https://brew.sh"; exit 1; }
    xcode-select -p >/dev/null 2>&1 || xcode-select --install
    # FFmpeg de Homebrew : suffisant pour développer. Le build distribué (M7) utilisera
    # un FFmpeg LGPL compilé par la CI (sans --enable-gpl, voir knowledge/01).
    brew install ffmpeg pkg-config just pnpm rustup cmake
    ;;
  Linux)
    # Debian/Ubuntu. Dépendances Tauri 2 + en-têtes FFmpeg + clang (bindgen).
    sudo apt-get update
    sudo apt-get install -y build-essential curl pkg-config clang libclang-dev cmake \
      libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev \
      libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev libavdevice-dev libavfilter-dev \
      libasound2-dev libva-dev
    need rustup || curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain none
    need just || cargo install just
    need pnpm || npm install -g pnpm
    ;;
esac

# La version de Rust est figée par rust-toolchain.toml : rustup l'installe ici.
rustup show active-toolchain
pnpm install
echo "Environnement prêt. Prochaine étape : just dev"
