# Phase 0 Decision Gate Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 验证 `Rust 主录制器 + C# 硬件 sidecar` 在当前 Windows 机器上的最小主链路是否成立，并产出可以支撑 Phase 1 的技术结论。

**Architecture:** Phase 0 只做默认链路。`Rust recorder-agent` 负责 session、事件采集、sidecar 协调、SQLite 落库和最小本地 API；`C# hardware-probe` 负责通过 `LibreHardwareMonitorLib` 读取硬件指标并用 `NDJSON over stdout` 输出；两者通过子进程 `stdio` 通信。

**Tech Stack:** Rust, Tokio, Axum, rusqlite, sysinfo, windows-rs, C#/.NET 10, LibreHardwareMonitorLib, xUnit

---

> **执行约束**
>
> 1. 当前仓库工作区不是 git 仓库，本计划不包含 `git commit` 步骤。
> 2. 你没有要求多 agent 并行实现，所以默认按单会话执行。
> 3. Phase 0 不做 UI、不做 `ActivityWatch`/`HWiNFO` 适配器、不做 AI。
> 4. PoC 代码必须直接落在正式目录，不允许散落在临时脚本路径。

> **当前目录说明（2026-04-17）**
>
> 本文保留了 Phase 0 编写时的原始文件路径，用来反映当时的执行上下文。当前仓库代码目录后来按功能重组过，查现行代码时请优先使用下面这些新路径：
>
> - `apps/hardware-probe/Services/MetricKeyNormalizer.cs` -> `apps/hardware-probe/Services/Normalization/MetricKeyNormalizer.cs`
> - `apps/hardware-probe/Services/HardwareReader.cs` -> `apps/hardware-probe/Services/Reading/HardwareReader.cs`
> - `apps/recorder-agent/src/app.rs` -> `apps/recorder-agent/src/app/mod.rs`
> - `apps/recorder-agent/src/models.rs` -> `apps/recorder-agent/src/session/models.rs`
> - `apps/recorder-agent/src/probe_client.rs` -> `apps/recorder-agent/src/probe/client.rs`
> - `apps/recorder-agent/src/storage.rs` -> `apps/recorder-agent/src/session/storage.rs`
> - `apps/recorder-agent/src/api.rs` -> `apps/recorder-agent/src/api/mod.rs`
> - `apps/recorder-agent/tests/process_diff.rs` -> `apps/recorder-agent/tests/events/process_diff.rs`
> - `apps/recorder-agent/tests/probe_ingest.rs` -> `apps/recorder-agent/tests/probe/ingest.rs`
> - `apps/recorder-agent/tests/sqlite_persistence.rs` -> `apps/recorder-agent/tests/session/sqlite_persistence.rs`
> - `apps/recorder-agent/tests/api_smoke.rs` -> `apps/recorder-agent/tests/api/smoke.rs`

## Planned File Structure

在开始任务前，先锁定本阶段要出现的文件和职责：

- `Cargo.toml`
  - Rust workspace 根配置，收纳 `apps/recorder-agent` 与 `crates/contracts`
- `crates/contracts/Cargo.toml`
  - Rust 共享契约 crate 清单
- `crates/contracts/src/lib.rs`
  - 共享类型：`MetricSample`、`ProbeEnvelope`、`EventRecord`、`SessionSummary`
- `crates/contracts/tests/contract_roundtrip.rs`
  - 契约序列化/反序列化测试
- `apps/hardware-probe/PCUCHardwareProbe.csproj`
  - C# sidecar 主工程
- `apps/hardware-probe/Program.cs`
  - `--once` / `--interval-ms` 入口，输出 NDJSON
- `apps/hardware-probe/Models/ProbeEnvelope.cs`
  - 与 Rust 对齐的 sidecar 输出模型
- `apps/hardware-probe/Services/MetricKeyNormalizer.cs`
  - 机器传感器名称到规范指标键名的映射
- `apps/hardware-probe/Services/HardwareReader.cs`
  - `LibreHardwareMonitor` 读取逻辑
- `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj`
  - C# sidecar 单元测试工程
- `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/MetricKeyNormalizerTests.cs`
  - 指标归一化测试
- `apps/recorder-agent/Cargo.toml`
  - Rust recorder 工程依赖
- `apps/recorder-agent/src/main.rs`
  - 进程入口
- `apps/recorder-agent/src/lib.rs`
  - 导出 recorder 模块，供集成测试引用
- `apps/recorder-agent/src/app.rs`
  - 应用装配、任务启动、生命周期管理
- `apps/recorder-agent/src/config.rs`
  - CLI 参数和运行时配置
- `apps/recorder-agent/src/models.rs`
  - recorder 内部事件/会话模型
- `apps/recorder-agent/src/events/mod.rs`
  - 事件子模块导出
