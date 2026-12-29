[CmdletBinding()]
param(
    [string]$ApiBase = "http://127.0.0.1:18787",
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

    (Invoke-RecorderJsonText -Path $Path) | ConvertFrom-Json
}

function Invoke-RecorderJsonText {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path
    )

    # PowerShell 5.1 默认不按 UTF-8 解码 JSON，这里显式解码以免中文乱码。
    $response = Invoke-WebRequest -Uri ($ApiBase.TrimEnd("/") + $Path) -Method Get -UseBasicParsing
    [System.Text.Encoding]::UTF8.GetString($response.RawContentStream.ToArray())
}

function Write-JsonFile {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Name,
        [Parameter(Mandatory = $true)]
        [string]$Content
    )

    $path = Join-Path $outputDir $Name
    $Content | Set-Content -LiteralPath $path -Encoding UTF8
    return $path
}

$statusJson = Invoke-RecorderJsonText "/status"
$sessionsJson = Invoke-RecorderJsonText "/sessions"
$status = $statusJson | ConvertFrom-Json
$sessions = $sessionsJson | ConvertFrom-Json

if (-not $sessions -or $sessions.Count -eq 0) {
    throw "The recorder has no sessions, so no evidence can be exported."
}

if ([string]::IsNullOrWhiteSpace($SessionId)) {
    $selected = $sessions | Sort-Object started_at_utc -Descending | Select-Object -First 1
    $SessionId = $selected.session_id
}
else {
    $selected = $sessions | Where-Object { $_.session_id -eq $SessionId } | Select-Object -First 1
    if (-not $selected) {
        throw "Not found: session_id=$SessionId"
    }
}

$reviewWindowJson = Invoke-RecorderJsonText "/sessions/$SessionId/review-window"
$appLanesJson = Invoke-RecorderJsonText "/sessions/$SessionId/app-lanes"
$rankingsJson = Invoke-RecorderJsonText "/sessions/$SessionId/rankings"
$timelineJson = Invoke-RecorderJsonText "/sessions/$SessionId/timeline"
$exportedJson = Invoke-RecorderJsonText "/sessions/$SessionId/export-session-json"

$written = @(
    Write-JsonFile -Name "status.json" -Content $statusJson
    Write-JsonFile -Name "sessions.json" -Content $sessionsJson
    Write-JsonFile -Name "review-window.json" -Content $reviewWindowJson
    Write-JsonFile -Name "app-lanes.json" -Content $appLanesJson
    Write-JsonFile -Name "rankings.json" -Content $rankingsJson
    Write-JsonFile -Name "timeline.json" -Content $timelineJson
    Write-JsonFile -Name "export-session-json.json" -Content $exportedJson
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
    Write-Warning "host_is_windows=false: this result is not evidence for a native Windows host."
}

if ($status.runtime.capture_mode -ne "windows-host") {
    Write-Warning "capture_mode=$($status.runtime.capture_mode), expected windows-host."
}

if ($status.runtime.foreground_window_support -ne "native") {
    Write-Warning "foreground_window_support=$($status.runtime.foreground_window_support): foreground identity may be degraded."
}

Write-Host "Phase 2 evidence exported:"
Write-Host "SessionId : $SessionId"
Write-Host "OutputDir : $outputDir"
Write-Host ""
Write-Host "Summary:"
Get-Content -LiteralPath $summaryPath | ForEach-Object { Write-Host "  $_" }
Write-Host ""
Write-Host "Files:"
$written + $summaryPath | ForEach-Object { Write-Host "  $_" }
