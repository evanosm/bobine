# Capture la fenetre de l'app (pour verifier visuellement le compositing wgpu + webview).
#   powershell -File scripts/screenshot-app.ps1 -Out capture.png [-WaitSeconds 8]
param(
    [Parameter(Mandatory = $true)][string]$Out,
    [int]$WaitSeconds = 8,
    [int]$TimeoutMinutes = 20
)
$ErrorActionPreference = "Stop"

$deadline = (Get-Date).AddMinutes($TimeoutMinutes)
while ((Get-Date) -lt $deadline) {
    $p = Get-Process editor-app -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
    if ($p) { break }
    Start-Sleep -Seconds 2
}
if (-not $p) { throw "editor-app n'a pas demarre" }
Start-Sleep -Seconds $WaitSeconds

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Win32Shot {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  public struct RECT { public int L, T, R, B; }
}
"@
[Win32Shot]::SetProcessDPIAware() | Out-Null
[Win32Shot]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
Start-Sleep -Milliseconds 500
$r = New-Object Win32Shot+RECT
[Win32Shot]::GetWindowRect($p.MainWindowHandle, [ref]$r) | Out-Null
$bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size)
$bmp.Save($Out)
Write-Host "capture : $Out ($($bmp.Width)x$($bmp.Height))"
