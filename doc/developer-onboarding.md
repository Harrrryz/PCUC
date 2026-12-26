# PCUC 新开发者上手引导

这份文档是给“第一次打开这个仓库、对项目几乎没有上下文的人”准备的。

目标只有三个：

1. 让你先知道这个项目到底在做什么。
2. 让你知道现在代码已经做到哪一步、哪些还没做。
3. 给你一条最短阅读路径，帮助你在 `30-90` 分钟内建立对仓库的整体模型。

---

## 1. 先用一句话理解项目

PCUC 是一个 **Windows 本地优先的录制器**。它把：

- 用户行为事件
  - 进程启动 / 退出
  - 前台窗口切换
- 硬件遥测
  - CPU / GPU 温度、频率、电压、功耗

统一写到同一条时间轴上，后面可以做回看、导出、UI 展示和 AI 分析。

如果你想先看项目作者自己怎么描述它，先读：

- [README.md](../README.md)
- [doc/product/prd.md](./product/prd.md)

---

## 2. 先建立“当前状态”认知

在读代码之前，先确认这个仓库目前处在哪个阶段。

建议按这个顺序读：

1. [doc/product/roadmap.md](./product/roadmap.md)
2. [doc/execution/phase-0/validation-report.md](./execution/phase-0/validation-report.md)
3. [doc/execution/phase-1/power-execution-plan.md](./execution/phase-1/power-execution-plan.md)

读完这三份，你应该建立这几个结论：

- 当前主线已经完成到 `Phase 1`
- 当前仓库重点不是 UI，而是 **录制链路、存储链路、功耗精度链路**
- 当前主架构已经冻结为：
  - `Rust recorder-agent`
  - `C# hardware-probe sidecar`
  - `crates/contracts`
  - `SQLite`
- 当前验证边界是：
  - Windows 优先
  - 当前实机 CPU 是 `AMD Ryzen 9 9900X`
  - 当前实机 GPU 是 `NVIDIA GeForce RTX 5070 Ti`

如果你只想知道“什么已经被证实，不是纸上设计”，优先看：

- [doc/execution/phase-0/validation-report.md](./execution/phase-0/validation-report.md)

---

## 3. 仓库整体地图

先记住这几个目录就够了：

| 目录 | 作用 | 先看什么 |
| --- | --- | --- |
| [README.md](../README.md) | 项目总入口 | 仓库目标、当前范围、开发命令 |
| [doc/README.md](./README.md) | 文档索引 | 每份文档做什么 |
| [crates/contracts](../crates/contracts) | Rust/C# 共享契约 | 统一数据结构 |
| [apps/hardware-probe](../apps/hardware-probe) | C# 硬件 sidecar | 采样、provider 优先级、标准化输出 |
| [apps/recorder-agent](../apps/recorder-agent) | Rust 主录制器 | 会话、事件、probe 接线、SQLite、本地 API |
| [doc](./) | 产品、验证、执行文档 | 当前状态、边界、决策 |

如果你第一次阅读代码，**不要先钻 `obj/`、`bin/`、生成文件和构建产物**。只看上面这些真实源码目录。

---

## 4. 推荐阅读路径

下面是一条适合新人的最短路径。按顺序读，理解成本最低。

### Step 1：先读产品和边界

按这个顺序读：

1. [README.md](../README.md)
2. [doc/product/prd.md](./product/prd.md)
3. [doc/product/tech-stack.md](./product/tech-stack.md)
4. [doc/product/roadmap.md](./product/roadmap.md)

你需要回答这几个问题：

- 这个产品解决什么问题？
- 为什么不是单纯做 HWiNFO、ActivityWatch 或任务管理器替代品？
- 为什么主录制器用 Rust、硬件探针用 C#？
- 为什么当前先做录制与精度，不先做 UI？

### Step 2：再读“当前已经验证到哪”

重点看：

