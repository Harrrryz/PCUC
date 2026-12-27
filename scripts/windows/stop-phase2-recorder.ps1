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
    Write-Host "端口 $ApiPort 上没有正在运行的录制器。"
    exit 0
}

Invoke-RestMethod "$apiBase/shutdown" -Method Post | Out-Null
$deadline = (Get-Date).AddSeconds(20)
while (Test-RecorderApi) {
    if ((Get-Date) -gt $deadline) { throw "录制器没有在 20 秒内停止。" }
    Start-Sleep -Milliseconds 300
}
Write-Host "录制器已正常停止。"
