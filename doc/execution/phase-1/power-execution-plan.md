# Phase 1 Power Accuracy Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 让当前这台 Windows 机器上的 CPU/GPU 功耗指标达到“可解释、可验证、可持久化”的最小准确闭环。

**Architecture:** 保持 `Rust recorder-agent` 不直接接触厂商 SDK，继续只消费标准化 `ProbeEnvelope`。所有功耗相关的采集、provider 优先级、坏值过滤和来源治理统一放在 `apps/hardware-probe` 内完成，形成 `官方 provider -> LibreHardwareMonitor fallback` 的单向收敛链。

**Tech Stack:** C#/.NET 10, LibreHardwareMonitorLib, AMD Ryzen Master Monitoring SDK, AMD ADLX, NVIDIA NVML, Rust, rusqlite, xUnit

---

> **执行约束**
>
> 1. Phase 1 仍然不做 UI。
> 2. 本计划只优先解决当前机器的功耗精度，不扩展到全硬件矩阵。
> 3. `Rust recorder-agent` 与 `contracts` 只承接标准化结果，不直接耦合厂商 SDK。
> 4. 只有在 provider 输出已被 Windows 实机验证后，才允许把新 key 当作稳定契约。
> 5. Phase 1 当前不把 `Intel CPU` 与 `AMD GPU` 的实机官方闭环作为完成门槛；它们保留为后续机型专线工作。

## 当前状态

- 当前结论：`Phase 1` 主线已完成（`2026-04-17`）
- 当前完成口径：
  - 不把 `Intel CPU` 官方实机闭环算入当前主线
  - 不把 `AMD GPU` 官方实机闭环算入当前主线
  - 不把 AMD bundled 资产分发 / 发布收口算入当前主线
- 当前已经补齐的主线门槛：
  - AMD CPU 官方优先链路在当前机管理员 sidecar 下闭环
  - NVIDIA GPU 官方 `NVML` 链路在当前机闭环
  - `quality_flag`、`probe_status`、`end_reason` 已贯通到 sidecar / contracts / SQLite / timeline
  - recorder 在 sidecar 不可用或异常退出时可恢复降级
  - Windows 原生 `30` 分钟录制稳定性已实机验证
  - 一次录制后的最小 `JSON` 导出已落地
  - 采样配置 / 数据源状态与最小统一日志已落地
- 不属于当前主线完成门槛、但已单独记录的事项：
  - 见下方 `Deferred TODOs`

## Planned File Structure

- `apps/hardware-probe/Models/ProbeEnvelope.cs`
  - 如需传递 `quality_flag` 或来源字段，在这里扩展 sidecar 输出模型
- `apps/hardware-probe/Models/SensorReading.cs`
  - 原始传感器读取快照
- `apps/hardware-probe/Services/Composition/MetricSampleComposer.cs`
  - provider 优先级编排与 generic fallback 汇总
- `apps/hardware-probe/Services/Providers/IPowerMetricProvider.cs`
  - 功耗 provider 抽象
- `apps/hardware-probe/Services/Providers/Fallback/LibreHardwareMonitorPowerMetricProvider.cs`
  - 当前已落地的 fallback provider
- `apps/hardware-probe/Services/Providers/Amd/AmdRyzenMasterPowerMetricProvider.cs`
  - AMD CPU 功耗 provider
- `apps/hardware-probe/Services/Providers/Amd/AmdAdlxPowerMetricProvider.cs`
  - AMD GPU 功耗 provider
- `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Composition/MetricSampleComposerTests.cs`
  - provider 优先级与坏值过滤测试
- `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers/Amd/AmdRyzenMasterPowerMetricProviderTests.cs`
  - AMD CPU provider 语义测试
- `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers/Amd/AmdAdlxPowerMetricProviderTests.cs`
  - AMD GPU provider 语义测试
- `crates/contracts/src/lib.rs`
  - 如需传递 `quality_flag`，在共享契约中补字段
- `apps/recorder-agent/migrations/0001_init.sql`
  - 如需持久化 `quality_flag`，补齐表结构
- `apps/recorder-agent/src/session/storage.rs`
  - 存储质量字段
- `doc/execution/phase-0/validation-report.md`
  - 每完成一个 provider 的 Windows 实测，就回写证据

