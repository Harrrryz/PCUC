# PCUC 依赖与外部软件追踪

状态：维护中  
更新时间：2026-04-17

## 1. 文档目标

这份文档只追踪两类内容：

1. 仓库当前已经落代码的依赖
2. 项目运行或验证时需要额外安装、下载或确认的外部软件

为避免混淆，本文明确区分：

- 已落代码：当前仓库 manifest 或源码已经直接引用
- 外部运行时：代码依赖，但不由 Cargo / NuGet 自动恢复
- 规划依赖：仅出现在产品文档中，当前仓库还未落代码

## 2. 当前仓库已落代码依赖

### 2.1 Rust Workspace

| 位置 | 依赖 | 版本 / 说明 | 用途 |
| --- | --- | --- | --- |
| `Cargo.toml` | workspace | `crates/contracts`、`apps/recorder-agent` | Rust workspace 根清单 |
| `crates/contracts/Cargo.toml` | `chrono` | `0.4` + `serde` | 时间字段序列化 |
| `crates/contracts/Cargo.toml` | `serde` | `1` + `derive` | 共享契约序列化 |
| `crates/contracts/Cargo.toml` | `serde_json` | `1` | JSON 契约测试 / 序列化 |
| `crates/contracts/Cargo.toml` | `uuid` | `1` + `serde` + `v4` | session / entity id |
| `apps/recorder-agent/Cargo.toml` | `anyhow` | `1` | 错误传播 |
| `apps/recorder-agent/Cargo.toml` | `axum` | `0.7` | 本地 HTTP API |
| `apps/recorder-agent/Cargo.toml` | `chrono` | `0.4` + `serde` | 时间处理 |
| `apps/recorder-agent/Cargo.toml` | `pcuc-contracts` | path 依赖 | 共享契约 |
| `apps/recorder-agent/Cargo.toml` | `rusqlite` | `0.31` + `bundled` | SQLite 持久化；当前不需要额外安装 SQLite |
| `apps/recorder-agent/Cargo.toml` | `serde` | `1` + `derive` | API / 数据模型序列化 |
| `apps/recorder-agent/Cargo.toml` | `serde_json` | `1` | JSON 处理 |
| `apps/recorder-agent/Cargo.toml` | `sysinfo` | `0.30` | 进程信息采样 |
| `apps/recorder-agent/Cargo.toml` | `tokio` | `1` + `full` | 异步运行时 |
| `apps/recorder-agent/Cargo.toml` | `uuid` | `1` + `v4` | 会话 ID |
| `apps/recorder-agent/Cargo.toml` | `windows` | `0.58` | 仅 Windows：窗口切换等 Win32 API |
| `apps/recorder-agent/Cargo.toml` | `tempfile` | `3` | 测试依赖 |
| `apps/recorder-agent/Cargo.toml` | `tower` | `0.5` + `util` | API smoke test 依赖 |

### 2.2 C# Sidecar 与测试

| 位置 | 依赖 | 版本 / 说明 | 用途 |
| --- | --- | --- | --- |
| `apps/hardware-probe/PCUCHardwareProbe.csproj` | `LibreHardwareMonitorLib` | Windows: `0.9.6` | 默认硬件探针 |
| `apps/hardware-probe/PCUCHardwareProbe.csproj` | `LibreHardwareMonitorLib` | 非 Windows: `0.9.4` | 非 Windows 开发宿主兼容；`0.9.6` NuGet 当前只带 Windows 运行时资产 |
| `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj` | `Microsoft.NET.Test.Sdk` | `17.13.0` | C# 测试运行器 |
| `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj` | `xunit` | `2.9.3` | 单元测试框架 |
| `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj` | `xunit.runner.visualstudio` | `3.1.1` | 测试运行集成 |

### 2.3 当前实现与产品文档的偏差

以下技术项已经出现在产品文档里，但当前仓库还没有真正落代码，不应误记为“当前必须安装”：

| 技术项 | 来源 | 当前状态 |
| --- | --- | --- |
| `sqlx` | `doc/product/tech-stack.md` | 当前 recorder 实现实际使用的是 `rusqlite` |
| `tracing` | `doc/product/tech-stack.md` | 还未落代码 |
| `Serilog` | `doc/product/tech-stack.md` | 还未落代码 |
| `Tauri 2` / `React 19` / `TypeScript` / `Vite` / `Zustand` / `TanStack Query` / `ECharts` / `Playwright` | `doc/product/tech-stack.md` | 当前仓库还没有桌面 UI / 前端工程 |

## 3. 外部软件 / 运行时 / 手动下载项

### 3.1 开发与构建环境