- [doc/execution/phase-0/validation-report.md](./execution/phase-0/validation-report.md)
- [doc/execution/phase-1/power-execution-plan.md](./execution/phase-1/power-execution-plan.md)

这一步的目标不是背文档，而是确认：

- 当前哪些链路已经实机成立
- 哪些结论只对当前验证机器成立
- 哪些事项已经被降级为 `Deferred TODOs`

---

## 5. 先读共享契约，再读两边实现

这个项目最重要的一个阅读顺序是：

**先看 contracts，再看 hardware-probe，再看 recorder-agent。**

原因很简单：

- `contracts` 定义了两边怎么说同一种语言
- `hardware-probe` 负责生产这些数据
- `recorder-agent` 负责消费、存储、暴露这些数据

### 5.1 先读共享契约

先看：

- [crates/contracts/src/lib.rs](../crates/contracts/src/lib.rs)

这里定义了几个核心类型：

- `MetricSample`
- `ProbeEnvelope`
- `EventRecord`
- `SessionSummary`

你需要先看懂这几件事：

- 硬件样本长什么样
- 事件记录长什么样
- session 对外暴露什么状态
- `quality_flag`、`probe_status`、`end_reason` 在契约层的样子是什么

如果这一层没看懂，后面看 sidecar 和 recorder 都会很乱。

---

## 6. 如何读 `hardware-probe`

### 6.1 先理解它在系统里的位置

`hardware-probe` 是一个独立的 C# sidecar。它的职责很克制：

1. 读取硬件原始数据
2. 通过 provider 优先级链做标准化
3. 输出标准化 `ProbeEnvelope`

入口文件：

- [apps/hardware-probe/Program.cs](../apps/hardware-probe/Program.cs)

看完这个文件，你应该知道：

- `--once` 是做什么的
- 连续模式怎么输出 NDJSON
- AMD bootstrap 检查是怎么挂进 CLI 的

### 6.2 再看 sidecar 输出模型

先看：

- [apps/hardware-probe/Models/ProbeEnvelope.cs](../apps/hardware-probe/Models/ProbeEnvelope.cs)
- [apps/hardware-probe/Models/SensorReading.cs](../apps/hardware-probe/Models/SensorReading.cs)

这一步要看明白：

- sidecar 对外发出的标准格式是什么
- sidecar 内部原始读数长什么样
- `quality_flag` 是如何跟着样本走的

### 6.3 再看采样主链路

按这个顺序读：

1. [apps/hardware-probe/Services/Reading/HardwareReader.cs](../apps/hardware-probe/Services/Reading/HardwareReader.cs)
2. [apps/hardware-probe/Services/Normalization/MetricKeyNormalizer.cs](../apps/hardware-probe/Services/Normalization/MetricKeyNormalizer.cs)
3. [apps/hardware-probe/Services/Normalization/MetricQualityFlags.cs](../apps/hardware-probe/Services/Normalization/MetricQualityFlags.cs)
4. [apps/hardware-probe/Services/Composition/MetricSampleComposer.cs](../apps/hardware-probe/Services/Composition/MetricSampleComposer.cs)
5. [apps/hardware-probe/Services/Providers/IPowerMetricProvider.cs](../apps/hardware-probe/Services/Providers/IPowerMetricProvider.cs)

建议你这样理解这一段：

- `HardwareReader`
  - 负责从 `LibreHardwareMonitor` 读取原始传感器
- `MetricKeyNormalizer`
  - 负责把原始传感器名称规范化成稳定 key
- `MetricQualityFlags`
  - 负责质量标记枚举
- `MetricSampleComposer`
  - 负责 provider 优先级编排
  - 这是 sidecar 最关键的“收敛器”
- `IPowerMetricProvider`
  - 定义“官方 provider / fallback provider”统一接口

### 6.4 最后看 provider 分组

目录入口：

- [apps/hardware-probe/Services/Providers](../apps/hardware-probe/Services/Providers)

建议按这个顺序读：

