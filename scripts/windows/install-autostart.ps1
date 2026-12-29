[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

# 从源码安装到本机，用的是和别人一样的安装包。卸载在 Windows 的“已安装的应用”里。
$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw "请在管理员终端里运行。"
}

& (Join-Path $PSScriptRoot "build-installer.ps1")

$bundleDir = Join-Path $PSScriptRoot "..\..\apps\desktop\src-tauri\target\release\bundle\nsis"
$installer = Get-ChildItem (Join-Path $bundleDir "*-setup.exe") | Sort-Object LastWriteTime | Select-Object -Last 1
$setup = Start-Process $installer.FullName -ArgumentList "/S" -Wait -PassThru
if ($setup.ExitCode -ne 0) { throw "安装失败（$($setup.ExitCode)），原因见 $env:LOCALAPPDATA\PCUC\setup.log" }

Write-Host "已安装，登录后会自动开始记录。"
Write-Host "打开：桌面或开始菜单里的 PCUC，也可以用浏览器访问 http://127.0.0.1:18787"