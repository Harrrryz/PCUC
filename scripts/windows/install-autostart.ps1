[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

# 从源码安装到本机，用的是和别人一样的安装包。卸载在 Windows 的“已安装的应用”里。
$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw "Run this from an administrator terminal."
}

& (Join-Path $PSScriptRoot "build-installer.ps1")

$bundleDir = Join-Path $PSScriptRoot "..\..\apps\desktop\src-tauri\target\release\bundle\nsis"
$installer = Get-ChildItem (Join-Path $bundleDir "*-setup.exe") | Sort-Object LastWriteTime | Select-Object -Last 1
$setup = Start-Process $installer.FullName -ArgumentList "/S" -Wait -PassThru
if ($setup.ExitCode -ne 0) { throw "Installation failed ($($setup.ExitCode)). See $env:LOCALAPPDATA\PCUC\setup.log" }

Write-Host "Installed. Recording starts automatically after you sign in."
Write-Host "Open PCUC from the desktop or Start menu, or in a browser at http://127.0.0.1:18787"