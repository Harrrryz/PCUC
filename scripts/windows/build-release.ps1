[CmdletBinding()]
param(
    [string]$OutputDir = "target/pcuc-release"
)

$ErrorActionPreference = "Stop"

# 生成不依赖 Rust 和 .NET SDK 的发布目录，录制器会自动使用同目录下的探针。
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\.."))
$releaseDir = Join-Path $repoRoot $OutputDir

Push-Location $repoRoot
try {
    & cargo build --release -p recorder-agent
    if ($LASTEXITCODE -ne 0) { throw "Building the recorder failed" }

    & dotnet publish "apps/hardware-probe/PCUCHardwareProbe.csproj" -c Release -r win-x64 --self-contained true -o (Join-Path $releaseDir "hardware-probe")
    if ($LASTEXITCODE -ne 0) { throw "Publishing the hardware probe failed" }

    & bun install --cwd "apps/desktop" --frozen-lockfile
    if ($LASTEXITCODE -ne 0) { throw "Installing the interface dependencies failed" }
    Push-Location "apps/desktop"
    try {
        & bun --bun x vite build
        if ($LASTEXITCODE -ne 0) { throw "Building the interface failed" }
        # 界面已经编译好，这里只编译桌面窗口。
        & cargo build --release --manifest-path "src-tauri/Cargo.toml" --features tauri/custom-protocol
        if ($LASTEXITCODE -ne 0) { throw "Building the desktop window failed" }
    }
    finally {
        Pop-Location
    }
    $webDir = Join-Path $releaseDir "web"
    if (Test-Path -LiteralPath $webDir) { Remove-Item -LiteralPath $webDir -Recurse -Force }
    Copy-Item -LiteralPath "apps/desktop/dist" -Destination $webDir -Recurse

    Copy-Item -LiteralPath "target/release/recorder-agent.exe" -Destination $releaseDir -Force
    Copy-Item -LiteralPath "apps/desktop/src-tauri/target/release/pcuc-desktop.exe" -Destination (Join-Path $releaseDir "PCUC.exe") -Force
}
finally {
    Pop-Location
}

Write-Host "Built: $releaseDir"