1. AMD
   - [AmdRyzenMasterPowerMetricProvider.cs](../apps/hardware-probe/Services/Providers/Amd/AmdRyzenMasterPowerMetricProvider.cs)
   - [AmdRyzenMasterBootstrapLocator.cs](../apps/hardware-probe/Services/Providers/Amd/AmdRyzenMasterBootstrapLocator.cs)
   - [AmdRyzenMasterCsvLocator.cs](../apps/hardware-probe/Services/Providers/Amd/AmdRyzenMasterCsvLocator.cs)
   - [AmdRyzenMasterSdkLocator.cs](../apps/hardware-probe/Services/Providers/Amd/AmdRyzenMasterSdkLocator.cs)
   - [ChainedAmdRyzenMasterAccessor.cs](../apps/hardware-probe/Services/Providers/Amd/ChainedAmdRyzenMasterAccessor.cs)
   - [AmdAdlxPowerMetricProvider.cs](../apps/hardware-probe/Services/Providers/Amd/AmdAdlxPowerMetricProvider.cs)
2. Intel
   - [IntelPcmPowerMetricProvider.cs](../apps/hardware-probe/Services/Providers/Intel/IntelPcmPowerMetricProvider.cs)
3. NVIDIA
   - [NvidiaNvmlPowerMetricProvider.cs](../apps/hardware-probe/Services/Providers/Nvidia/NvidiaNvmlPowerMetricProvider.cs)
4. Fallback
   - [LibreHardwareMonitorPowerMetricProvider.cs](../apps/hardware-probe/Services/Providers/Fallback/LibreHardwareMonitorPowerMetricProvider.cs)

读 provider 时，你应该一直带着这三个问题：

1. 它认领哪些原始读数？
2. 它产出哪些稳定 key？
3. 它会不会把仍然有诊断价值的 `raw.*` 样本吞掉？

当前约束是：

- 官方 provider 优先
- fallback 次之
- 没有稳定契约价值但仍有观察价值的字段，继续保留为 `raw.*`

### 6.5 用测试帮助理解 `hardware-probe`

如果你不想直接啃实现，先看测试也很有效：

- [apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Composition/MetricSampleComposerTests.cs](../apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Composition/MetricSampleComposerTests.cs)
- [apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Normalization/MetricKeyNormalizerTests.cs](../apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Normalization/MetricKeyNormalizerTests.cs)
- [apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Reading/HardwareReaderTests.cs](../apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Reading/HardwareReaderTests.cs)
- [apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers/Amd](../apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers/Amd)
- [apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers/Intel/IntelPcmPowerMetricProviderTests.cs](../apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers/Intel/IntelPcmPowerMetricProviderTests.cs)
- [apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers/Nvidia/NvidiaNvmlPowerMetricProviderTests.cs](../apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers/Nvidia/NvidiaNvmlPowerMetricProviderTests.cs)

这些测试基本就是 sidecar 语义的说明书。

---

## 7. 如何读 `recorder-agent`

### 7.1 先理解它在系统里的位置

`recorder-agent` 是 Rust 主录制器。它的职责是：

1. 管理 session 生命周期
2. 采集行为事件
3. 拉起并消费 `hardware-probe`
4. 落库到 SQLite
5. 提供本地 API
6. 导出 session JSON

入口先看：

- [apps/recorder-agent/src/main.rs](../apps/recorder-agent/src/main.rs)
- [apps/recorder-agent/src/lib.rs](../apps/recorder-agent/src/lib.rs)
- [apps/recorder-agent/src/config.rs](../apps/recorder-agent/src/config.rs)

读完你要知道：

- 运行模式只有什么
- `--export-session-json` 是怎么进入导出模式的
- CLI 上有哪些最关键参数

### 7.2 再看主循环

最关键文件：

