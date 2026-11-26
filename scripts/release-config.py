"""Configuration Tauri des installeurs, fusionnée avec tauri.conf.json.

    python3 scripts/release-config.py <owner/repo>   (CI)
    python3 scripts/release-config.py --local        (just build)
    pnpm tauri build --config crates/app/tauri.release.conf.json

Le script écrit lui-même crates/app/tauri.release.conf.json (en UTF-8 : une redirection `>`
sous PowerShell 5 écrirait de l'UTF-16, illisible pour Tauri).

Toujours :
- Windows : les DLL FFmpeg LGPL à côté de l'exécutable ;
- macOS : les dylib FFmpeg LGPL dans Contents/Frameworks (noms à un seul numéro de version,
  ceux qu'enregistre l'install name `@rpath/libavcodec.63.dylib`).
- Linux : les .so FFmpeg LGPL dans le dossier des ressources (/usr/lib/Bobine), visé par le rpath.

En release (CI) seulement :
- artefacts de mise à jour signés (.sig), ce qui exige TAURI_SIGNING_PRIVATE_KEY ;
- endpoint de l'updater : le latest.json de la dernière release GitHub ;
- la passerelle MCP `bobine-mcp` (compilée avant, dans crates/app/binaries/).

Rien de tout ça n'est dans tauri.conf.json : en dev, Tauri recopierait les DLL dans
target/debug à chaque build, ce qui échoue quand l'app tourne (fichiers verrouillés).
"""

import glob
import json
import os
import re
import sys


def main() -> None:
    if len(sys.argv) != 2 or (sys.argv[1] != "--local" and "/" not in sys.argv[1]):
        sys.exit("usage: release-config.py <owner/repo> | --local")
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    config: dict = {"bundle": {}}
    if sys.argv[1] != "--local":
        repo = sys.argv[1]
        config["bundle"]["createUpdaterArtifacts"] = True
        config["bundle"]["externalBin"] = ["binaries/bobine-mcp"]
        config["plugins"] = {
            "updater": {
                "endpoints": [
                    f"https://github.com/{repo}/releases/latest/download/latest.json"
                ]
            }
        }
    if sys.platform == "win32":
        dlls = os.path.join(root, ".deps", "ffmpeg", "bin")
        if not glob.glob(os.path.join(dlls, "*.dll")):
            sys.exit("FFmpeg introuvable dans .deps/ffmpeg/bin (scripts/setup-windows.ps1)")
        # Chemin relatif à crates/app, barres obliques : accepté par Tauri sur tous les OS.
        config["bundle"]["resources"] = {"../../.deps/ffmpeg/bin/*.dll": "./"}
        # Certificat importé par la CI (release.yml) : Tauri signe l'exe et l'installeur.
        thumbprint = os.environ.get("WINDOWS_CERTIFICATE_THUMBPRINT")
        if thumbprint:
            config["bundle"]["windows"] = {
                "certificateThumbprint": thumbprint,
                "digestAlgorithm": "sha256",
                "timestampUrl": "http://timestamp.digicert.com",
            }
    if sys.platform == "darwin":
        libs = sorted(
            os.path.join(root, ".deps", "ffmpeg", "lib", name)
            for name in os.listdir(os.path.join(root, ".deps", "ffmpeg", "lib"))
            if re.fullmatch(r"lib\w+\.\d+\.dylib", name)
        )
        if not libs:
            sys.exit("FFmpeg introuvable dans .deps/ffmpeg/lib (scripts/build-ffmpeg-macos.sh)")
        config["bundle"]["macOS"] = {"frameworks": libs}
        # Signature ad hoc (pas de certificat) : sans Team ID, le hardened runtime (validation des
        # bibliothèques) refuse les dylib FFmpeg et l'app meurt au lancement (crash de la 0.2.1).
        # Il ne sert qu'à la notarisation, impossible en ad hoc : on le coupe dans ce cas seulement.
        if os.environ.get("APPLE_SIGNING_IDENTITY") == "-":
            config["bundle"]["macOS"]["hardenedRuntime"] = False
    if sys.platform.startswith("linux"):
        lib = os.path.join(root, ".deps", "ffmpeg", "lib")
        # Noms à un seul numéro (le soname : libavcodec.so.63), copiés en suivant les liens.
        names = sorted(
            name for name in os.listdir(lib) if re.fullmatch(r"lib\w+\.so\.\d+", name)
        ) if os.path.isdir(lib) else []
        if not names:
            sys.exit("FFmpeg introuvable dans .deps/ffmpeg/lib")
        # Ressources = /usr/lib/Bobine (deb) ou usr/lib/Bobine (AppImage) : le rpath du binaire
        # y pointe (crates/app/build.rs).
        config["bundle"]["resources"] = {f"../../.deps/ffmpeg/lib/{n}": f"./{n}" for n in names}
    out = os.path.join(root, "crates", "app", "tauri.release.conf.json")
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(config, indent=2) + "\n")
    print(out)


if __name__ == "__main__":
    main()
