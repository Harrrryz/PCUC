# PCUC

[English](README.md)

在 Windows 上记录电脑的温度、功耗和每个软件的占用，帮你找出电脑为什么突然变热，也能帮你调校每个 CPU 核心。

界面有英文和简体中文，默认英文，在 Settings 里的 Language 切换。

![实时页面](doc/images/zh-CN/live.png)

## 能做什么

- **找升温原因**：温度突然升高时，列出当时哪些软件变忙了。最近 24 小时一直有记录，不用提前打开。
- **分析一段录制**：看每个核心的频率分布，以及卡在功耗、电流还是温度上限。可以对比两次录制，也可以导出报告。
- **测试稳定性**：调用 Cinebench R23 测多核，用 CoreCycler 逐个核心测试，记录哪个核心出错。
- **看降压效果**：在 Ryzen 9000 桌面 CPU 上自动读取每个核心的 CO（Curve Optimizer）值。其他 Ryzen 可以手动填写。
- **问 AI（可选）**：填上自己的 API Key，就能让 AI 根据这台电脑的数据回答问题，包括风扇怎么调。支持 DeepSeek 等兼容 OpenAI 接口的服务。

PCUC 只读取数据，不会修改 BIOS、CPU 或风扇设置。

| 录制分析 | 调校 |
| --- | --- |
| ![录制分析](doc/images/zh-CN/analysis.png) | ![调校](doc/images/zh-CN/tuning.png) |

## 安装

需要 64 位 Windows，并用管理员帐户登录。

1. 从 [Releases](https://github.com/Harrrryz/PCUC/releases) 下载 `PCUC_<版本>_x64-setup.exe`，双击打开。
2. 安装包没有代码签名，Windows 可能提示“已保护你的电脑”。点“更多信息 → 仍要运行”。
3. 选择安装语言，按提示装完，从桌面打开 PCUC。第一次打开会检查能不能读到硬件数据，缺驱动时可以直接安装。

以后登录 Windows 会自动在后台记录。更新时直接安装新版本，录制会保留。

### 会装什么

- [PawnIO](https://pawnio.eu/) 驱动：用来读取 CPU 温度和功耗，已经装过就跳过。
- AMD Ryzen Master Monitoring SDK：**可选，不包含在安装包里**。没有它，AMD 电脑读不到功耗上限和每个核心的温度。检查页有官网下载按钮。

### 卸载

在 Windows 设置的“已安装的应用”里卸载。录制和 PawnIO 驱动会保留；不需要录制的话，删除 `%LOCALAPPDATA%\PCUC` 文件夹。

## 支持的电脑

目前针对 AMD Ryzen 桌面 CPU 和 NVIDIA 显卡开发，在 Ryzen 9 9900X + RTX 5070 Ti 上完整测试过。

以下还没有做适配：

- **Intel CPU**：只有基本的温度、功耗和软件占用，每个核心的数据和功耗上限还不支持。
- **AMD 和 Intel 显卡**：只有通用读取，部分数据可能没有。
- **笔记本**：没有专门处理电池供电和厂商的功耗模式。

## 隐私

数据只保存在这台电脑上，不会上传。只有填写了 API Key 并向 AI 提问时，相关数据才会发给你选择的 AI 服务，其中包括软件名称，不包括窗口标题。

## 开发

| 目录 | 内容 |
| --- | --- |
| `apps/recorder-agent` | 后台录制器和本机接口，Rust + SQLite |
| `apps/hardware-probe` | 读取硬件数据，C# / .NET 10 |
| `apps/desktop` | 界面，Tauri 2 + React + TypeScript |
| `crates/contracts` | 录制器和探针共用的数据格式 |
| `installer` | 安装包 |

需要 Rust、.NET 10 SDK 和 Bun。

```powershell
# 测试
cargo test --workspace
dotnet test apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj
cd apps/desktop; bun install; bun run test:run

# 生成安装包
.\scripts\windows\build-installer.ps1

# 生成并安装到本机（管理员终端）
.\scripts\windows\install-autostart.ps1
```

接口说明见 [doc/api.md](doc/api.md)，其他文档见 [doc/README.md](doc/README.md)。
