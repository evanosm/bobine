# Lance l'app au repos et detaille la RAM (working set) par processus : app + webview.
#   powershell -File scripts/memory-breakdown.ps1 [-Backend dx12|vulkan] [-WaitSeconds 6]
param([string]$Backend = "", [int]$WaitSeconds = 6)
$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..")
$env:EDITOR_BENCH_FILE = $null
if ($Backend) { $env:WGPU_BACKEND = $Backend } else { $env:WGPU_BACKEND = $null }

$app = Start-Process -FilePath (Join-Path $root "target\release\editor-app.exe") -PassThru
Start-Sleep -Seconds $WaitSeconds

$all = Get-CimInstance Win32_Process
$ids = @($app.Id)
do {
    $added = $all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId }
    $ids += $added.ProcessId
} while ($added)

$rows = Get-Process -Id $ids -ErrorAction SilentlyContinue | ForEach-Object {
    $type = ""
    $cmd = ($all | Where-Object ProcessId -eq $_.Id).CommandLine
    if ($cmd -match "--type=([\w-]+)") { $type = $Matches[1] }
    [pscustomobject]@{ Name = $_.ProcessName; Type = $type; WorkingSetMB = [math]::Round($_.WorkingSet64 / 1MB, 1); PrivateMB = [math]::Round($_.PrivateMemorySize64 / 1MB, 1) }
}
$rows | Sort-Object WorkingSetMB -Descending | Format-Table -AutoSize
"Total working set : {0:N0} Mo | total prive : {1:N0} Mo (backend : {2})" -f ($rows | Measure-Object WorkingSetMB -Sum).Sum, ($rows | Measure-Object PrivateMB -Sum).Sum, ($(if ($Backend) { $Backend } else { "auto" }))
Stop-Process -Id $app.Id -Force