## Task 1: 冻结功耗标准化策略

**Files:**
- Modify: `doc/execution/phase-0/validation-report.md`
- Modify: `doc/product/tech-stack.md`
- Modify: `doc/product/roadmap.md`

- [x] 记录当前机器已经确认的功耗问题：`Package=0`、`GPU Memory Junction=255`、`raw.load.gpu_power` 单位未规范
- [x] 冻结 provider 优先级：
  - AMD CPU：`Ryzen Master Monitoring SDK`
  - AMD GPU：`ADLX`
  - NVIDIA GPU：`NVML`
  - Fallback：`LibreHardwareMonitor`
- [x] 冻结最小稳定 key：
  - `cpu.package.power` 或 `cpu.ppt.power`（取决于 AMD SDK 实际语义）
  - `gpu.package.power`
  - `gpu.board.power`
  - `gpu.core.power`
- [x] 冻结坏值规则：
  - `0` 不自动等于有效值
  - `255` 视为 sentinel value
  - 非法范围、`NaN`、`Infinity` 直接丢弃

## Task 2: 接入 AMD CPU 官方功耗 provider

**Files:**
- Create: `apps/hardware-probe/Services/Providers/Amd/AmdRyzenMasterPowerMetricProvider.cs`
- Modify: `apps/hardware-probe/Services/Composition/MetricSampleComposer.cs`
- Test: `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers/Amd/AmdRyzenMasterPowerMetricProviderTests.cs`

- [x] 为 `Ryzen Master Monitoring SDK` 建一层最薄适配，只暴露 sidecar 真正需要的字段
- [x] 明确 SDK 输出语义到底是 `PPT`、`Package Power` 还是其他功耗指标，不要拍脑袋复用旧 key
- [x] 把 AMD CPU provider 放到 `LibreHardwareMonitorPowerMetricProvider` 之前
- [x] 如果官方 provider 不可用，允许降级到 fallback，但必须保留来源和质量信息
- [x] 在当前机器上验证：
  - 空闲状态功耗非 0
  - 负载变化时功耗随之变化
  - 与 AMD 官方工具界面或日志趋势一致

当前状态说明：代码路径、测试与 provider 优先级已经落地，且已修正“官方 provider 命中后 fallback 仍重复处理同一读数”的编排问题。2026-04-17 在当前机器上，AMD CPU 官方功耗链路已经闭环到“管理员 sidecar 可稳定产出 `cpu.ppt.power`”。
补充进展：2026-04-17 已在当前 Windows 主机安装 AMD 官方 `Ryzen Master Monitoring SDK 3.0.1.4971`，并补了 `AmdRyzenMasterCsvLocator` 测试与运行时搜索逻辑；初始安装形态的实际落盘在 `C:\Packages` / `C:\Qt_Dependancies`，且 `AMDRyzenMasterMonitoringSDK.exe -L 1 1` 在 75 秒内未产出可消费 CSV，因此“官方 CPU provider 已安装”不等于“当前机 CPU 功耗已闭环”，必须继续确认真实 API 或日志出口。
补充进展：2026-04-17 已进一步用 MSI `File` table、Windows 运行时窗口标题与静态字符串核实：
- 当前 `C:\Packages\AMDRyzenMasterMonitoringSDK.exe` 实际进入 `InstallShield Wizard` maintenance UI，不是 AMD 页面描述里的 `AMDRyzenMasterMonitoringSampleApp.exe`
- `C:\Qt_Dependancies\Setup.exe` 字符串明确指向 `C:\Program Files\AMD\RyzenMasterMonitoringSDK`、`HKLM\SOFTWARE\AMD\RyzenMasterMonitoringSDK` 与 `C:\AMD_RMMONITORSDK.log`，说明它更像二级安装器
- 在执行 `C:\Qt_Dependancies\Setup.exe` 二阶段安装前，当前机器虽然已有 `HKLM\SOFTWARE\AMD\RyzenMasterMonitoringSDK` 空 key，但 `C:\Program Files\AMD\RyzenMasterMonitoringSDK` 与 `C:\AMD_RMMONITORSDK.log` 仍不存在，sample app / readme / header / lib / sample source 也未落盘
- 已按 TDD 继续补齐：
  - `AmdRyzenMasterSdkLocator`
  - `ChainedAmdRyzenMasterAccessor`
  - `AmdRyzenMasterCsvLocator` 的访问拒绝防御
