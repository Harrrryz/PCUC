# PCUC

[English](README.md) | **简体中文**

PCUC 把电脑的温度、功耗、频率和软件活动记录在一起，帮你找出电脑为什么突然变热，也能看出 CPU 调校到底改变了什么。

![实时页面](doc/images/zh-CN/live.png)

## 功能

- 一直保留最近 24 小时的数据，出了问题可以回头看
- 标出快速升温的时刻，并列出当时变忙的软件
- 显示每个 CPU 核心的频率、温度、功耗和硬件错误
- 在 Ryzen 9000 桌面 CPU 上读取 Curve Optimizer 值，对比改动前后的录制
- 用 Cinebench R23 和 CoreCycler 测试稳定性
- 用你自己选的 AI 服务分析数据（可选）

PCUC 只读取数据，不会修改 BIOS、CPU 或风扇设置。

| 录制分析 | 调校 |
| --- | --- |
| ![录制分析](doc/images/zh-CN/analysis.png) | ![调校](doc/images/zh-CN/tuning.png) |

## 安装

目前还没有发布版本，需要用源码生成安装包。

需要 64 位 Windows、Rust、.NET 10 SDK 和 [Bun](https://bun.sh/)。

```powershell
git clone https://github.com/Harrrryz/PCUC.git
cd PCUC
.\scripts\windows\build-installer.ps1
```

然后运行 `apps/desktop/src-tauri/target/release/bundle/nsis` 里的安装包。它会一并安装 [PawnIO](https://pawnio.eu/) 驱动，读取 CPU 传感器需要用到。

软件默认显示英文，在 Settings 里可以切换成中文。使用方法、工作原理和常见问题见[使用说明](doc/guide.zh-CN.md)。

## 支持的硬件

PCUC 针对 AMD Ryzen 桌面 CPU 和 NVIDIA 显卡开发，在 Ryzen 9 9900X + RTX 5070 Ti 上测试过。Intel CPU 的支持是实验性的，还没有在真机上测试过。笔记本和其他显卡还没有完整支持，部分数据可能没有。

## 隐私

数据保存在本机。只有向 AI 提问时才会发出相关数据，并且不包含窗口标题。

## 开发

| 目录 | 内容 |
| --- | --- |
| `apps/recorder-agent` | 后台录制器和本机接口（Rust） |
| `apps/hardware-probe` | 读取传感器（C#） |
| `apps/desktop` | 界面（Tauri、React） |

```powershell
cargo test --workspace
dotnet test apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj
cd apps/desktop; bun install; bun run test:run
```

另见[接口文档（英文）](doc/api.md)。

## 致谢

使用了 [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor)、[PawnIO](https://pawnio.eu/) 和 [CoreCycler](https://github.com/sp00n/corecycler)。
