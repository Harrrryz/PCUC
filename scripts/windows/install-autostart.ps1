[CmdletBinding()]
param(
    [string]$DbPath = ".artifacts/phase2-windows.sqlite",
    [int]$ApiPort = 18787,
    [string]$TuningProfile = ".artifacts/tuning-profile.json",
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"

$taskName = "PCUC Live Recorder"
# 程序以管理员权限自动运行，因此放在只有管理员能修改的目录，不直接运行仓库里的文件。
$installDir = Join-Path $env:ProgramFiles "PCUC"
$shortcuts = "Desktop", "Programs" | ForEach-Object { Join-Path ([Environment]::GetFolderPath($_)) "PCUC.lnk" }
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\.."))

$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw "请在管理员终端里运行。"
}

function Stop-InstalledRecorder {
    & (Join-Path $PSScriptRoot "stop-phase2-recorder.ps1") -ApiPort $ApiPort
    Get-Process recorder-agent -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -like "$installDir\*" } |
        ForEach-Object { $_.WaitForExit(10000) | Out-Null }
    # 正在使用的窗口，以及录制器崩溃后留下的探针，都会占用程序文件。
    Get-Process PCUC, PCUCHardwareProbe -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -like "$installDir\*" } |
        ForEach-Object {
            Stop-Process -InputObject $_ -Force
            # 等它完全退出，否则接下来删不掉程序文件。
            $_.WaitForExit(10000) | Out-Null
        }
}

if ($Uninstall) {
    Stop-InstalledRecorder
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $installDir) {
        Remove-Item -LiteralPath $installDir -Recurse -Force
    }
    $shortcuts | Where-Object { Test-Path -LiteralPath $_ } | Remove-Item -Force
    Write-Host "已取消自动运行并删除程序，录制数据保留不变。"
    exit 0
}

$releaseDir = Join-Path $repoRoot "target/pcuc-release"
& (Join-Path $PSScriptRoot "build-release.ps1")

Stop-InstalledRecorder
if (Test-Path -LiteralPath $installDir) {
    Remove-Item -LiteralPath $installDir -Recurse -Force
}
Copy-Item -LiteralPath $releaseDir -Destination $installDir -Recurse

$shell = New-Object -ComObject WScript.Shell
foreach ($path in $shortcuts) {
    $shortcut = $shell.CreateShortcut($path)
    $shortcut.TargetPath = Join-Path $installDir "PCUC.exe"
    $shortcut.WorkingDirectory = $installDir
    $shortcut.Save()
}

$dbFullPath = [System.IO.Path]::GetFullPath((Join-Path $repoRoot $DbPath))
$tuningFullPath = [System.IO.Path]::GetFullPath((Join-Path $repoRoot $TuningProfile))
New-Item -ItemType Directory -Path (Split-Path -Parent $dbFullPath) -Force | Out-Null

$recorderArgs = "--db-path `"$dbFullPath`" --api-port $ApiPort"
if (Test-Path -LiteralPath $tuningFullPath) {
    $recorderArgs += " --tuning-profile `"$tuningFullPath`""
}

$userId = [Security.Principal.WindowsIdentity]::GetCurrent().Name
# conhost --headless 让控制台程序在后台运行，不显示窗口。
$action = New-ScheduledTaskAction -Execute "$env:SystemRoot\System32\conhost.exe" `
    -Argument "--headless `"$installDir\recorder-agent.exe`" $recorderArgs" -WorkingDirectory $installDir
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $userId
$taskPrincipal = New-ScheduledTaskPrincipal -UserId $userId -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) `
    -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Principal $taskPrincipal -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskName $taskName

$deadline = (Get-Date).AddSeconds(60)
while ($true) {
    try {
        if ((Invoke-RestMethod "http://127.0.0.1:$ApiPort/health" -TimeoutSec 2).status -eq "ok") { break }
    }
    catch {
        if ((Get-Date) -gt $deadline) { throw "已安装，但程序没有启动；请确认电脑已登录桌面。" }
        Start-Sleep -Milliseconds 500
    }
}

Write-Host "已安装，登录后会自动开始记录。"
Write-Host "打开：桌面或开始菜单里的 PCUC，也可以用浏览器访问 http://127.0.0.1:$ApiPort"
Write-Host "取消：.\scripts\windows\install-autostart.ps1 -Uninstall"