- `apps/recorder-agent/src/events/process_diff.rs`
  - 基于快照差异的进程启动/退出检测
- `apps/recorder-agent/src/events/process_watcher.rs`
  - 进程轮询采集
- `apps/recorder-agent/src/events/window_watcher.rs`
  - 前台窗口轮询采集
- `apps/recorder-agent/src/probe_client.rs`
  - sidecar 子进程启动、NDJSON 解析、样本接入
- `apps/recorder-agent/src/db.rs`
  - SQLite 连接与迁移
- `apps/recorder-agent/src/storage.rs`
  - session、event、metric_sample 写入与查询
- `apps/recorder-agent/src/api.rs`
  - `Axum` 最小本地 API
- `apps/recorder-agent/migrations/0001_init.sql`
  - `sessions/events/metric_samples` 最小表结构
- `apps/recorder-agent/tests/process_diff.rs`
  - 进程差异逻辑测试
- `apps/recorder-agent/tests/probe_ingest.rs`
  - NDJSON 解析测试
- `apps/recorder-agent/tests/sqlite_persistence.rs`
  - SQLite 存取测试
- `apps/recorder-agent/tests/api_smoke.rs`
  - 本地 API 最小集成测试
- `doc/execution/phase-0/validation-report.md`
  - Phase 0 验证结果报告

## Milestone 1: 仓库骨架与共享契约

**Files:**
- Create: `Cargo.toml`
- Create: `crates/contracts/Cargo.toml`
- Create: `crates/contracts/src/lib.rs`
- Test: `crates/contracts/tests/contract_roundtrip.rs`
- Create: `apps/recorder-agent/Cargo.toml`
- Create: `apps/recorder-agent/src/lib.rs`
- Create: `apps/hardware-probe/PCUCHardwareProbe.csproj`

- [ ] **Step 1: 创建 Rust workspace 根清单**

```toml
[workspace]
members = [
  "crates/contracts",
  "apps/recorder-agent",
]
resolver = "2"
```

- [ ] **Step 2: 创建 contracts crate 清单**

```toml
[package]
name = "pcuc-contracts"
version = "0.1.0"
edition = "2021"

[dependencies]
chrono = { version = "0.4", features = ["serde"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
uuid = { version = "1", features = ["serde", "v4"] }

[dev-dependencies]
serde_json = "1"
```

- [ ] **Step 3: 写 contracts 的失败测试**

```rust
use pcuc_contracts::{MetricSample, ProbeEnvelope};

#[test]
fn metric_sample_roundtrip() {
    let envelope = ProbeEnvelope {
        timestamp_utc: "2026-04-16T20:00:00Z".into(),
        source: "hardware-probe".into(),
        samples: vec![MetricSample {
            key: "cpu.package.temp".into(),
            value: 67.5,
            unit: "C".into(),
        }],
    };

    let json = serde_json::to_string(&envelope).unwrap();
    assert!(json.contains("\"hardware-probe\""));
    assert!(json.contains("\"cpu.package.temp\""));

    let decoded: ProbeEnvelope = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.samples[0].unit, "C");
}
```

- [ ] **Step 4: 运行测试，确认当前失败**

Run:

```bash
cargo test --manifest-path "crates/contracts/Cargo.toml" metric_sample_roundtrip -- --exact
```

Expected:

```text
error[E0432]: unresolved import `pcuc_contracts`
```

- [ ] **Step 5: 实现共享契约类型**

```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MetricSample {
    pub key: String,
    pub value: f64,
    pub unit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProbeEnvelope {
    pub timestamp_utc: String,
    pub source: String,
    pub samples: Vec<MetricSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum EventType {
    ProcessStarted,
    ProcessExited,
    ForegroundWindowChanged,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EventRecord {
    pub timestamp_utc: String,
    pub event_type: EventType,
    pub process_name: String,
    pub pid: u32,
    pub details: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionSummary {
    pub session_id: String,
    pub started_at_utc: String,
    pub ended_at_utc: Option<String>,
}
```

- [ ] **Step 6: 运行测试，确认通过**

Run:

```bash
cargo test --manifest-path "crates/contracts/Cargo.toml" metric_sample_roundtrip -- --exact
```

Expected:

```text
test metric_sample_roundtrip ... ok
```

- [ ] **Step 7: 创建 recorder-agent 清单**

```toml
[package]
name = "recorder-agent"
version = "0.1.0"
edition = "2021"

[dependencies]
anyhow = "1"
axum = "0.7"
chrono = { version = "0.4", features = ["serde"] }
pcuc-contracts = { path = "../../crates/contracts" }
rusqlite = { version = "0.31", features = ["bundled"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
sysinfo = "0.30"
tokio = { version = "1", features = ["full"] }
uuid = { version = "1", features = ["v4"] }
windows = { version = "0.58", features = [
  "Win32_Foundation",
  "Win32_UI_WindowsAndMessaging",
] }

[dev-dependencies]
tempfile = "3"
tower = { version = "0.5", features = ["util"] }
```

