# Prépare un poste de dev Windows pour le projet.
# Idempotent : on peut le relancer sans risque.
#
#   powershell -ExecutionPolicy Bypass -File scripts/setup-windows.ps1
#
# Ce que fait le script :
#   1. Vérifie les outils (git, rustup, just, pnpm, MSVC, LLVM, CMake) et installe ceux qui manquent via winget.
#   2. Télécharge FFmpeg en build **LGPL shared** (headers + .lib + DLL) dans .deps/ffmpeg.
#      LGPL obligatoire : voir knowledge/01-architecture.md, section Licences.
#   3. Définit FFMPEG_DIR et LIBCLANG_PATH (variables utilisateur) et ajoute les DLL FFmpeg au PATH.
#   4. Installe les dépendances front (pnpm install).

param(
    # Version majeure.mineure de FFmpeg. Doit être supportée par ffmpeg-next (voir Cargo.toml).
    [string]$FfmpegVersion = "9.0",
    [switch]$SkipWinget
)

$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..")

function Update-SessionPath {
    # Ajoute au PATH courant sans le remplacer : en CI, pnpm et node n'existent que dans celui du processus.
    $env:Path = $env:Path + ";" + [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [Environment]::GetEnvironmentVariable("Path", "User")
}

function Install-IfMissing([string]$command, [string]$wingetId, [string]$extraArgs = "") {
    if (Get-Command $command -ErrorAction SilentlyContinue) {
        Write-Host "ok  $command"
        return
    }
    if ($SkipWinget) { throw "$command manquant (installer $wingetId)" }
    Write-Host "... installation de $wingetId"
    $wingetArgs = @("install", "--id", $wingetId, "-e", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity")
    if ($extraArgs) { $wingetArgs += @("--override", $extraArgs) }
    & winget @wingetArgs
    Update-SessionPath
}

# 1. Outils -------------------------------------------------------------------
Update-SessionPath
Install-IfMissing git "Git.Git"
Install-IfMissing rustup "Rustlang.Rustup"
# La CI (-SkipWinget) n'appelle jamais just : ne pas l'exiger sur les runners.
if (-not $SkipWinget) { Install-IfMissing just "Casey.Just" }
Install-IfMissing pnpm "pnpm.pnpm"

$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$hasMsvc = (Test-Path $vswhere) -and (& $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
if ($hasMsvc) { Write-Host "ok  MSVC" } elseif (-not $SkipWinget) {
    Write-Host "... installation des Build Tools Visual Studio (C++), plusieurs Go"
    winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-package-agreements --accept-source-agreements --disable-interactivity `
        --override "--quiet --wait --norestart --nocache --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
}

$llvmBin = "C:\Program Files\LLVM\bin"
if (Test-Path "$llvmBin\libclang.dll") { Write-Host "ok  LLVM" } elseif (-not $SkipWinget) {
    winget install --id LLVM.LLVM -e --silent --accept-package-agreements --accept-source-agreements --disable-interactivity
}

# CMake : compile whisper.cpp (transcription locale, M5).
if (Get-Command cmake -ErrorAction SilentlyContinue) { Write-Host "ok  CMake" } elseif (-not $SkipWinget) {
    winget install --id Kitware.CMake -e --silent --accept-package-agreements --accept-source-agreements --disable-interactivity
}

# La version exacte de Rust est figée par rust-toolchain.toml : rustup l'installe au premier cargo.
Push-Location $root
rustup show active-toolchain
Pop-Location

# 2. FFmpeg LGPL shared ------------------------------------------------------
$ffmpegDir = Join-Path $root ".deps\ffmpeg"
$marker = Join-Path $ffmpegDir "VERSION"
$installed = if (Test-Path $marker) { (Get-Content $marker -Raw).Trim() } else { "" }
# Version de FFmpeg + build BtbN daté (jamais « latest » : ce qu'on exécute est celui dont on a vérifié l'empreinte). Build de fin de mois : BtbN efface les autres au bout de deux semaines.
$ffmpegBuild = "autobuild-2026-10-31-12-59"
$ffmpegBuildName = "ffmpeg-n9.0.2-39-g7adfbe40dc-win64-lgpl-shared-9.0"
$ffmpegSha256 = "e907b01fa4783913151237e37df2a10fa97d99a1598a021bf59d4ae62ffed4c0"
$ffmpegStamp = "$FfmpegVersion-$ffmpegBuild"
if ($installed -ne $ffmpegStamp) {
    $zipName = $ffmpegBuildName
    $url = "https://github.com/BtbN/FFmpeg-Builds/releases/download/$ffmpegBuild/$zipName.zip"
    $tmp = Join-Path $env:TEMP "$zipName.zip"
    Write-Host "... téléchargement de FFmpeg $FfmpegVersion (LGPL shared)"
    Invoke-WebRequest -Uri $url -OutFile $tmp -UseBasicParsing
    $actual = (Get-FileHash -Algorithm SHA256 $tmp).Hash.ToLower()
    if ($actual -ne $ffmpegSha256) { Remove-Item -Force $tmp; throw "Empreinte SHA-256 de FFmpeg inattendue : $actual" }
    if (Test-Path $ffmpegDir) { Remove-Item -Recurse -Force $ffmpegDir }
    $extract = Join-Path $root ".deps\_extract"
    if (Test-Path $extract) { Remove-Item -Recurse -Force $extract }
    Expand-Archive -Path $tmp -DestinationPath $extract
    Move-Item (Join-Path $extract $zipName) $ffmpegDir
    Remove-Item -Recurse -Force $extract
    Remove-Item -Force $tmp
    Set-Content -Path $marker -Value $ffmpegStamp -Encoding ascii
}
Write-Host "ok  FFmpeg $FfmpegVersion dans $ffmpegDir"

# 3. Variables d'environnement (utilisateur) ---------------------------------
[Environment]::SetEnvironmentVariable("FFMPEG_DIR", $ffmpegDir, "User")
[Environment]::SetEnvironmentVariable("LIBCLANG_PATH", $llvmBin, "User")
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
$ffmpegBin = Join-Path $ffmpegDir "bin"
if (-not ($userPath -split ";" | Where-Object { $_ -eq $ffmpegBin })) {
    [Environment]::SetEnvironmentVariable("Path", "$ffmpegBin;$userPath", "User")
}
$env:FFMPEG_DIR = $ffmpegDir
$env:LIBCLANG_PATH = $llvmBin
Update-SessionPath
Write-Host "ok  FFMPEG_DIR, LIBCLANG_PATH, PATH (redémarrer VS Code pour qu'il les voie)"

# 4. Front -------------------------------------------------------------------
if (Test-Path (Join-Path $root "ui\package.json")) {
    Push-Location (Join-Path $root "ui")
    pnpm install
    Pop-Location
}

Write-Host ""
Write-Host "Environnement prêt. Prochaine étape : just dev"