| 项目 | 当前状态 | 是否必须 | 说明 |
| --- | --- | --- | --- |
| Rust `1.95.0` / Cargo `1.95.0` | 当前验证环境已安装 | 构建 recorder 必需 | 用于 `cargo test` / `cargo run` / `cargo build` |
| `.NET SDK 10.0.202` | 当前验证环境已安装 | 构建 / 测试 sidecar 必需 | 用于 `dotnet test` / `dotnet run` / `dotnet publish` |
| `.NET 10 Runtime` | 需与发布方式一起看 | 运行 framework-dependent sidecar 时必需 | 当前 `PCUCHardwareProbe.csproj` 没有配置 self-contained 发布 |
| Windows 10 / 11 64-bit | 当前产品范围内默认前提 | 运行实际采集链路必需 | Rust recorder 的 Windows 事件采集与 C# sidecar 官方 provider 都围绕 Windows 主机验证 |
| WSL2 Ubuntu 22.04 | 当前开发环境已使用 | 非产品运行必需 | 仅作为开发 / 调试环境，不是产品运行前提 |

### 3.2 GPU / CPU 官方 provider 的外部运行时

| 项目 | 代码依赖形态 | 当前机器是否需要 | 当前状态 / 备注 |
| --- | --- | --- | --- |
| NVIDIA 驱动自带 `NVML` | `NvidiaNvmlPowerMetricProvider` 通过 `nvml` 动态库调用 | 需要 | 当前机器已确认存在 `C:\Windows\System32\nvml.dll`，并已完成 `gpu.package.power` 官方闭环 |
| AMD Ryzen Master Monitoring SDK `3.0.1.4971` | `AmdRyzenMasterPowerMetricProvider` 通过 `Platform.dll` / `Device.dll` 访问；CSV 仅做 fallback | 需要 | 当前机器 AMD CPU 官方功耗已通过该 SDK 闭环；当前运行边界按管理员 sidecar 处理；用户侧目标是不再手动下载 |
| AMD Ryzen Master Monitoring SDK 二阶段安装资产 | `Platform.dll`、`Device.dll`、`AMDRyzenMasterDriver.sys`、sample app、header、lib | 需要 | 当前机器已确认真正 SDK 资产目录为 `C:\Program Files\AMD\RyzenMasterMonitoringSDK` |
| `AMDRyzenMasterDriverV31` 驱动服务 | 由 Ryzen Master SDK sample app / 安装链注册 | 需要 | 当前机器已注册并处于 `Running` |
| AMD `ADLX` 运行时 | `AmdAdlxPowerMetricProvider` 直接 `DllImport("amdadlx64")` | 当前机器不需要 | 仅 AMD GPU 机器需要；当前代码已依赖 `amdadlx64`，但本机为 NVIDIA GPU，尚未做 AMD GPU 宿主验证 |

### 3.3 当前需要额外获取或确认的软件

| 项目 | 获取方式 | 当前优先级 | 备注 |
| --- | --- | --- | --- |
| AMD Ryzen Master Monitoring SDK bundled 安装资产 | 产品发布包内置；开发验证阶段当前仍来自 AMD 官方下载页 | 高 | 代码已落 `hardware-probe --check-amd-sdk` / `--bootstrap-amd-sdk` 与 `recorder-agent` 启动前 ensure；目标是终端用户不再手动下载。发布包需包含 `vendor/amd/ryzen-master-sdk/Qt_Dependancies/Setup.exe` 或通过 `PCUC_RYZEN_MASTER_BUNDLED_ASSET_ROOT` 指向等价目录 |
| NVIDIA 显卡驱动（含 NVML） | NVIDIA 官方驱动安装 | 高 | 对 NVIDIA GPU 官方功耗路径必需；当前机已满足 |
| AMD GPU 相关 ADLX 运行时 | 待 AMD GPU 机器验证时确认 | 中 | 当前仓库代码已对 `amdadlx64` 建接口，但获取 / 安装流程尚未在本机冻结 |

## 4. 当前机器的已安装外部软件快照

以下内容来自当前仓库文档和实机验证，不代表所有用户默认都已具备：

| 项目 | 当前机器状态 |
| --- | --- |
| Rust | 已安装 `1.95.0` |
| Cargo | 已安装 `1.95.0` |
| `.NET SDK` | 已安装 `10.0.202` |
| `LibreHardwareMonitorLib` | 由 NuGet 自动恢复，无需手工安装 |
| NVIDIA `NVML` | 已存在 `C:\Windows\System32\nvml.dll` |
| AMD Ryzen Master Monitoring SDK | 已安装 `3.0.1.4971` |
| AMD Ryzen Master 驱动服务 | `AMDRyzenMasterDriverV31 = Running` |

## 5. 维护规则

以后只要发生下面任一情况，就要同步更新本文档：

1. 新增或升级 Cargo / NuGet 依赖
2. 新增必须手工安装的外部软件、SDK、驱动或运行时
3. 某个外部依赖从“规划”变成“当前代码已引用”
4. 某个依赖只在特定机型需要，且验证结论发生变化

推荐同步更新点：

- 代码 manifest 变更时，更新本文档第 2 节
- 实机验证新增外部软件前置条件时，更新本文档第 3 节
- 当前机器验证状态变化时，更新本文档第 4 节