- [ ] **Step 8: 创建 recorder-agent 的 lib.rs 入口**

```rust
pub mod api;
pub mod app;
pub mod config;
pub mod db;
pub mod events;
pub mod models;
pub mod probe_client;
pub mod storage;
```

- [ ] **Step 9: 创建 hardware-probe 主工程清单**

```xml
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net10.0</TargetFramework>
    <Nullable>enable</Nullable>
    <ImplicitUsings>enable</ImplicitUsings>
  </PropertyGroup>

  <ItemGroup>
    <PackageReference Include="LibreHardwareMonitorLib" Version="0.9.4" />
  </ItemGroup>
</Project>
```

**Completion Criteria:**
- `cargo test` 能在 `crates/contracts` 通过
- workspace 根清单、Rust recorder 工程和 C# probe 工程都已存在
- 契约字段名已经冻结为当前版本，后续任务不得随意改名

## Milestone 2: C# Hardware Probe PoC

**Files:**
- Modify: `apps/hardware-probe/PCUCHardwareProbe.csproj`
- Create: `apps/hardware-probe/Models/ProbeEnvelope.cs`
- Create: `apps/hardware-probe/Services/MetricKeyNormalizer.cs`
- Create: `apps/hardware-probe/Services/HardwareReader.cs`
- Create: `apps/hardware-probe/Program.cs`
- Create: `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj`
- Test: `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/MetricKeyNormalizerTests.cs`

- [ ] **Step 1: 创建 C# 测试工程清单**

```xml
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net10.0</TargetFramework>
    <Nullable>enable</Nullable>
    <IsPackable>false</IsPackable>
  </PropertyGroup>

  <ItemGroup>
    <PackageReference Include="Microsoft.NET.Test.Sdk" Version="17.13.0" />
    <PackageReference Include="xunit" Version="2.9.3" />
    <PackageReference Include="xunit.runner.visualstudio" Version="3.1.1" />
  </ItemGroup>

  <ItemGroup>
    <ProjectReference Include="../../PCUCHardwareProbe.csproj" />
  </ItemGroup>
</Project>
```

- [ ] **Step 2: 写 metric key 归一化失败测试**

```csharp
using PCUCHardwareProbe.Services;
using Xunit;

namespace PCUCHardwareProbe.Tests;

public class MetricKeyNormalizerTests
{
    [Theory]
    [InlineData("CPU Package", "Temperature", "cpu.package.temp", "C")]
    [InlineData("Core Effective Clocks", "Clock", "cpu.effective_clock", "MHz")]
    [InlineData("GPU Core", "Load", "gpu.load", "Percent")]
    public void Maps_known_sensor_names(string sensorName, string sensorType, string expectedKey, string expectedUnit)
    {
        var result = MetricKeyNormalizer.Normalize(sensorName, sensorType);
        Assert.Equal(expectedKey, result.Key);
        Assert.Equal(expectedUnit, result.Unit);
    }
}
```

- [ ] **Step 3: 运行测试，确认当前失败**

Run:

```bash
dotnet test "apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj"
```

Expected:

```text
error CS0246: The type or namespace name 'MetricKeyNormalizer' could not be found
```

- [ ] **Step 4: 实现 ProbeEnvelope 和 MetricKeyNormalizer**

```csharp
using System.Text.Json.Serialization;

namespace PCUCHardwareProbe.Models;

public sealed record MetricSample(
    [property: JsonPropertyName("key")] string Key,
    [property: JsonPropertyName("value")] double Value,
    [property: JsonPropertyName("unit")] string Unit
);

public sealed record ProbeEnvelope(
    [property: JsonPropertyName("timestamp_utc")] string TimestampUtc,
    [property: JsonPropertyName("source")] string Source,
    [property: JsonPropertyName("samples")] IReadOnlyList<MetricSample> Samples
);
```

```csharp
namespace PCUCHardwareProbe.Services;

public static class MetricKeyNormalizer
{
    public static (string Key, string Unit) Normalize(string sensorName, string sensorType)
    {
        return (sensorName, sensorType) switch
        {
            ("CPU Package", "Temperature") => ("cpu.package.temp", "C"),
            ("Core Effective Clocks", "Clock") => ("cpu.effective_clock", "MHz"),
            ("GPU Core", "Load") => ("gpu.load", "Percent"),
            ("GPU Core", "Temperature") => ("gpu.core.temp", "C"),
            ("GPU Core", "Clock") => ("gpu.core.clock", "MHz"),
            _ => ($"raw.{sensorType.ToLowerInvariant()}.{sensorName.ToLowerInvariant().Replace(' ', '_')}", "Unknown")
        };
    }
}
```

