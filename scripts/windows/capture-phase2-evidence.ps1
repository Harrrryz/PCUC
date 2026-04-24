[CmdletBinding()]
param(
    [string]$ApiBase = "http://127.0.0.1:8787",
    [string]$SessionId,
    [string]$OutputRoot = ".artifacts/phase2-windows-evidence"
)

$ErrorActionPreference = "Stop"

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\.."))
$timestamp = Get-Date -Format "yyyyMMdd-HHmmss"
$outputDir = Join-Path $repoRoot (Join-Path $OutputRoot $timestamp)

New-Item -ItemType Directory -Path $outputDir -Force | Out-Null

function Invoke-RecorderJson {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path
    )

    Invoke-RestMethod -Uri ($ApiBase.TrimEnd("/") + $Path) -Method Get
}

function Write-JsonFile {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Name,
        [Parameter(Mandatory = $true)]
        $Value
    )

    $path = Join-Path $outputDir $Name
    $Value | ConvertTo-Json -Depth 100 | Set-Content -LiteralPath $path -Encoding UTF8
    return $path
}

$status = Invoke-RecorderJson "/status"
$sessions = Invoke-RecorderJson "/sessions"

if (-not $sessions -or $sessions.Count -eq 0) {
    throw "Recorder 当前没有任何 session，无法导出验收证据。"
}

if ([string]::IsNullOrWhiteSpace($SessionId)) {
    $selected = $sessions | Sort-Object started_at_utc -Descending | Select-Object -First 1
    $SessionId = $selected.session_id
}
else {
    $selected = $sessions | Where-Object { $_.session_id -eq $SessionId } | Select-Object -First 1
    if (-not $selected) {
        throw "未找到 session_id=$SessionId"
    }
}

$reviewWindow = Invoke-RecorderJson "/sessions/$SessionId/review-window"
$appLanes = Invoke-RecorderJson "/sessions/$SessionId/app-lanes"
$rankings = Invoke-RecorderJson "/sessions/$SessionId/rankings"
$timeline = Invoke-RecorderJson "/sessions/$SessionId/timeline"
$exported = Invoke-RecorderJson "/sessions/$SessionId/export-session-json"

$written = @(
    Write-JsonFile -Name "status.json" -Value $status
    Write-JsonFile -Name "sessions.json" -Value $sessions
    Write-JsonFile -Name "review-window.json" -Value $reviewWindow
    Write-JsonFile -Name "app-lanes.json" -Value $appLanes
    Write-JsonFile -Name "rankings.json" -Value $rankings
    Write-JsonFile -Name "timeline.json" -Value $timeline
    Write-JsonFile -Name "export-session-json.json" -Value $exported
)

$summary = @"
session_id=$SessionId
started_at_utc=$($selected.started_at_utc)
ended_at_utc=$($selected.ended_at_utc)
probe_status=$($selected.probe_status)
end_reason=$($selected.end_reason)
host_os=$($status.runtime.host_os)
host_is_windows=$($status.runtime.host_is_windows)
capture_mode=$($status.runtime.capture_mode)
foreground_window_support=$($status.runtime.foreground_window_support)
"@

$summaryPath = Join-Path $outputDir "summary.txt"
$summary | Set-Content -LiteralPath $summaryPath -Encoding UTF8

if (-not $status.runtime.host_is_windows) {
    Write-Warning "当前 host_is_windows=false，这次结果不能作为 Windows 原生 host 验收证据。"
}

if ($status.runtime.capture_mode -ne "windows-host") {
    Write-Warning "当前 capture_mode=$($status.runtime.capture_mode)，不是期望的 windows-host。"
}

if ($status.runtime.foreground_window_support -ne "native") {
    Write-Warning "当前 foreground_window_support=$($status.runtime.foreground_window_support)，foreground identity 可能仍然退化。"
}

Write-Host "Phase 2 验收证据已导出："
Write-Host "SessionId : $SessionId"
Write-Host "OutputDir : $outputDir"
Write-Host ""
Write-Host "关键摘要："
Get-Content -LiteralPath $summaryPath | ForEach-Object { Write-Host "  $_" }
Write-Host ""
Write-Host "文件："
$written + $summaryPath | ForEach-Object { Write-Host "  $_" }