- [apps/recorder-agent/src/app/mod.rs](../apps/recorder-agent/src/app/mod.rs)
- [apps/recorder-agent/src/app/runtime_status.rs](../apps/recorder-agent/src/app/runtime_status.rs)

这是整个 Rust 主链路最重要的地方。

你需要在这里看懂：

- session 什么时候开始、结束
- recorder 怎么拉起 `hardware-probe`
- probe 失败时怎么进入 `degraded`
- `Ctrl-C` 怎么正常收口
- crash recovery 是怎么在启动时补记的
- `/status` 的运行态是怎么维护的

### 7.3 再看事件采集

目录入口：

- [apps/recorder-agent/src/events](../apps/recorder-agent/src/events)

推荐顺序：

1. [mod.rs](../apps/recorder-agent/src/events/mod.rs)
2. [process_diff.rs](../apps/recorder-agent/src/events/process_diff.rs)
3. [process_watcher.rs](../apps/recorder-agent/src/events/process_watcher.rs)
4. [window_watcher.rs](../apps/recorder-agent/src/events/window_watcher.rs)

这里的目标很单纯：

- 用快照差异推导进程启动/退出
- 记录前台窗口切换

### 7.4 再看 probe 接线

目录入口：

- [apps/recorder-agent/src/probe](../apps/recorder-agent/src/probe)

建议顺序：

1. [client.rs](../apps/recorder-agent/src/probe/client.rs)
2. [status.rs](../apps/recorder-agent/src/probe/status.rs)
3. [bootstrap.rs](../apps/recorder-agent/src/probe/bootstrap.rs)

这里分别负责：

- `client.rs`
  - 拉起 sidecar 子进程
  - 解析 NDJSON
  - 把 `ProbeEnvelope` 往 recorder 内部输送
- `status.rs`
  - 负责把 probe 批次结果解释成 `healthy / degraded / disabled`
- `bootstrap.rs`
  - 负责 AMD SDK 首次启动前 ensure 流程

### 7.5 再看持久化和导出

先读：

- [apps/recorder-agent/src/db.rs](../apps/recorder-agent/src/db.rs)
- [apps/recorder-agent/migrations/0001_init.sql](../apps/recorder-agent/migrations/0001_init.sql)
- [apps/recorder-agent/src/session/models.rs](../apps/recorder-agent/src/session/models.rs)
- [apps/recorder-agent/src/session/storage.rs](../apps/recorder-agent/src/session/storage.rs)
- [apps/recorder-agent/src/session/export.rs](../apps/recorder-agent/src/session/export.rs)

这里要看明白：

- 数据库初始化做了什么
- session / events / telemetry / process_samples 怎么存
- `probe_status` / `end_reason` 怎么持久化
- timeline 是怎么从库里拼出来的
- session JSON 导出是怎么做的

### 7.6 最后看 API 和日志

读：

- [apps/recorder-agent/src/api/mod.rs](../apps/recorder-agent/src/api/mod.rs)
- [apps/recorder-agent/src/support/logging.rs](../apps/recorder-agent/src/support/logging.rs)

当前最重要的接口是：

- `/health`
- `/status`
- `/sessions`
- `/sessions/:session_id/timeline`

这是 Phase 2 UI 会直接复用的现成读接口。

---

## 8. 这条数据链路是怎么跑通的

你可以把整个系统先简化成下面这 9 步：

1. [HardwareReader.cs](../apps/hardware-probe/Services/Reading/HardwareReader.cs)
   - 从硬件库拿原始传感器
2. [MetricSampleComposer.cs](../apps/hardware-probe/Services/Composition/MetricSampleComposer.cs)
   - 把官方 provider、fallback provider 和 generic raw 组合起来
3. [Program.cs](../apps/hardware-probe/Program.cs)
   - 把结果输出成 `ProbeEnvelope` NDJSON
4. [probe/client.rs](../apps/recorder-agent/src/probe/client.rs)
   - 读取 sidecar 的 stdout，解析成 `ProbeEnvelope`