- [ ] **Step 5: 运行测试，确认通过**

Run:

```bash
dotnet test "apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj"
```

Expected:

```text
Passed!  Total tests: 3
```

- [ ] **Step 6: 实现 HardwareReader**

```csharp
using LibreHardwareMonitor.Hardware;
using PCUCHardwareProbe.Models;

namespace PCUCHardwareProbe.Services;

public sealed class HardwareReader : IDisposable
{
    private readonly Computer _computer = new()
    {
        IsCpuEnabled = true,
        IsGpuEnabled = true,
        IsMemoryEnabled = true,
        IsMotherboardEnabled = true,
    };

    public HardwareReader()
    {
        _computer.Open();
    }

    public ProbeEnvelope ReadOnce()
    {
        var samples = new List<MetricSample>();

        foreach (var hardware in _computer.Hardware)
        {
            hardware.Update();
            foreach (var sensor in hardware.Sensors)
            {
                if (sensor.Value is null)
                    continue;

                var (key, unit) = MetricKeyNormalizer.Normalize(sensor.Name, sensor.SensorType.ToString());
                samples.Add(new MetricSample(key, sensor.Value.Value, unit));
            }
        }

        return new ProbeEnvelope(
            DateTimeOffset.UtcNow.ToString("O"),
            "hardware-probe",
            samples
        );
    }

    public void Dispose() => _computer.Close();
}
```

- [ ] **Step 7: 实现 sidecar 入口，支持 `--once` 和循环输出**

```csharp
using System.Text.Json;
using PCUCHardwareProbe.Services;

var once = args.Contains("--once");
var intervalIndex = Array.IndexOf(args, "--interval-ms");
var intervalMs = intervalIndex >= 0 && intervalIndex + 1 < args.Length
    ? int.Parse(args[intervalIndex + 1])
    : 1000;

using var reader = new HardwareReader();

if (once)
{
    Console.WriteLine(JsonSerializer.Serialize(reader.ReadOnce()));
    return;
}

while (true)
{
    Console.WriteLine(JsonSerializer.Serialize(reader.ReadOnce()));
    await Task.Delay(intervalMs);
}
```

- [ ] **Step 8: 手工运行 sidecar，确认当前机器能读到真实指标**

Run:

```bash
dotnet run --project "apps/hardware-probe/PCUCHardwareProbe.csproj" -- --once
```

Expected:

```text
{"timestamp_utc":"...","source":"hardware-probe","samples":[...]}
```

并确认输出里至少存在以下三类中的三项：
- CPU 温度
- CPU 频率
- GPU 温度或 GPU 利用率
- 功耗或电压相关指标

**Completion Criteria:**
- sidecar 可以在当前机器上启动
- 至少输出一条合法 NDJSON/JSON
- 已确认一组对当前机器真实有效的高价值指标

## Milestone 3: Rust Recorder PoC

**Files:**
- Create: `apps/recorder-agent/src/main.rs`
- Create: `apps/recorder-agent/src/lib.rs`
- Create: `apps/recorder-agent/src/app.rs`
- Create: `apps/recorder-agent/src/config.rs`
- Create: `apps/recorder-agent/src/models.rs`
- Create: `apps/recorder-agent/src/events/mod.rs`
- Create: `apps/recorder-agent/src/events/process_diff.rs`
- Create: `apps/recorder-agent/src/events/process_watcher.rs`
- Create: `apps/recorder-agent/src/events/window_watcher.rs`
- Test: `apps/recorder-agent/tests/process_diff.rs`

- [ ] **Step 1: 写进程差异失败测试**

```rust
use std::collections::BTreeMap;

use recorder_agent::events::process_diff::diff_processes;
use pcuc_contracts::EventType;

#[test]
fn process_diff_emits_started_and_exited() {
    let previous = BTreeMap::from([
        (100_u32, "explorer.exe".to_string()),
        (200_u32, "cmd.exe".to_string()),
    ]);
    let current = BTreeMap::from([
        (100_u32, "explorer.exe".to_string()),
        (300_u32, "notepad.exe".to_string()),
    ]);

    let events = diff_processes("2026-04-16T20:00:00Z", &previous, &current);

    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event_type, EventType::ProcessExited);
    assert_eq!(events[1].event_type, EventType::ProcessStarted);
}
```

- [ ] **Step 2: 运行测试，确认当前失败**

Run:

```bash
cargo test --manifest-path "apps/recorder-agent/Cargo.toml" process_diff_emits_started_and_exited -- --exact
```

Expected:

```text
error[E0433]: failed to resolve: use of undeclared crate or module `recorder_agent`
```

- [ ] **Step 3: 实现 recorder 基础模块和进程差异逻辑**

