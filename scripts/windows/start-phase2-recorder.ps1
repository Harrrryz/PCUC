[CmdletBinding()]
param(
    [string]$DbPath = ".artifacts/phase2-windows.sqlite",
    [int]$ApiPort = 8787,
    [string]$TuningProfile = ".artifacts/tuning-profile.json",
    [int]$RetainDays = 0,
    [switch]$NoProbe
)

$ErrorActionPreference = "Stop"

# AMD CPU 温度等官方指标需要管理员权限；已是管理员时直接在当前窗口运行。
$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
$isAdmin = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

if (-not $isAdmin -and -not $NoProbe) {
    $shellPath = (Get-Process -Id $PID).Path
    $shellArgs = "-NoExit -ExecutionPolicy Bypass -File `"$PSCommandPath`" -DbPath `"$DbPath`" -ApiPort $ApiPort -TuningProfile `"$TuningProfile`" -RetainDays $RetainDays"

    Write-Host "采集 CPU 温度需要管理员权限，正在打开管理员窗口。"
    try {
        Start-Process -FilePath $shellPath -Verb RunAs -ArgumentList $shellArgs
    }
    catch {
        Write-Host "未能获得管理员权限，录制没有启动：$($_.Exception.Message)"
        Write-Host "如果不需要硬件数据，可以加 -NoProbe 运行。"
        exit 1
    }
    exit 0
}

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

$hasTuningProfile = Test-Path -LiteralPath (Join-Path $repoRoot $TuningProfile)
if ($hasTuningProfile) {
    $cargoArgs += "--tuning-profile", $TuningProfile
}

# 默认不清理；指定天数后，启动时会删除更早的录制。
if ($RetainDays -gt 0) {
    $cargoArgs += "--retain-days", $RetainDays
}

if ($NoProbe) {
    $cargoArgs += "--no-probe"
}

Write-Host "RepoRoot : $repoRoot"
Write-Host "DbPath   : $DbPath"
Write-Host "ApiPort  : $ApiPort"
Write-Host "NoProbe  : $($NoProbe.IsPresent)"
Write-Host "BIOS 备注: $(if ($hasTuningProfile) { $TuningProfile } else { "未提供（可创建 $TuningProfile）" })"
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
