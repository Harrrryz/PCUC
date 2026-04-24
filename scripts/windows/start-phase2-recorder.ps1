[CmdletBinding()]
param(
    [string]$DbPath = ".artifacts/phase2-windows.sqlite",
    [int]$ApiPort = 8787,
    [switch]$NoProbe
)

$ErrorActionPreference = "Stop"

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\.."))
$artifactsDir = Split-Path -Parent (Join-Path $repoRoot $DbPath)

if (-not (Test-Path -LiteralPath $artifactsDir)) {
    New-Item -ItemType Directory -Path $artifactsDir -Force | Out-Null
}

$cargoArgs = @(
    "run",
    "--manifest-path", "apps/recorder-agent/Cargo.toml",
    "--",
    "--db-path", $DbPath,
    "--api-port", $ApiPort,
    "--print-events"
)

if ($NoProbe) {
    $cargoArgs += "--no-probe"
}

Write-Host "RepoRoot : $repoRoot"
Write-Host "DbPath   : $DbPath"
Write-Host "ApiPort  : $ApiPort"
Write-Host "NoProbe  : $($NoProbe.IsPresent)"
Write-Host ""
Write-Host "Recorder 即将启动。录制期间请切换几个真实前台窗口。"
Write-Host "做完交互后，先在另一个 PowerShell 里运行 .\\scripts\\windows\\capture-phase2-evidence.ps1 抓证据，再回到这个窗口按 Ctrl+C。"
Write-Host ""

Push-Location $repoRoot
try {
    & cargo @cargoArgs
}
finally {
    Pop-Location
}