```rust
// apps/recorder-agent/src/models.rs
use pcuc_contracts::{EventRecord, EventType};

pub fn make_event(
    timestamp_utc: &str,
    event_type: EventType,
    process_name: String,
    pid: u32,
    details: String,
) -> EventRecord {
    EventRecord {
        timestamp_utc: timestamp_utc.to_string(),
        event_type,
        process_name,
        pid,
        details,
    }
}
```

```rust
// apps/recorder-agent/src/events/process_diff.rs
use std::collections::BTreeMap;

use pcuc_contracts::{EventRecord, EventType};

use crate::models::make_event;

pub fn diff_processes(
    timestamp_utc: &str,
    previous: &BTreeMap<u32, String>,
    current: &BTreeMap<u32, String>,
) -> Vec<EventRecord> {
    let mut events = Vec::new();

    for (pid, name) in previous {
        if !current.contains_key(pid) {
            events.push(make_event(
                timestamp_utc,
                EventType::ProcessExited,
                name.clone(),
                *pid,
                "process disappeared from snapshot".into(),
            ));
        }
    }

    for (pid, name) in current {
        if !previous.contains_key(pid) {
            events.push(make_event(
                timestamp_utc,
                EventType::ProcessStarted,
                name.clone(),
                *pid,
                "process appeared in snapshot".into(),
            ));
        }
    }

    events.sort_by(|a, b| a.process_name.cmp(&b.process_name));
    events
}
```

- [ ] **Step 4: 运行测试，确认通过**

Run:

```bash
cargo test --manifest-path "apps/recorder-agent/Cargo.toml" process_diff_emits_started_and_exited -- --exact
```

Expected:

```text
test process_diff_emits_started_and_exited ... ok
```

- [ ] **Step 5: 实现 recorder 配置和入口**

```rust
// apps/recorder-agent/src/lib.rs
pub mod app;
pub mod config;
pub mod events;
pub mod models;
```

```rust
// apps/recorder-agent/src/events/mod.rs
pub mod process_diff;
pub mod process_watcher;
pub mod window_watcher;
```

```rust
// apps/recorder-agent/src/config.rs
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub poll_interval_ms: u64,
    pub print_events: bool,
    pub db_path: String,
}

impl AppConfig {
    pub fn from_env() -> Self {
        Self {
            poll_interval_ms: 500,
            print_events: std::env::args().any(|arg| arg == "--print-events"),
            db_path: "pcuc-phase0.db".into(),
        }
    }
}
```

```rust
// apps/recorder-agent/src/main.rs
use recorder_agent::{app, config::AppConfig};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = AppConfig::from_env();
    app::run(config).await
}
```

- [ ] **Step 6: 实现进程轮询和前台窗口 watcher**

```rust
// apps/recorder-agent/src/events/process_watcher.rs
use std::collections::BTreeMap;

use sysinfo::{ProcessesToUpdate, System};

pub fn take_process_snapshot(system: &mut System) -> BTreeMap<u32, String> {
    system.refresh_processes(ProcessesToUpdate::All, true);
    system
        .processes()
        .iter()
        .map(|(pid, process)| (pid.as_u32(), process.name().to_string_lossy().to_string()))
        .collect()
}
```

```rust
// apps/recorder-agent/src/events/window_watcher.rs
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};

pub fn current_window_title() -> String {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0 == 0 {
        return "unknown".into();
    }

    let mut buffer = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..len as usize])
}
```

- [ ] **Step 7: 实现最小 app 轮询循环**

```rust
// apps/recorder-agent/src/app.rs
use std::{collections::BTreeMap, time::Duration};

use chrono::Utc;
use sysinfo::System;
use tokio::time::sleep;

use crate::{
    config::AppConfig,
    events::{
        process_diff::diff_processes,
        process_watcher::take_process_snapshot,
        window_watcher::current_window_title,
    },
};

pub async fn run(config: AppConfig) -> anyhow::Result<()> {
    let mut system = System::new_all();
    let mut previous = BTreeMap::new();
    let mut last_window_title = String::new();

    loop {
        let now = Utc::now().to_rfc3339();
        let current = take_process_snapshot(&mut system);

        for event in diff_processes(&now, &previous, &current) {
            if config.print_events {
                println!("event: {:?}", event);
            }
        }

        let title = current_window_title();
        if title != last_window_title {
            if config.print_events {
                println!("foreground window changed: {title}");
            }
            last_window_title = title;
        }

        previous = current;
        sleep(Duration::from_millis(config.poll_interval_ms)).await;
    }
}
```

- [ ] **Step 8: 手工运行 recorder，确认事件链路基本成立**

Run:

```bash
cargo run --manifest-path "apps/recorder-agent/Cargo.toml" -- --print-events
```

Expected:

```text
foreground window changed ...
process started ...
process exited ...
```

手工动作：
- 打开一个新程序
- 关闭该程序
- 在两个窗口间切换

