[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

# 生成安装包：别人的电脑双击就能装，不需要任何开发工具。
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\.."))
$releaseDir = Join-Path $repoRoot "target/pcuc-release"
$desktopDir = Join-Path $repoRoot "apps/desktop"

# 作者允许原样分发官方安装程序：https://github.com/namazso/PawnIO.Setup/issues/13
$pawnioUrl = "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe"
$pawnioHash = "1F519A22E47187F70A1379A48CA604981C4FCF694F4E65B734AAA74A9FBA3032"

& (Join-Path $PSScriptRoot "build-release.ps1")

$pawnio = Join-Path $releaseDir "drivers/PawnIO_setup.exe"
if (-not (Test-Path -LiteralPath $pawnio)) {
    New-Item -ItemType Directory -Path (Split-Path -Parent $pawnio) -Force | Out-Null
    Invoke-WebRequest $pawnioUrl -OutFile $pawnio -UseBasicParsing
}
if ((Get-FileHash -LiteralPath $pawnio -Algorithm SHA256).Hash -ne $pawnioHash) {
    Remove-Item -LiteralPath $pawnio
    throw "The PawnIO installer has the wrong checksum and was deleted."
}

Push-Location $desktopDir
try {
    # 打包工具按安装后的名称找主程序。
    Copy-Item "src-tauri/target/release/pcuc-desktop.exe" "src-tauri/target/release/PCUC.exe" -Force
    & "node_modules/.bin/tauri.exe" bundle --bundles nsis --config (Join-Path $repoRoot "installer/tauri.conf.json")
    if ($LASTEXITCODE -ne 0) { throw "Building the installer failed" }
}
finally {
    Pop-Location
}

$installer = Get-ChildItem (Join-Path $desktopDir "src-tauri/target/release/bundle/nsis/*-setup.exe") |
    Sort-Object LastWriteTime | Select-Object -Last 1
Write-Host "Installer: $($installer.FullName)"