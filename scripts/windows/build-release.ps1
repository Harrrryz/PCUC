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
    if ($LASTEXITCODE -ne 0) { throw "录制器编译失败" }

    & dotnet publish "apps/hardware-probe/PCUCHardwareProbe.csproj" -c Release -r win-x64 --self-contained true -o (Join-Path $releaseDir "hardware-probe")
    if ($LASTEXITCODE -ne 0) { throw "硬件探针发布失败" }

    & bun install --cwd "apps/desktop" --frozen-lockfile
    if ($LASTEXITCODE -ne 0) { throw "界面依赖安装失败" }
    Push-Location "apps/desktop"
    try {
        & bun --bun x vite build
        if ($LASTEXITCODE -ne 0) { throw "界面编译失败" }
        # 界面已经编译好，这里只编译桌面窗口。
        & cargo build --release --manifest-path "src-tauri/Cargo.toml" --features tauri/custom-protocol
        if ($LASTEXITCODE -ne 0) { throw "桌面窗口编译失败" }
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

Write-Host "已生成：$releaseDir"
Write-Host "目标电脑仍需安装 AMD Ryzen Master Monitoring SDK 和 PawnIO 驱动，并以管理员身份运行。"