**Completion Criteria:**
- recorder 可运行
- 进程启动/退出与窗口切换至少一类已有实际输出
- 进程差异逻辑已被测试覆盖

## Milestone 4: IPC 接通

**Files:**
- Create: `apps/recorder-agent/src/probe_client.rs`
- Create: `apps/recorder-agent/tests/probe_ingest.rs`
- Modify: `apps/recorder-agent/src/app.rs`

- [ ] **Step 1: 写 NDJSON 解析失败测试**

```rust
use recorder_agent::probe_client::parse_probe_line;

#[test]
fn parses_probe_line() {
    let line = r#"{"timestamp_utc":"2026-04-16T20:00:00Z","source":"hardware-probe","samples":[{"key":"cpu.package.temp","value":67.5,"unit":"C"}]}"#;

    let envelope = parse_probe_line(line).unwrap();

    assert_eq!(envelope.source, "hardware-probe");
    assert_eq!(envelope.samples[0].key, "cpu.package.temp");
}
```

- [ ] **Step 2: 运行测试，确认当前失败**

Run:

```bash
cargo test --manifest-path "apps/recorder-agent/Cargo.toml" parses_probe_line -- --exact
```

Expected:

```text
error[E0432]: unresolved import `recorder_agent::probe_client`
```

- [ ] **Step 3: 实现 probe line 解析与 sidecar 子进程启动**

```rust
// apps/recorder-agent/src/probe_client.rs
use anyhow::Context;
use pcuc_contracts::ProbeEnvelope;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
};

pub fn parse_probe_line(line: &str) -> anyhow::Result<ProbeEnvelope> {
    serde_json::from_str(line).context("invalid probe json")
}

pub async fn spawn_probe(command: &str, args: &[&str]) -> anyhow::Result<Child> {
    let child = Command::new(command)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .context("failed to spawn hardware probe")?;
    Ok(child)
}

pub async fn read_probe_lines(mut child: Child) -> anyhow::Result<Vec<ProbeEnvelope>> {
    let stdout = child.stdout.take().context("probe stdout missing")?;
    let mut reader = BufReader::new(stdout).lines();
    let mut envelopes = Vec::new();

    while let Some(line) = reader.next_line().await? {
        envelopes.push(parse_probe_line(&line)?);
        if envelopes.len() >= 3 {
            break;
        }
    }

    Ok(envelopes)
}
```

- [ ] **Step 4: 运行测试，确认通过**

Run:

```bash
cargo test --manifest-path "apps/recorder-agent/Cargo.toml" parses_probe_line -- --exact
```

Expected:

```text
test parses_probe_line ... ok
```

- [ ] **Step 5: 在 app 中临时接通 sidecar**

```rust
// apps/recorder-agent/src/app.rs
use crate::{config::AppConfig, probe_client};

pub async fn run(config: AppConfig) -> anyhow::Result<()> {
    if config.print_events {
        let probe = probe_client::spawn_probe(
            "dotnet",
            &[
                "run",
                "--project",
                "apps/hardware-probe/PCUCHardwareProbe.csproj",
                "--",
                "--interval-ms",
                "1000",
            ],
        )
        .await?;

        let envelopes = probe_client::read_probe_lines(probe).await?;
        for envelope in envelopes {
            println!("probe sample batch: {}", envelope.samples.len());
        }
    }

    Ok(())
}
```

- [ ] **Step 6: 手工运行，确认 recorder 能消费 sidecar 输出**

Run:

```bash
cargo run --manifest-path "apps/recorder-agent/Cargo.toml" -- --print-events
```

Expected:

```text
probe sample batch: 10
probe sample batch: 10
probe sample batch: 10
```

**Completion Criteria:**
- 已选择并实现唯一 IPC 主方案：`NDJSON over stdout`
- recorder 能成功消费 sidecar 输出
- sidecar 输出结构与 Rust 合同一致

## Milestone 5: SQLite 与最小读取出口

**Files:**
- Create: `apps/recorder-agent/migrations/0001_init.sql`
- Create: `apps/recorder-agent/src/db.rs`
- Create: `apps/recorder-agent/src/storage.rs`
- Create: `apps/recorder-agent/src/api.rs`
- Modify: `apps/recorder-agent/src/lib.rs`
- Modify: `apps/recorder-agent/src/app.rs`
- Test: `apps/recorder-agent/tests/sqlite_persistence.rs`
- Test: `apps/recorder-agent/tests/api_smoke.rs`

- [ ] **Step 1: 写 SQLite 失败测试**

```rust
use recorder_agent::db::open_database;
use recorder_agent::storage::{insert_event, insert_metric_sample, insert_session};
use tempfile::NamedTempFile;

#[test]
fn persists_session_event_and_metric_sample() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "notepad.exe",
        1234,
        "manual launch",
    )
    .unwrap();
    insert_metric_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "cpu.package.temp",
        67.5,
        "C",
    )
    .unwrap();
}
```