5. [app/mod.rs](../apps/recorder-agent/src/app/mod.rs)
   - 一边采行为事件，一边消费 probe 批次
6. [session/storage.rs](../apps/recorder-agent/src/session/storage.rs)
   - 把事件和指标写入 SQLite
7. [api/mod.rs](../apps/recorder-agent/src/api/mod.rs)
   - 暴露 `/sessions` 和 `timeline`
8. [session/export.rs](../apps/recorder-agent/src/session/export.rs)
   - 允许导出完整 session JSON
9. [contracts/src/lib.rs](../crates/contracts/src/lib.rs)
   - 确保 Rust 与 C# 一直在说同一套数据格式

如果你能把这 9 步串起来，项目就已经基本上手了。

---

## 9. 建议的第一天动手顺序

如果你刚接手这个仓库，建议按下面顺序动手，不要一上来就改代码。

### 第一步：跑测试，确认环境正常

先跑：

```bash
cargo test --manifest-path "apps/recorder-agent/Cargo.toml"
dotnet test "apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj"
```

目的不是“验收项目”，而是确认：

- Rust 环境正常
- .NET 环境正常
- 当前目录重组后测试发现也正常

### 第二步：手工看一次 sidecar 输出

```bash
dotnet run --project "apps/hardware-probe/PCUCHardwareProbe.csproj" -- --once
```

这一步要观察：

- 输出是不是 NDJSON / JSON
- `samples` 里 key 长什么样
- 当前机器上有没有 `cpu.*` / `gpu.*` / `raw.*`

### 第三步：手工跑一次 recorder

如果只是本地快速理解接口，先用不拉 probe 的模式：

```bash
cargo run --manifest-path "apps/recorder-agent/Cargo.toml" -- --no-probe --print-events
```

再看：

- `/health`
- `/status`

如果想看现成接口实现，读：

- [apps/recorder-agent/src/api/mod.rs](../apps/recorder-agent/src/api/mod.rs)

### 第四步：看数据库和导出

跑完一次 recorder 后，再看：

- [apps/recorder-agent/src/session/storage.rs](../apps/recorder-agent/src/session/storage.rs)
- [apps/recorder-agent/src/session/export.rs](../apps/recorder-agent/src/session/export.rs)

如果你要验证导出路径，可以看：

```bash
cargo run --manifest-path "apps/recorder-agent/Cargo.toml" -- --db-path "<your-db>" --export-session-json "<session_id>"
```

---

## 10. 如果你只想改某一块，直接跳这里

### 我想改 CPU/GPU 功耗精度

先看：

- [doc/execution/phase-1/power-execution-plan.md](./execution/phase-1/power-execution-plan.md)
- [apps/hardware-probe/Services/Composition/MetricSampleComposer.cs](../apps/hardware-probe/Services/Composition/MetricSampleComposer.cs)
- [apps/hardware-probe/Services/Providers](../apps/hardware-probe/Services/Providers)
- [apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers](../apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers)

### 我想改 recorder 稳定性 / 降级 / session 语义

先看：

- [apps/recorder-agent/src/app/mod.rs](../apps/recorder-agent/src/app/mod.rs)
- [apps/recorder-agent/src/app/runtime_status.rs](../apps/recorder-agent/src/app/runtime_status.rs)
- [apps/recorder-agent/src/probe/status.rs](../apps/recorder-agent/src/probe/status.rs)
- [apps/recorder-agent/src/session/storage.rs](../apps/recorder-agent/src/session/storage.rs)

### 我想改 API / 时间轴读取

先看：

- [apps/recorder-agent/src/api/mod.rs](../apps/recorder-agent/src/api/mod.rs)
- [apps/recorder-agent/src/session/storage.rs](../apps/recorder-agent/src/session/storage.rs)
- [crates/contracts/src/lib.rs](../crates/contracts/src/lib.rs)

### 我想改导出

