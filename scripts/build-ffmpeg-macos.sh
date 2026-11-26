#!/usr/bin/env bash
# FFmpeg LGPL partagé pour les builds DISTRIBUÉS sur macOS (knowledge/01 : jamais de
# --enable-gpl, donc ni x264 ni x265). Le FFmpeg de Homebrew suffit pour développer, pas
# pour distribuer (il est compilé en GPL).
#
#   bash scripts/build-ffmpeg-macos.sh [version]   → .deps/ffmpeg (≈ 10 min sur la CI)
#
# Les dylib portent l'install name `@rpath/…` : l'app les trouve dans Contents/Frameworks
# (rpath ajouté par crates/app/build.rs, dylib listées par scripts/release-config.py).
set -euo pipefail

VERSION="${1:-9.0.2}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PREFIX="$ROOT/.deps/ffmpeg"
MARKER="$PREFIX/VERSION"

if [ -f "$MARKER" ] && [ "$(cat "$MARKER")" = "$VERSION-lgpl" ]; then
  echo "ok  FFmpeg $VERSION LGPL déjà dans $PREFIX"
  exit 0
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
# Empreinte de l'archive officielle : changer de version = recalculer cette valeur (sha256 de ffmpeg-<version>.tar.xz).
case "$VERSION" in
  9.0.2) SHA256="8c3850283eb25fa026482078a04051e0be17347b09ef81a0849bec15a96e002e" ;;
  *) echo "Version $VERSION sans empreinte SHA-256 connue : ajouter-la dans ce script"; exit 1 ;;
esac
curl -fsSL "https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz" -o "$WORK/ffmpeg.tar.xz"
echo "$SHA256  $WORK/ffmpeg.tar.xz" | shasum -a 256 -c - || { echo "Empreinte SHA-256 de FFmpeg inattendue : refusé"; exit 1; }
tar -xJf "$WORK/ffmpeg.tar.xz" -C "$WORK"
cd "$WORK/ffmpeg-$VERSION"

./configure \
  --prefix="$PREFIX" \
  --install-name-dir='@rpath' \
  --enable-shared --disable-static \
  --disable-programs --disable-doc --disable-debug \
  --disable-autodetect \
  --disable-network \
  --enable-videotoolbox --enable-audiotoolbox \
  --enable-zlib --enable-bzlib

# Garde-fou licence : la configuration ne doit activer ni GPL ni nonfree.
grep -q '#define CONFIG_GPL 0' config.h || { echo "FFmpeg configuré en GPL : refusé"; exit 1; }
grep -q '#define CONFIG_NONFREE 0' config.h || { echo "FFmpeg configuré en nonfree : refusé"; exit 1; }

make -j"$(sysctl -n hw.ncpu)"
rm -rf "$PREFIX"
make install

# Aucune dépendance hors du système et de FFmpeg lui-même : sinon l'app ne se lancerait pas
# chez un testeur sans Homebrew. (--disable-autodetect évite de ramasser ses bibliothèques.)
for lib in "$PREFIX"/lib/*.dylib; do
  if otool -L "$lib" | tail -n +2 | grep -Ev '@rpath/|/usr/lib/|/System/Library/' ; then
    echo "dépendance externe dans $lib : refusé"; exit 1
  fi
done
echo "$VERSION-lgpl" > "$MARKER"
echo "ok  FFmpeg $VERSION LGPL dans $PREFIX"