- [ ] **Step 2: 运行测试，确认当前失败**

Run:

```bash
cargo test --manifest-path "apps/recorder-agent/Cargo.toml" persists_session_event_and_metric_sample -- --exact
```

Expected:

```text
error[E0432]: unresolved import `recorder_agent::db`
```

- [ ] **Step 3: 创建最小 SQLite 迁移**

```sql
CREATE TABLE IF NOT EXISTS sessions (
  session_id TEXT PRIMARY KEY,
  started_at_utc TEXT NOT NULL,
  ended_at_utc TEXT
);

CREATE TABLE IF NOT EXISTS events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL,
  timestamp_utc TEXT NOT NULL,
  event_type TEXT NOT NULL,
  process_name TEXT NOT NULL,
  pid INTEGER NOT NULL,
  details TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS metric_samples (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL,
  timestamp_utc TEXT NOT NULL,
  metric_key TEXT NOT NULL,
  metric_value REAL NOT NULL,
  unit TEXT NOT NULL
);
```

- [ ] **Step 4: 实现 db 和 storage 最小写入**

```rust
// apps/recorder-agent/src/db.rs
use std::{fs, path::Path};

use rusqlite::Connection;

pub fn open_database(path: &Path) -> anyhow::Result<Connection> {
    let conn = Connection::open(path)?;
    let migration = fs::read_to_string("apps/recorder-agent/migrations/0001_init.sql")?;
    conn.execute_batch(&migration)?;
    Ok(conn)
}
```

```rust
// apps/recorder-agent/src/storage.rs
use rusqlite::{params, Connection};

pub fn insert_session(conn: &Connection, session_id: &str, started_at_utc: &str) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO sessions(session_id, started_at_utc) VALUES (?1, ?2)",
        params![session_id, started_at_utc],
    )?;
    Ok(())
}

pub fn insert_event(
    conn: &Connection,
    session_id: &str,
    timestamp_utc: &str,
    event_type: &str,
    process_name: &str,
    pid: u32,
    details: &str,
) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO events(session_id, timestamp_utc, event_type, process_name, pid, details)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![session_id, timestamp_utc, event_type, process_name, pid, details],
    )?;
    Ok(())
}

pub fn insert_metric_sample(
    conn: &Connection,
    session_id: &str,
    timestamp_utc: &str,
    metric_key: &str,
    metric_value: f64,
    unit: &str,
) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO metric_samples(session_id, timestamp_utc, metric_key, metric_value, unit)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![session_id, timestamp_utc, metric_key, metric_value, unit],
    )?;
    Ok(())
}
```

- [ ] **Step 5: 运行测试，确认通过**

Run:

```bash
cargo test --manifest-path "apps/recorder-agent/Cargo.toml" persists_session_event_and_metric_sample -- --exact
```

Expected:

```text
test persists_session_event_and_metric_sample ... ok
```

- [ ] **Step 6: 写 API 失败测试**

```rust
use axum::{body::Body, http::Request};
use recorder_agent::api::build_router;
use tower::ServiceExt;

#[tokio::test]
async fn health_endpoint_returns_ok() {
    let app = build_router();
    let response = app
        .oneshot(Request::builder().uri("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
}
```

- [ ] **Step 7: 实现最小本地 API**

```rust
// apps/recorder-agent/src/api.rs
use axum::{routing::get, Json, Router};
use serde_json::json;

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok" }))
}

pub fn build_router() -> Router {
    Router::new().route("/health", get(health))
}
```

- [ ] **Step 8: 在 lib.rs 和 app.rs 中接入 API**

```rust
// apps/recorder-agent/src/lib.rs
pub mod api;
pub mod app;
pub mod config;
pub mod db;
pub mod events;
pub mod models;
pub mod probe_client;
pub mod storage;
```

```rust
// apps/recorder-agent/src/app.rs
use std::{collections::BTreeMap, net::SocketAddr, time::Duration};

use axum::serve;
use chrono::Utc;
use sysinfo::System;
use tokio::net::TcpListener;
use tokio::time::sleep;

use crate::{
    api::build_router,
    config::AppConfig,
    events::{
        process_diff::diff_processes,
        process_watcher::take_process_snapshot,
        window_watcher::current_window_title,
    },
};

pub async fn run(config: AppConfig) -> anyhow::Result<()> {
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 8787))).await?;
    tokio::spawn(async move {
        serve(listener, build_router()).await.unwrap();
    });

    let mut system = System::new_all();
    let mut previous = BTreeMap::new();
    let mut last_window_title = String::new();

    loop {
        let now = Utc::now().to_rfc3339();
        let current = take_process_snapshot(&mut system);

        for event in diff_processes(&now, &previous, &current) {
            if config.print_events {
                println!("event: {:?}", event);
            }
        }

        let title = current_window_title();
        if title != last_window_title {
            if config.print_events {
                println!("foreground window changed: {title}");
            }
            last_window_title = title;
        }

        previous = current;
        sleep(Duration::from_millis(config.poll_interval_ms)).await;
    }
}
```