- 当前 `hardware-probe` 测试基线已更新为 `40/40`
- 2026-04-17 在用户确认后执行 `C:\Qt_Dependancies\Setup.exe` 二阶段安装后，当前机器已实际落出：
  - `C:\Program Files\AMD\RyzenMasterMonitoringSDK\bin\Platform.dll`
  - `C:\Program Files\AMD\RyzenMasterMonitoringSDK\RyzenMasterMonitoringSampleApp\bin-prebuilt\AMDRyzenMasterMonitoringSampleApp.exe`
- 2026-04-17 当前机器的官方实测结果：
  - sample app 管理员运行成功输出 `PPT Current Value : 65.3 W`
  - `AMDRyzenMasterDriverV31` 已注册为 `Running`
  - 非管理员 `hardware-probe --once` 不再崩溃，但仍打印 `Ryzen Master platform init failed`
  - 管理员 `hardware-probe --once` 已实际输出 `cpu.ppt.power = 58.09565734863281 W, quality_flag = valid`
  - 管理员 sidecar 三档趋势验证：
    - `idle`: `57.78268051147461 W`
    - `light_load`: `63.178409576416016 W`
    - `heavy_load`: `73.29608917236328 W`
- 2026-04-17 已按当前最新代码基线再次执行管理员 `PCUCHardwareProbe.exe --once`，最新 NDJSON 里已实际出现：
  - `cpu.ppt.power = 53.03055191040039 W`
  - `cpu.package.temp = 55.338924407958984 C`
  - `cpu.effective_clock = 553.1001410484314 MHz`
  - `cpu.vcore = 0.6951075420871665 V`
  - `raw.clock.cpu_core_<n>_current`
  - `raw.clock.cpu_core_<n>_effective`
  - `raw.load.cpu_core_<n>_c0_residency`
  - `raw.temperature.cpu_core_<n>`
  - 当前机 `n` 已实测覆盖 `0..11`
- 2026-04-17 同次管理员 `--once` 已确认“旧 raw info 不丢”继续成立：
  - `raw.load.cpu_total`
  - `raw.load.cpu_core_max`
  - `raw.voltage.core_#_vid`
  - `gpu.package.power`
  - `raw.load.gpu_power`
  - `raw.load.gpu_board_power`
- 结论：
  - 当前机器的 AMD CPU 官方功耗准确链路已经闭环
  - 但闭环成立的前提是：`hardware-probe` 当前必须在管理员权限下运行；非管理员进程中的 `Platform.Init()` 仍未成功
  - 本轮新增的 AMD 官方 CPU 温度 / 频率 / 电压 / per-core raw 指标，已从“代码已接入”推进到“管理员 NDJSON 已实机命中”
  - 本轮已新增 AMD 首次 bootstrap 编排：
    - `hardware-probe --check-amd-sdk`：ready=`0`，bootstrap-required=`10`，bundled-assets-missing=`11`
    - `hardware-probe --bootstrap-amd-sdk`：只负责执行 bundled `Setup.exe` 并复检
    - `recorder-agent` 在 AMD CPU 机器拉起 probe 前会先 ensure；目标是终端用户不手动下载 AMD SDK，把管理员动作压缩到首次 bootstrap
    - 当前仓库默认搜索 `vendor/amd/ryzen-master-sdk` 与 `PCUC_RYZEN_MASTER_BUNDLED_ASSET_ROOT`，发布阶段必须把 AMD 官方安装资产一起打包
    - 本轮不再继续追非管理员 AMD 采样

## Task 3: 接入 AMD GPU 官方功耗 provider

**Files:**
- Create: `apps/hardware-probe/Services/Providers/Amd/AmdAdlxPowerMetricProvider.cs`
- Modify: `apps/hardware-probe/Services/Composition/MetricSampleComposer.cs`
- Test: `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers/Amd/AmdAdlxPowerMetricProviderTests.cs`

- [ ] 先验证 `ADLX` 能否在当前宿主环境稳定初始化
- [x] 优先读取：
  - `GPUPower`
  - `GPUTotalBoardPower`
