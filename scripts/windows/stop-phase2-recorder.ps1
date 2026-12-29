[CmdletBinding()]
param(
    [int]$ApiPort = 18787
)

$ErrorActionPreference = "Stop"
$apiBase = "http://127.0.0.1:$ApiPort"

function Test-RecorderApi {
    try {
        return (Invoke-RestMethod "$apiBase/health" -TimeoutSec 2).status -eq "ok"
    }
    catch {
        return $false
    }
}

if (-not (Test-RecorderApi)) {
    Write-Host "No recorder is running on port $ApiPort."
    exit 0
}

Invoke-RestMethod "$apiBase/shutdown" -Method Post | Out-Null
$deadline = (Get-Date).AddSeconds(20)
while (Test-RecorderApi) {
    if ((Get-Date) -gt $deadline) { throw "The recorder did not stop within 20 seconds." }
    Start-Sleep -Milliseconds 300
}
Write-Host "The recorder has stopped."