- [ ] **Step 9: 运行 API 测试，确认通过**

Run:

```bash
cargo test --manifest-path "apps/recorder-agent/Cargo.toml" health_endpoint_returns_ok -- --exact
```

Expected:

```text
test health_endpoint_returns_ok ... ok
```

- [ ] **Step 10: 手工启动最小 API**

Run:

```bash
cargo run --manifest-path "apps/recorder-agent/Cargo.toml"
curl "http://127.0.0.1:8787/health"
```

Expected:

```text
{"status":"ok"}
```

**Completion Criteria:**
- 事件与硬件样本可写入 SQLite
- 至少一个本地 API 已可读
- 可以按 session 或时间范围准备后续查询

## Milestone 6: 端到端验证与结论收口

**Files:**
- Modify: `apps/recorder-agent/src/app.rs`
- Modify: `apps/recorder-agent/src/api.rs`
- Create: `doc/execution/phase-0/validation-report.md`
- Modify: `doc/README.md`

- [ ] **Step 1: 在 app 中接入最小 session 生命周期**

```rust
// 在 app::run 中增加：
let session_id = uuid::Uuid::new_v4().to_string();
let started_at_utc = chrono::Utc::now().to_rfc3339();
println!("session started: {session_id}");
```

- [ ] **Step 2: 创建验证结果报告模板**

```md
# Phase 0 Validation Report

## Machine Profile
- CPU:
- GPU:
- OS:

## Verified
- [ ] Rust recorder starts
- [ ] C# hardware probe starts
- [ ] Recorder ingests probe samples
- [ ] Process start/exit events captured
- [ ] Foreground window changes captured
- [ ] SQLite write succeeds
- [ ] `/health` endpoint works

## Stable Metrics
- ...

## Missing / Unreliable Metrics
- ...

## IPC Decision
- Chosen: `NDJSON over stdout`
- Why:

## Phase 1 Recommendation
- Continue:
- Rework:
- Drop:
```

- [ ] **Step 3: 运行一次 60 秒最小录制**

Run:

```bash
cargo run --manifest-path "apps/recorder-agent/Cargo.toml"
```

手工动作：
- 打开记事本或其他轻量程序
- 关闭该程序
- 在两个窗口间切换至少三次

Expected:

```text
session started: ...
probe sample batch: ...
foreground window changed ...
process started ...
process exited ...
```

- [ ] **Step 4: 查询最小 API 或数据库结果**

Run:

```bash
curl "http://127.0.0.1:8787/health"
sqlite3 "pcuc-phase0.db" "select count(*) from events;"
sqlite3 "pcuc-phase0.db" "select count(*) from metric_samples;"
```

Expected:

```text
{"status":"ok"}
1
10
```

数字不要求固定，但必须大于零。

- [ ] **Step 5: 填写验证结果报告**

需要明确记录：

```md
## Stable Metrics
- cpu.package.temp
- cpu.effective_clock
- gpu.core.temp

## Missing / Unreliable Metrics
- cpu.package.power: current machine returns no stable value
- gpu.board.power: naming differs or value missing
```

- [ ] **Step 6: 更新 doc 索引**

在 `doc/README.md` 中加入：

```md
1. [Phase 0 设计文档](./execution/phase-0/design.md)
2. [Phase 0 执行计划](./execution/phase-0/execution-plan.md)
3. [Phase 0 验证报告](./execution/phase-0/validation-report.md)
```

**Completion Criteria:**
- 已完成一次最小 session 录制
- 事件与硬件样本能按时间排序查看
- 已形成验证报告并给出 Phase 1 建议

## Self-Review Checklist

在开始执行前，再用这张表自检一次计划本身：

1. `spec` 中要求的关键链路是否都有任务覆盖：
   - Rust recorder
   - C# sidecar
   - IPC
   - SQLite
   - 最小 API
   - 验证报告
2. 计划里是否还有空话：
   - “完善逻辑”
   - “增加错误处理”
   - “补测试”
3. 是否已经明确单一 IPC 主方案：
   - `NDJSON over stdout`
4. 是否已经明确最小存储模型：
   - `sessions`
   - `events`
   - `metric_samples`

## Exit Criteria

执行完本计划后，必须能明确回答：

1. 当前机器上，`Rust + C# sidecar` 路线是否成立
2. 哪些 CPU/GPU 指标在当前机器上稳定可用
3. `NDJSON over stdout` 是否足够支撑 Phase 1
4. 当前 PoC 哪些代码可以直接复用，哪些需要在 Phase 1 重写