- [ ] 把 `raw.load.gpu_power`、`raw.load.gpu_board_power` 与 ADLX 输出做对照，确定是否保留 raw 观察值
- [x] 若 ADLX 不可用，再回退到 `LibreHardwareMonitor`
- [ ] 在当前机器上验证：
  - 空闲 / 浏览器 / 跑分场景下有合理变化
  - `gpu.package.power` 与 `gpu.board.power` 的语义清楚

当前状态说明：`ADLX` provider 代码与测试已落地，但当前机器 GPU 为 `NVIDIA GeForce RTX 5070 Ti`，不适合作为 AMD GPU 官方路径的闭环验证宿主。当前机 GPU 功耗官方闭环已改由 `NVML` 提供。
补充范围说明：`AMD GPU / ADLX` 的实机闭环不再计入当前 Phase 1 完成门槛，后续转入特定机型验证任务。

## Task 4: 把质量信息接到 recorder 存储层

**Files:**
- Modify: `crates/contracts/src/lib.rs`
- Modify: `apps/recorder-agent/migrations/0001_init.sql`
- Modify: `apps/recorder-agent/src/session/storage.rs`
- Modify: `apps/recorder-agent/src/session/models.rs`
- Test: `apps/recorder-agent/tests/session/sqlite_persistence.rs`

- [x] 给功耗和温度等敏感指标加 `quality_flag`
- [x] 最小枚举建议：
  - `valid`
  - `fallback`
  - `invalid_zero`
  - `sentinel_value`
  - `unsupported`
- [x] recorder 写库时保留 `quality_flag`
- [x] timeline 读取接口能把质量信息带出来

当前状态说明：结构层已经贯通 `quality_flag`，当前功耗路径会写出 `valid` / `fallback`；更细粒度的温度坏值分类仍可在后续 Phase 1 子任务中继续补强。

## Task 5: 做当前机器的 Windows 闭环复测

**Files:**
- Modify: `doc/execution/phase-0/validation-report.md`

- [x] 运行：
  - `dotnet test "apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj"`
  - `cargo test --manifest-path "apps/recorder-agent/Cargo.toml"`
  - `dotnet run --project "apps/hardware-probe/PCUCHardwareProbe.csproj" -- --once`
  - `cargo run --manifest-path "apps/recorder-agent/Cargo.toml" -- --print-events --db-path ".\\pcuc-phase1-power.db"`
- [x] 至少记录三种场景：
  - 空闲桌面
  - 浏览器 / 普通前台活动
  - 明显 GPU 或 CPU 负载场景
- [x] 回写报告时必须记录：
  - 具体 key 名
  - 单位
  - 样本示例值
  - provider 来源
  - 是否经过 fallback

当前状态说明：Windows 当前机已经完成空闲桌面、普通前台活动与明显 CPU 负载三场景的 CPU 官方功耗复测，并把 key / unit / sample / provider / fallback 状态回写到 `validation-report`；明显 GPU 负载场景的追加复测不影响当前 AMD CPU Phase 1 闭环结论。

## Task 6: 收敛 Intel CPU 官方 provider 路线

**Files:**
- Create: `apps/hardware-probe/Services/Providers/Intel/IntelPcmPowerMetricProvider.cs`
- Modify: `apps/hardware-probe/Services/Composition/MetricSampleComposer.cs`
- Test: `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Providers/Intel/IntelPcmPowerMetricProviderTests.cs`
- Test: `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/Composition/MetricSampleComposerTests.cs`
- Modify: `doc/execution/phase-0/validation-report.md`
- Modify: `doc/execution/phase-1/power-execution-plan.md`

- [x] 只查官方 Intel 路线，优先评估 `Intel Power Gadget API` 与 `Intel PCM`
- [x] 明确区分：
  - 可编程 API
  - 是否仍受支持
  - 是否需要管理员 / 驱动
  - 是否适合 sidecar
- [x] 结论：`Intel Power Gadget API`
  - 旧官方 Windows API 文档仍在，且确实提供 DLL API
  - 但 `2023-08-14` Intel 员工已明确表示 `Power Gadget (the tool or API) is not supported anymore`
  - 当前仓库不把它放进默认 provider 优先级链
