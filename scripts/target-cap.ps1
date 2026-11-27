# Garde target/ sous un plafond (5 Go par defaut, TARGET_CAP_GB) : meme regle que target-cap.sh.
# ASCII seulement : PowerShell 5 lit un .ps1 sans BOM en ANSI.
$ErrorActionPreference = 'Stop'
$cap = if ($env:TARGET_CAP_GB) { [double]$env:TARGET_CAP_GB } else { 5 }
$dir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
if (-not (Test-Path $dir)) { exit 0 }

function SizeGb {
    $bytes = (Get-ChildItem $dir -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum
    [math]::Round($bytes / 1GB, 1)
}

if ((SizeGb) -le $cap) { exit 0 }
Write-Host "target-cap : $dir depasse $cap Go, caches incrementaux vides"
Get-ChildItem $dir -Directory | ForEach-Object {
    $inc = Join-Path $_.FullName 'incremental'
    if (Test-Path $inc) { Remove-Item $inc -Recurse -Force }
}
if ((SizeGb) -le $cap) { exit 0 }
if (Test-Path (Join-Path $dir 'release')) {
    Write-Host "target-cap : encore au-dessus, build release supprime"
    cargo clean --release --target-dir $dir -q
    if ((SizeGb) -le $cap) { exit 0 }
}
Write-Host "target-cap : encore au-dessus, cargo clean (le prochain build repart de zero)"
cargo clean --target-dir $dir -q
