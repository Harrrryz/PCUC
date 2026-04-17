# Phase 0 Validation Report

状态：进行中（WSL 部分链路已验证，Windows 最终验证待补）  
更新时间：2026-04-16

## Machine Profile

- CPU: AMD Ryzen 9 9900X 12-Core Processor
- GPU: 待补充（当前会话无法直接访问 Windows 图形侧信息）
- OS: WSL2 Linux (`Linux 6.6.87.2-microsoft-standard-WSL2`)

## Current Progress

- 已在 WSL 用户目录安装 `Rust 1.95.0` / `cargo 1.95.0` / `.NET SDK 10.0.202`
- 已创建 Rust workspace 根清单与 `crates/contracts`
- 已创建 `apps/hardware-probe` 正式目录代码与 xUnit 测试骨架
- 已创建 `apps/recorder-agent` 正式目录代码、迁移文件与 Rust 测试骨架
- IPC 已按 `NDJSON over stdout` 方案落代码，并在 WSL 中由 `recorder-agent -> hardware-probe` 实际消费 2 批样本
- SQLite 最小模型、`/health` 路由与事件/指标写入路径已在 WSL 中验证
- 最小读取出口已扩展到 `/sessions` 与 `/sessions/:session_id/timeline`，并在 WSL 中完成实时读取验证
- session 生命周期已补齐 `ended_at_utc` 写回，WSL 中已验证 `Ctrl-C` 后正常收口
- `cargo test --manifest-path apps/recorder-agent/Cargo.toml` 全通过
- `dotnet test apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj` 全通过（6/6）

## Verified

- [x] Rust recorder starts
- [x] C# hardware probe starts
- [x] Recorder ingests probe samples
- [x] Process start/exit events captured
- [ ] Foreground window changes captured
- [x] SQLite write succeeds
- [x] `/health` endpoint works

## WSL Evidence

- `hardware-probe --once` 已输出合法 JSON，样本数 58
- `recorder-agent` 实际打印 `probe sample batch: 58` 两次
- `/health` 返回 `{"status":"ok"}`
- `/sessions` 返回 2 条实际 session 记录
- `/sessions/<session_id>/timeline` 实际返回 `events=852`、`metric_samples=0`（本次验证以 `--no-probe` 启动）
- `Ctrl-C` 停止 recorder 后，`sessions.ended_at_utc` 实际写回：
  - `556b05a6-2563-4550-92ed-55717d583f93|2026-04-17T02:03:59.893190529+00:00|2026-04-17T02:04:09.664509034+00:00`
- SQLite 实际计数：
  - `events: 861`
  - `metric_samples: 116`

## Stable Metrics

- 在 WSL 中可稳定输出一组 `raw.*` 指标，不再出现 `NaN/Infinity` 导致的 JSON 序列化崩溃
- 当前观测到的稳定输出示例：
  - `raw.voltage.core_1_vid`
  - `raw.data.memory_used`
  - `raw.data.memory_available`
  - `raw.load.memory`

## Missing / Unreliable Metrics

- 当前会话不是 Windows 原生运行环境，无法验证真实前台窗口切换采集；当前只得到 `unsupported-non-windows` 占位事件
- 当前会话不是 Windows 原生运行环境，当前 sidecar 输出的 `raw.*` 指标只能证明链路成立，不能作为最终 Windows 传感器能力结论
- GPU 型号、GPU 温度/利用率/功耗覆盖率仍待 Windows 环境补录
- 指标规范化仍偏保守，当前大量样本落在 `raw.<type>.<name>`，后续需要在 Windows 实机输出上补充映射

## IPC Decision

- Chosen: `NDJSON over stdout`
- Why: 执行计划已冻结该方案；当前代码已按该协议实现 probe 输出解析与 recorder 消费路径，复杂度最低，满足 Phase 0 单机验证目标

## Phase 1 Recommendation

- Continue: `contracts` 契约、`hardware-probe` 模型/归一化器、`recorder-agent` 事件采集/SQLite/API 骨架
- Rework: 在可执行 Windows 环境下复核真实窗口采集、CPU/GPU 传感器映射、以及 recorder 默认 probe 命令发现策略
- Drop: 暂无