- [x] 结论：`Intel PCM`
  - 仍是 Intel 官方 API + tools
  - 官方 GitHub 在 `2025-09-12` 仍有 `202509` release
  - Windows 需要管理员权限 + `msr.sys` 驱动 + 受保护安装目录
  - `pcm-sensor-server` 在 Windows 上可用，但只支持前台运行
  - 更适合作为 Intel CPU 机器上的官方专线路径
- [x] 严格按 TDD 先补失败测试，再做最小接入设计
- [x] 已落最小接入：
  - `IntelPcmPowerMetricProvider` 通过本地 `pcm-sensor-server` JSON 端点尝试读取官方样本
  - 当前最小稳定候选仅先收 `cpu.package.power`
  - 当前保留官方 raw 观察值：
    - `raw.clock.cpu_active_average`
    - `raw.temperature.cpu_package_thermal_headroom`
- [x] 保持 provider 语义：
  - Intel 官方 provider 当前只认领 `CPU Package` 功耗冲突读数
  - 不吞 generic 温度 / 电压 / 时钟样本，避免因为 Intel 官方接入把现有 raw / generic 观察值弄没
- [x] 当前 `hardware-probe` 测试基线已更新为 `40/40`
- [ ] 待补实机闭环：
  - 需要 Intel Windows 验证机
  - 需要可运行的 `pcm-sensor-server + msr.sys`
  - 需要确认 `cpu.package.power`、`raw.clock.cpu_active_average`、`raw.temperature.cpu_package_thermal_headroom` 的实际趋势与单位

当前状态说明：
- Intel CPU 用户的默认判断已从“只剩 generic fallback”提升到“先走 Intel 官方能力分支，再 fallback”
- 但 Intel 官方路径当前仍只完成了“官方资料收敛 + 最小代码骨架 + TDD 测试”，还没有 Intel Windows 实机闭环
- `Intel CPU` 官方路径的实机闭环不再计入当前 Phase 1 完成门槛，后续转入特定机型验证任务

## Recorder Resilience Follow-up

**Files:**
- Modify: `apps/recorder-agent/src/app/mod.rs`
- Modify: `apps/recorder-agent/src/session/storage.rs`
- Modify: `apps/recorder-agent/src/session/models.rs`
- Modify: `apps/recorder-agent/src/db.rs`
- Modify: `apps/recorder-agent/migrations/0001_init.sql`
- Modify: `crates/contracts/src/lib.rs`
- Modify: `apps/recorder-agent/src/config.rs`
- Modify: `apps/recorder-agent/src/main.rs`
- Modify: `apps/recorder-agent/src/api/mod.rs`
- Create: `apps/recorder-agent/src/probe/status.rs`
- Create: `apps/recorder-agent/src/session/export.rs`
- Create: `apps/recorder-agent/src/app/runtime_status.rs`
- Create: `apps/recorder-agent/src/support/logging.rs`
- Test: `apps/recorder-agent/tests/probe/status.rs`
- Test: `apps/recorder-agent/tests/session/sqlite_persistence.rs`
- Test: `apps/recorder-agent/tests/api/smoke.rs`
- Test: `crates/contracts/tests/contract_roundtrip.rs`
- Test: `apps/recorder-agent/tests/config/cli.rs`
- Test: `apps/recorder-agent/tests/session/export.rs`
- Test: `apps/recorder-agent/tests/support/logging.rs`

- [x] 为 session 增加 `probe_status`
- [x] 为 session 增加 `end_reason`
- [x] `probe` 被禁用时显式落 `disabled`
- [x] `probe` 启动失败、流读取失败或 0 样本时显式落 `degraded`
- [x] `probe` 成功摄入样本时落 `healthy`
- [x] 启动时自动回收上次未正常结束的 session，并标记为 `recovered_after_crash`
- [x] `/sessions` 与 `/sessions/:session_id/timeline` 现在可读出 `probe_status` / `end_reason`
- [x] 验证：
  - `cargo test --manifest-path "crates/contracts/Cargo.toml"`
  - `cargo test --manifest-path "apps/recorder-agent/Cargo.toml"`

当前状态说明：
- 这一轮已经把“sidecar 不可用时 recorder 明确降级”和“异常退出恢复标记”从口头待办推进到代码与测试闭环
- 当前 `probe_status` 最小枚举为：
  - `unknown`
  - `disabled`
  - `healthy`
  - `degraded`
- 当前 `end_reason` 最小枚举为：
  - `running`
  - `completed`
  - `recovered_after_crash`
