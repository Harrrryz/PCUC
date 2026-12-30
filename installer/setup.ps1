# 随 PCUC 一起安装，由安装程序调用：安装驱动、登记开机自动运行，或者停止和取消。
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet("Install", "Stop", "Uninstall")]
    [string]$Action
)

$ErrorActionPreference = "Stop"
# 从 PowerShell 7 启动时会带上它的模块目录，Windows 自带的 PowerShell 用不了。
$env:PSModulePath = [Environment]::GetEnvironmentVariable("PSModulePath", "Machine")

$taskName = "PCUC Live Recorder"
$apiBase = "http://127.0.0.1:18787"
$dataDir = Join-Path $env:LOCALAPPDATA "PCUC"

function Test-Recorder {
    try { return (Invoke-RestMethod "$apiBase/health" -TimeoutSec 2).status -eq "ok" }
    catch { return $false }
}

function Get-InstalledProcess([string[]]$Name) {
    Get-Process $Name -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$PSScriptRoot\*" }
}

function Stop-Recorder {
    # 先请它正常结束，保存正在进行的录制；等不到再强制关闭。
    if (Get-InstalledProcess "recorder-agent") {
        try { Invoke-RestMethod "$apiBase/shutdown" -Method Post -TimeoutSec 5 | Out-Null } catch {}
    }
    Get-InstalledProcess "recorder-agent" | ForEach-Object { $_.WaitForExit(20000) | Out-Null }
    # 占用程序文件的都要退出，否则换不了新版本。
    Get-InstalledProcess "recorder-agent", "PCUCHardwareProbe" | ForEach-Object {
        Stop-Process -InputObject $_ -Force
        $_.WaitForExit(10000) | Out-Null
    }
}

function Install-Driver {
    # 已经有的不动，别的软件可能也在用。
    if (Test-Path -LiteralPath (Join-Path $env:ProgramFiles "PawnIO\PawnIO.sys")) { return }
    $setup = Start-Process (Join-Path $PSScriptRoot "drivers\PawnIO_setup.exe") -ArgumentList "-install", "-silent" -Wait -PassThru
    # 装不上不影响其他功能，软件里可以再试。
    if ($setup.ExitCode -notin 0, 3010) { Write-Output "PawnIO installation failed / PawnIO 安装失败: $($setup.ExitCode)" }
}

function Register-Recorder {
    $userId = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    $desktopUser = (Get-CimInstance Win32_ComputerSystem).UserName
    if ($desktopUser -and $desktopUser -ne $userId) {
        throw "$desktopUser is signed in but is not an administrator. Sign in with an administrator account and install again. / 现在登录的 $desktopUser 不是管理员。请登录管理员帐户后再安装。"
    }
    New-Item -ItemType Directory -Path $dataDir -Force | Out-Null

    # conhost --headless 让控制台程序在后台运行，不显示窗口。
    $arguments = "--headless `"$PSScriptRoot\recorder-agent.exe`" --db-path `"$dataDir\pcuc.sqlite`""
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User $userId
    # 更新时保留用户在设置里关掉的开机自动运行。
    $existing = Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
    if ($existing -and $existing.Triggers -and -not $existing.Triggers[0].Enabled) { $trigger.Enabled = $false }
    $task = @{
        TaskName  = $taskName
        Action    = New-ScheduledTaskAction -Execute "$env:SystemRoot\System32\conhost.exe" -Argument $arguments -WorkingDirectory $PSScriptRoot
        Trigger   = $trigger
        Principal = New-ScheduledTaskPrincipal -UserId $userId -LogonType Interactive -RunLevel Highest
        Settings  = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
            -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) `
            -MultipleInstances IgnoreNew
    }
    Register-ScheduledTask @task -Force | Out-Null
    Start-ScheduledTask -TaskName $taskName

    $deadline = (Get-Date).AddSeconds(60)
    while (-not (Test-Recorder)) {
        if ((Get-Date) -gt $deadline) { throw "The recorder did not start. / 录制器没有启动。" }
        Start-Sleep -Milliseconds 500
    }
}

try {
    switch ($Action) {
        "Stop" { Stop-Recorder }
        "Install" {
            Install-Driver
            Register-Recorder
        }
        "Uninstall" {
            Stop-Recorder
            Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
        }
    }
}
catch {
    Write-Output "$_"
    New-Item -ItemType Directory -Path $dataDir -Force | Out-Null
    "$(Get-Date -Format s) $Action $_" | Out-File (Join-Path $dataDir "setup.log") -Append -Encoding utf8
    exit 1
}