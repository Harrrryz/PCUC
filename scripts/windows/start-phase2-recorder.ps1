[CmdletBinding()]
param(
    [string]$DbPath = ".artifacts/phase2-windows.sqlite",
    [int]$ApiPort = 18787,
    [string]$TuningProfile = ".artifacts/tuning-profile.json",
    [int]$RetainDays = 0,
    [switch]$NoProbe,
    # 只查看已有录制，不采集。
    [switch]$Serve,
    # 在已登录的桌面会话中录制，供 SSH 使用。
    [switch]$Desktop
)

$ErrorActionPreference = "Stop"

function Test-RecorderApi {
    try {
        return (Invoke-RestMethod "http://127.0.0.1:$ApiPort/health" -TimeoutSec 2).status -eq "ok"
    }
    catch {
        return $false
    }
}

if ($Desktop) {
    if (Test-RecorderApi) { throw "A recorder is already running on port $ApiPort." }

    $taskName = "PCUC Recorder $ApiPort"
    $taskArgs = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Minimized -File `"$PSCommandPath`" -DbPath `"$DbPath`" -ApiPort $ApiPort -TuningProfile `"$TuningProfile`" -RetainDays $RetainDays"
    if ($NoProbe) { $taskArgs += " -NoProbe" }
    if ($Serve) { $taskArgs += " -Serve" }

    $userId = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    $action = New-ScheduledTaskAction -Execute "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -Argument $taskArgs
    $taskPrincipal = New-ScheduledTaskPrincipal -UserId $userId -LogonType Interactive -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero)
    Register-ScheduledTask -TaskName $taskName -Action $action -Principal $taskPrincipal -Settings $settings -Force | Out-Null
    try {
        Start-ScheduledTask -TaskName $taskName
        $deadline = (Get-Date).AddMinutes(3)
        while (-not (Test-RecorderApi)) {
            if ((Get-Date) -gt $deadline) { throw "The recorder did not start. Make sure someone is signed in to the desktop." }
            Start-Sleep -Milliseconds 500
        }
    }
    finally {
        # 任务只用来启动，不保留管理员权限的计划任务；已启动的录制不受影响。
        Unregister-ScheduledTask -TaskName $taskName -Confirm:$false
    }

    Write-Host "The recorder is running in the desktop session: http://127.0.0.1:$ApiPort"
    Write-Host "To stop it: .\scripts\windows\stop-phase2-recorder.ps1 -ApiPort $ApiPort"
    exit 0
}

# AMD CPU 温度等官方指标需要管理员权限；已是管理员时直接在当前窗口运行。
$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
$isAdmin = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

if (-not $isAdmin -and -not $NoProbe -and -not $Serve) {
    $shellPath = (Get-Process -Id $PID).Path
    $shellArgs = "-NoExit -ExecutionPolicy Bypass -File `"$PSCommandPath`" -DbPath `"$DbPath`" -ApiPort $ApiPort -TuningProfile `"$TuningProfile`" -RetainDays $RetainDays"

    Write-Host "Reading the CPU temperature needs administrator rights. Opening an administrator window."
    try {
        Start-Process -FilePath $shellPath -Verb RunAs -ArgumentList $shellArgs
    }
    catch {
        Write-Host "Administrator rights were not granted, so recording did not start: $($_.Exception.Message)"
        Write-Host "Add -NoProbe if you do not need hardware data."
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
    "--api-port", $ApiPort
)

$hasTuningProfile = Test-Path -LiteralPath (Join-Path $repoRoot $TuningProfile)
if ($hasTuningProfile) {
    $cargoArgs += "--tuning-profile", $TuningProfile
}

if ($Serve) {
    $cargoArgs += "--serve"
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
Write-Host "BIOS notes: $(if ($hasTuningProfile) { $TuningProfile } else { "none (you can create $TuningProfile)" })"
Write-Host ""
if ($Serve) {
    Write-Host "Viewing existing recordings only. Press Ctrl+C to exit."
}
else {
    Write-Host "Logging, keeping only the last 24 hours. To keep data longer, click Start recording in the app."
    Write-Host "Press Ctrl+C to stop."
}
Write-Host ""

Push-Location $repoRoot
try {
    & cargo @cargoArgs
}
finally {
    Pop-Location
}