- 2026-04-17 已补最小实跑证据：
  - `12s` WSL 短跑已写出 `1197` 条 `metric_samples`，覆盖 `21` 个不同采样时间戳，说明 probe 已改为持续摄入而不是启动后只吃固定批次
  - `--probe-command false` 短跑后，session 实际落为 `probe_status = degraded, end_reason = completed`
  - 强杀后再次启动同一 `db-path`，前一条 session 实际落为 `end_reason = recovered_after_crash`
- 2026-04-17 已补 Windows 原生 `30` 分钟长时证据：
  - 运行方式：
    - `C:\Temp\pcuc-win-target\debug\recorder-agent.exe --db-path C:\Temp\pcuc-phase1-wincheck30m.db --api-port 8799 --poll-interval-ms 1000 --probe-interval-ms 1000 --print-events`
  - `30` 分钟到点时：
    - `HAS_EXITED = False`
    - `metric_samples = 161294`
    - `distinct metric timestamps = 1537`
    - session 行：
      - `probe_status = healthy`
      - `end_reason = running`
    - `metric span = 2026-04-17T21:54:47.6812424+00:00 .. 2026-04-17T22:24:36.5946460+00:00`
  - 进程停止后最终落盘：
    - `metric_samples = 161385`
    - stdout 中 `probe sample batch: 105` 共 `1537` 行，与 SQLite 最终计数完全一致
    - stderr 为空
  - 结论：
    - `30` 分钟稳定性门槛已补齐
    - 当前 recorder 在 Windows 原生长跑里能持续摄入 probe 样本，不再只在启动期出样本
    - 当前验证脚本仍是强制收尾，所以这一条 session 最终没有自然落成 `completed`
- 验证约束更新：
  - 不要再用 WSL 直接读取 Windows 正在写入的 SQLite 文件做长跑观测
  - 首次这么做时，reader 与 writer 两侧都实际报过 `database disk image is malformed`
  - 后续长跑只采信：
    - Windows 本机读取活跃 DB
    - 或进程停止后的 SQLite 快照
- 2026-04-17 已补最小 JSON 导出能力：
  - 新 CLI：
    - `recorder-agent --db-path <db> --export-session-json <session_id>`
  - 当前行为：
    - 直接从 SQLite 读取指定 session
    - stdout 输出完整 JSON
    - 顶层固定为：
      - `session`
      - `events`
      - `metric_samples`
  - 当前验证：
    - 新增 TDD 测试：
      - `config_cli`
      - `session_export`
    - `cargo test --manifest-path "apps/recorder-agent/Cargo.toml"` 全通过
    - 手工命令：
      - `target/debug/recorder-agent --db-path /tmp/pcuc-continuous-2.db --export-session-json 7f9fef26-5000-42ea-b505-f24baa8327a3`
    - 手工结果：
      - 实际输出 `session.started_at_utc`
      - 实际输出 `session.ended_at_utc`
      - 实际输出 `session.probe_status = healthy`
      - 实际输出 `session.end_reason = completed`
  - 结论：
    - 路线图里的“一次录制后的 JSON 或 CSV 导出”已先以 JSON 形式补齐最小闭环
    - CSV 仍未实现，但不再阻塞当前最小导出交付物
- 2026-04-17 已补最小采样配置 / 数据源状态能力：
  - 新接口：
    - `GET /status`
  - 当前固定输出：
    - `sampling.poll_interval_ms`
    - `sampling.probe_enabled`
    - `sampling.probe_interval_ms`
    - `data_sources.process_events`
    - `data_sources.foreground_window`
    - `data_sources.hardware_probe`
  - 当前行为：
    - recorder 启动时会按 CLI 配置构建 runtime status
    - `hardware_probe` 会在运行期更新为：
      - `unknown`
      - `disabled`
      - `healthy`
      - `degraded`
    - `process_events` / `foreground_window` 当前固定报告为 `healthy`
  - 当前验证：
    - 新增 TDD API 测试：
      - `status_endpoint_returns_sampling_config_and_data_source_statuses`
    - `cargo test --manifest-path "apps/recorder-agent/Cargo.toml"` 全通过
    - 手工命令：
      - `target/debug/recorder-agent --db-path /tmp/pcuc-status-check.db --api-port 8801 --no-probe`
      - `curl http://127.0.0.1:8801/status`
    - 手工结果：
      - `{"sampling":{"poll_interval_ms":500,"probe_enabled":false,"probe_interval_ms":null},"data_sources":{"process_events":"healthy","foreground_window":"healthy","hardware_probe":"disabled"}}`
  - 结论：
    - 路线图里的“采样配置和数据源状态”已补到最小闭环
    - 当前不引入更复杂的数据源枚举、历史追踪或 UI 显示，避免超出 Phase 1 范围