先看：

- [apps/recorder-agent/src/main.rs](../apps/recorder-agent/src/main.rs)
- [apps/recorder-agent/src/config.rs](../apps/recorder-agent/src/config.rs)
- [apps/recorder-agent/src/session/export.rs](../apps/recorder-agent/src/session/export.rs)
- [apps/recorder-agent/tests/session/export.rs](../apps/recorder-agent/tests/session/export.rs)

### 我想改行为事件采集

先看：

- [apps/recorder-agent/src/events/process_diff.rs](../apps/recorder-agent/src/events/process_diff.rs)
- [apps/recorder-agent/src/events/process_watcher.rs](../apps/recorder-agent/src/events/process_watcher.rs)
- [apps/recorder-agent/src/events/window_watcher.rs](../apps/recorder-agent/src/events/window_watcher.rs)
- [apps/recorder-agent/tests/events/process_diff.rs](../apps/recorder-agent/tests/events/process_diff.rs)

---

## 11. 这个项目最容易误解的地方

### 误解 1：这是个 UI 项目

不是。  
当前仓库主线还是 **录制器 + sidecar + 存储 + API**。UI 还没进主战场。

### 误解 2：Rust 直接接厂商 SDK

不是。  
当前策略是：

- Rust 不直接碰 AMD / Intel / NVIDIA SDK
- 厂商 SDK 集成都放在 C# sidecar 内

### 误解 3：所有遥测都应该尽量“标准化”

不是。  
当前策略是：

- 稳定契约 key 需要克制
- 仍然有诊断价值的观察值优先保留为 `raw.*`

### 误解 4：官方 provider 接上后可以把旧 raw 信息删掉

不能。  
当前明确要求是：

- 官方优先
- fallback 次之
- generic raw 保留

### 误解 5：当前所有机器都已经闭环

不是。  
当前实机闭环以 **这台 AMD CPU + NVIDIA GPU Windows 机器** 为主，不代表所有硬件矩阵都已经闭环。

---

## 12. 当前阅读完成后的“及格线”

如果你读完这份引导后，已经能回答下面这些问题，就说明你已经具备继续读代码或继续开发的基础：

1. PCUC 的核心目标是什么？
2. 为什么当前主架构是 `Rust recorder + C# sidecar`？
3. `ProbeEnvelope` 和 `MetricSample` 分别是什么？
4. `hardware-probe` 是怎么把原始传感器收敛成稳定指标的？
5. `recorder-agent` 是怎么一边采行为事件、一边消费 probe 的？
6. 为什么会有 `quality_flag`、`probe_status`、`end_reason`？
7. 当前哪些接口是给未来 Phase 2 UI 直接复用的？

如果你还答不上来，回到下面这些文件重新看一遍：

- [crates/contracts/src/lib.rs](../crates/contracts/src/lib.rs)
- [apps/hardware-probe/Services/Composition/MetricSampleComposer.cs](../apps/hardware-probe/Services/Composition/MetricSampleComposer.cs)
- [apps/recorder-agent/src/app/mod.rs](../apps/recorder-agent/src/app/mod.rs)
- [apps/recorder-agent/src/session/storage.rs](../apps/recorder-agent/src/session/storage.rs)
- [apps/recorder-agent/src/api/mod.rs](../apps/recorder-agent/src/api/mod.rs)

---

## 13. 继续往下读什么

如果你已经完成这份引导，下一步建议是：

1. 回到 [doc/README.md](./README.md)，确认还有哪些文档没读
2. 如果你继续做 Phase 1 余项或功耗精度，直接看 [doc/execution/phase-1/power-execution-plan.md](./execution/phase-1/power-execution-plan.md)
3. 如果你要准备进入 Phase 2，先看 [doc/product/roadmap.md](./product/roadmap.md) 里的 `Phase 2`

这份文档的定位不是替代现有文档，而是帮你 **用正确顺序进入现有文档和代码**。