- 2026-04-17 已补最小基础日志 / 错误处理能力：
  - 新模块：
    - `apps/recorder-agent/src/support/logging.rs`
  - 当前日志格式：
    - `<timestamp_utc> [LEVEL] [component] message`
  - 当前收口范围：
    - `session started / ended`
    - `probe sample batch`
    - `process event`
    - `foreground window changed`
    - `AMD SDK bootstrap unavailable`
    - `hardware probe unavailable / degraded / stream failed / task failed`
    - `API server stopped`
  - 当前行为：
    - 统一从散落的 `println!/eprintln!` 收敛到同一日志层
    - 所有日志统一输出到 `stderr`
    - `stdout` 只保留给显式数据输出路径，例如 `--export-session-json`
  - 当前验证：
    - 新增 TDD 测试：
      - `logging`
    - `cargo test --manifest-path "apps/recorder-agent/Cargo.toml"` 全通过
    - 手工命令：
      - `target/debug/recorder-agent --db-path /tmp/pcuc-log-check.db --api-port 8802 --no-probe --print-events >/tmp/pcuc-log-check.out 2>/tmp/pcuc-log-check.err`
    - 手工结果：
      - `stdout = 0 bytes`
      - `stderr` 实际输出结构化日志行
  - 结论：
    - 路线图里的“基础日志和错误处理”已补到最小闭环
    - 当前不引入 `tracing` / 文件日志 / 日志轮转 / 诊断包，避免超出 Phase 1 范围

## Deferred TODOs

这部分只记录“当前先不继续展开，但后面必须回来的事项”，避免它们混进“已经闭环”的结论里。

- AMD bundled SDK 资产分发：
  - 当前代码已经支持从 `vendor/amd/ryzen-master-sdk` 或 `PCUC_RYZEN_MASTER_BUNDLED_ASSET_ROOT` 查找 bundled `Setup.exe`
  - 后续需要把最终产品实际采用的 AMD 资产落点冻结下来，确保终端用户不需要自己下载 SDK
- AMD 首次管理员 bootstrap 体验：
  - 当前代码已经有 `hardware-probe --check-amd-sdk` / `--bootstrap-amd-sdk` 与 `recorder-agent` 启动前 ensure
  - 后续需要在真正产品入口上把“一次性管理员动作”收口成明确流程，并补用户可见的失败提示
- AMD 干净宿主验证：
  - 需要在一台未预装 Ryzen Master Monitoring SDK 的 AMD Windows 机器上，验证“首次运行 -> 管理员 bootstrap -> 后续正常采样”的完整闭环
- AMD bundled 资产升级/修复策略：
  - 当前只收口了“缺失时 bootstrap”
  - 后续需要明确版本升级、repair / maintenance、路径漂移、驱动已注册但 SDK 目录损坏时的处理策略
- AMD GPU / ADLX 实机闭环：
  - 当前机器不适用
  - 后续需要在 AMD GPU Windows 验证机上补 `GPUPower` / `GPUTotalBoardPower` 的趋势、语义和 raw 对照
- Intel CPU / Intel PCM 实机闭环：
  - 当前机器不适用
  - 后续需要在 Intel Windows 验证机上补 `pcm-sensor-server + msr.sys` 的真实趋势与单位确认

## Done When

- 当前机器上的 CPU 功耗在管理员 sidecar 下不再依赖 `0` 值或模糊 raw key
- 当前机器上的 GPU 功耗至少有一个稳定 key 通过官方 provider 或明确 fallback 验证
- timeline / SQLite 能保留质量信息
- 文档中明确区分：
  - 稳定契约
  - raw 观察值
  - 已知不可靠值
- 当前完成口径不要求 Intel CPU 与 AMD GPU 机型的官方实机闭环
