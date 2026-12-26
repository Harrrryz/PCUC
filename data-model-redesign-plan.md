# PCUC 数据结构重构计划

> 2026-04-24 基于当前仓库代码校正后的结论：这份文档的方向基本正确，但原文把“当前已落地能力”和“下一阶段目标结构”混在了一起。需要明确三点：1. 当前仓库已经有 `process_resource_samples`，不是只有 `sessions / events / metric_samples`；2. 当前桌面端正式读取的是 `/review-*` 派生读取面，不是直接等未来 `timeline-v2`；3. `telemetry / process_samples / ForegroundAppChanged` 仍然是下一阶段 raw schema 与事件模型目标，不是当前已完成状态。

## 1. 背景

当前 PCUC 项目使用的技术栈是：

- Rust recorder-agent
- SQLite / rusqlite
- C# hardware-probe sidecar
- JSON contract crate
- 本地 HTTP API

当前 raw 数据结构主干已经有四类对象，其中前三类来自 `apps/recorder-agent/migrations/0001_init.sql`，第四类由 `apps/recorder-agent/src/db.rs` 在打开数据库时兼容创建：

- `sessions`
- `events`
- `metric_samples`
- `process_resource_samples`

其中：

- `sessions` 记录一次录制会话的基础信息
- `events` 记录进程启动、退出、前台窗口变化等离散事件
- `metric_samples` 以 key-value 形式记录硬件遥测数据
- `process_resource_samples` 记录受控的进程级 CPU / RSS 样本，当前主要服务 `rankings`

当前结构能跑通 MVP，并且已经能支撑 `/review-overview`、`/review-window`、`/app-lanes`、`/rankings` 这些派生读取面；但 raw schema 仍不够适合后续做统一时间轴分析、图表展示、AI 解释和测试会话对比。

目标是把数据模型调整成更符合 PCUC 产品方向的结构：

- `sessions`
- `telemetry`
- `process_samples`
- `events`

## 2. 当前结构问题

### 2.1 metric_samples 过于通用

当前硬件数据结构是：

```text
metric_samples
  session_id
  timestamp_utc
  metric_key
  metric_value
  unit
  quality_flag
```

优点是灵活，缺点是后续查询复杂。

例如要画：

- CPU 温度
- CPU package power
- effective clock
- GPU power

需要对 `metric_key` 做多次过滤、聚合或 pivot。对于 UI 图表、AI 分析包和时间轴对齐都不够直接。

### 2.2 还没有统一的 process_samples 模型

当前 recorder 已经会用 `sysinfo` 做进程快照，并同时产出两类结果：

- `ProcessStarted`
- `ProcessExited`
- `process_resource_samples`

也就是说，仓库已经不是“完全没有进程连续样本”的状态；但当前落地的 `process_resource_samples` 仍然只是一个过渡表，能力明显不足：

- 只有 `process_name / pid / cpu_percent / rss_bytes / sample_reason`
- 还没有 `foreground`
- 还没有 `exe_path_hash`
- 还没有 `parent_pid`
- 还没有更稳定的 app identity
- 还没有和 `ForegroundAppChanged` 共享统一建模

因此问题的准确表述应该是：

```text
当前已经有 process resource samples，
但还没有一个面向产品长期语义的 process_samples 模型。
```

也就是说现在不能直接回答：

- 某个时间点哪个 exe 占 CPU 最高？
- 某个时间点哪个 exe 占内存最高？
- 前台进程当时 CPU / 内存是多少？
- 某个重要进程在整个测试过程中资源占用如何？

### 2.3 events 混合了不同价值的事件

当前 `events` 表里混合了：

- 进程启动
- 进程退出
- 前台窗口变化

其中 `ForegroundWindowChanged` 粒度太细。窗口标题变化经常很多，但多数对性能分析帮助不大，还可能带来隐私风险。

PCUC 更关心的是：

```text
用户当时主要在使用哪个 app / exe？
```

因此应该从 `ForegroundWindowChanged` 转向 `ForegroundAppChanged`。

## 3. 目标数据结构

目标结构建议分为四张核心表：

```text
sessions
telemetry
process_samples
events
```

职责划分：

```text
sessions
```

记录一次测试会话的上下文。

```text
telemetry
```

记录硬件时间序列，建议每 0.5 秒一条。

```text
process_samples
```

记录进程状态采样，建议每 1 秒一条，只保存 Top N 和重要进程。

```text
events
```

记录离散事件，用于时间轴标记和后续分析。

## 4. sessions 设计方向

`sessions` 表应该记录一次测试会话，而不仅仅是录制开始和结束时间。

建议包含：

```text
session_id
start_time_ms
end_time_ms
cpu_model
motherboard
bios_version
pbo_settings
co_settings
cs_settings
thermal_limit
notes
probe_status
end_reason
```

设计建议：

- 时间字段建议从 UTC string 改成 `INTEGER timestamp_ms`
- `pbo_settings` / `co_settings` / `cs_settings` 建议先用 JSON text
- 不建议第一版把 BIOS 设置拆成大量列
- 不同平台 BIOS 字段差异很大，JSON 更稳

当前字段里的：

```text
started_at_utc
ended_at_utc
```

可以迁移为：

```text
start_time_ms
end_time_ms
```

如果短期兼容成本较高，也可以先保留旧字段，同时新增 ms 字段。

## 5. telemetry 设计方向

`telemetry` 用于替代当前大部分 `metric_samples` 查询场景。

建议宽表结构：

```text
telemetry
  session_id
  timestamp_ms
  cpu_tctl_tdie_c
  ccd0_tdie_c
  ccd1_tdie_c
  cpu_package_power_w
  cpu_core_power_w
  soc_power_w
  effective_clock_max_mhz
  effective_clock_avg_mhz
  core_clock_max_mhz
  core_vid_max_v
  core_vid_avg_v
  ppt_percent
  tdc_percent
  edc_percent
  gpu_power_w
  gpu_temp_c
  fan_cpu_rpm
```

采样建议：

```text
每 0.5 秒一条
```

也就是：

```text
2 rows/sec
7200 rows/hour/session
```

SQLite 完全可以承受这个量级。

设计建议：

- 所有指标列都应该允许 NULL
- 不同硬件不一定都有所有指标
- 核心指标用宽表字段
- 非核心或未来扩展指标可以放 JSON

建议额外保留弹性字段：

```text
extra_json
quality_flags_json
source_json
```

原因：

- 硬件传感器差异很大
- C# sidecar 可能拿到很多机器特有指标
- 不应该每加一个传感器都迁移表
- 但核心图表字段仍然需要宽表，方便查询和展示

## 6. process_samples 设计方向

新增 `process_samples`，用于记录每秒关键进程状态。

不考虑磁盘字段：

```text
disk_read_mb_s
disk_write_mb_s
```

第一版建议字段：

```text
process_samples
  session_id
  timestamp_ms
  pid
  process_name
  exe_path_hash
  cpu_percent
  memory_mb
  foreground
  sample_reason
```

当前技术栈是否支持：

- `sysinfo` 可以拿到进程 CPU 占用
- `sysinfo` 可以拿到进程内存占用
- `sysinfo` 可以拿到 exe path，但路径建议 hash 后保存
- CPU 占用需要连续刷新两次才有意义，第一次可能是 0 或不准

默认保存策略：

```text
Top 10 CPU 进程
Top 10 memory 进程
前台进程
用户标记的重要进程
```

`sample_reason` 用于解释为什么保存这条记录。

可选值：

```text
top_cpu
top_memory
foreground
important
```

如果一个进程同时满足多个原因，可以用 JSON 或逗号字符串，例如：

```text
top_cpu,foreground
```

后续如果要更规范，可以改成：

```text
sample_reason_json
```

## 7. events 设计方向

`events` 只记录离散事件，不记录连续状态。

建议结构：

```text
events
  session_id
  event_id
  timestamp_ms
  type
  pid
  process_name
  app_name
  foreground
  metadata_json
  score
  visible
```

设计建议：

- `type` 用字符串，不建议用 Rust enum 锁死
- `metadata_json` 存不同事件的额外字段
- `score` 用于后续排序、异常检测和 AI 摘要
- `visible` 控制是否默认展示在时间轴上
- 低价值事件可以保留但默认不展示

## 8. ForegroundAppChanged 取代 ForegroundWindowChanged

当前项目里有 `ForegroundWindowChanged`，来源是 Windows 当前前台窗口标题。

这个事件粒度太细，问题是：

- title 变化太频繁
- 浏览器、IDE、聊天软件会产生大量噪音
- 标题可能包含隐私信息
- 对性能分析直接价值有限

建议改成：

```text
ForegroundAppChanged
```

判断逻辑：

```text
如果 foreground pid 或 process_name 变化，则生成 ForegroundAppChanged
如果只是 window title 变化，则默认不生成可见事件
```

`ForegroundAppChanged` 作为 Level 1 通用事件，默认可见。

示例：

```text
Chrome -> Cinebench
Explorer -> Game
IDE -> Terminal
```

这些对 PCUC 有价值，因为它们能解释硬件波动前后用户在做什么。

不建议默认保存完整窗口标题。

如果未来确实需要，可以只保存：

```text
window_title_hash
```

或增加用户显式开关。

## 9. Level 1 事件范围

Level 1 事件应该只包含所有软件都能通用识别的事件。

建议第一版包括：

```text
ProcessStarted
ProcessExited
ForegroundAppChanged
UserMark
SessionStarted
SessionEnded
```

后续可以加入：

```text
HighCpuProcessDetected
HighMemoryProcessDetected
ThermalLimitSuspected
PowerLimitSuspected
ClockDropDetected
```

但这些更像分析层事件，可以稍后再做。

## 10. 与当前代码的对应关系

当前相关代码路径：

```text
apps/recorder-agent/migrations/0001_init.sql
apps/recorder-agent/src/session/models.rs
apps/recorder-agent/src/session/storage.rs
apps/recorder-agent/src/events/process_watcher.rs
apps/recorder-agent/src/events/process_diff.rs
apps/recorder-agent/src/events/window_watcher.rs
apps/recorder-agent/src/app/mod.rs
crates/contracts/src/lib.rs
apps/hardware-probe/Models/ProbeEnvelope.cs
apps/hardware-probe/Services/Normalization/MetricKeyNormalizer.cs
```

当前硬件 raw 数据流：

```text
C# hardware-probe
  -> ProbeEnvelope
  -> Rust recorder-agent
  -> metric_samples
```

目标硬件 raw 数据流：

```text
C# hardware-probe
  -> ProbeEnvelope
  -> Rust recorder-agent
  -> telemetry 宽表
```

当前进程数据流：

```text
sysinfo process snapshot
  -> diff
  -> ProcessStarted / ProcessExited events
  -> select_process_resource_samples
  -> process_resource_samples
```

目标进程数据流：

```text
sysinfo process snapshot
  -> process_samples 每秒采样
  -> diff 仍然生成 ProcessStarted / ProcessExited events
```

当前 review 读取面数据流：

```text
sessions + events + metric_samples + process_resource_samples
  -> build_review_overview / build_review_window / build_app_lane_collection / build_ranking_panel
  -> /review-overview /review-window /app-lanes /rankings
```

因此这个重构的重点不是“先发明新的 UI 读取协议”，而是：

```text
先把 raw schema 变得更合理，
再在不破坏 /review-* 读取面的前提下切换底层来源。
```

当前前台窗口数据流：

```text
GetForegroundWindow + GetWindowTextW
  -> ForegroundWindowChanged
```

目标前台应用数据流：

```text
GetForegroundWindow
  -> 获取 foreground pid
  -> 查询 pid 对应 process_name / exe
  -> 如果 app 变化，生成 ForegroundAppChanged
  -> 同时在 process_samples 标记 foreground = true
```

## 11. SQLite 索引建议

至少需要：

```sql
CREATE INDEX idx_telemetry_session_time
ON telemetry(session_id, timestamp_ms);

CREATE INDEX idx_process_samples_session_time
ON process_samples(session_id, timestamp_ms);

CREATE INDEX idx_process_samples_session_process_time
ON process_samples(session_id, process_name, timestamp_ms);

CREATE INDEX idx_events_session_time
ON events(session_id, timestamp_ms);

CREATE INDEX idx_events_session_visible_time
ON events(session_id, visible, timestamp_ms);
```

## 12. 迁移策略建议

建议不要一次性大规模重构。

推荐顺序：

### Phase 1：新增表，不删除旧表

新增：

```text
telemetry
process_samples（或先扩展现有 process_resource_samples，再决定是否改名）
```

保留：

```text
metric_samples
process_resource_samples
events
```

先让新写入逻辑跑起来。

### Phase 2：telemetry 写入替代 metric_samples 查询

C# sidecar 仍然可以输出 key-value `ProbeEnvelope`。

Rust recorder-agent 负责把 key-value 映射到 telemetry 宽表字段。

例如：

```text
cpu.package.temp -> cpu_tctl_tdie_c 或 cpu_package_temp_c
cpu.ppt.power -> cpu_package_power_w
gpu.package.power -> gpu_power_w
gpu.core.temp -> gpu_temp_c
```

具体映射可以单独建一个 Rust mapping function。

### Phase 3：把现有 process_resource_samples 扩展到 process_samples 语义

每 1 秒：

- refresh sysinfo
- 计算进程 CPU / memory
- 选出 Top 10 CPU
- 选出 Top 10 memory
- 加入 foreground process
- 加入 important processes
- 去重后写入 `process_samples`，或者先双写到 `process_resource_samples + process_samples`

这一步要特别注意：

- 当前 `rankings` 已经依赖 `process_resource_samples`
- 不要先删旧表再改读取
- 最安全的方式是先补字段、再双写、再切换 review builder

### Phase 4：ForegroundAppChanged 替换 ForegroundWindowChanged

先新增事件类型：

```text
ForegroundAppChanged
```

然后停止默认写入 `ForegroundWindowChanged`，或将其：

```text
visible = false
score = low
```

### Phase 5：API 调整

当前正式读取面已经不只剩 `timeline`，还包括：

```text
/review-overview
/review-window
/app-lanes
/rankings
```

因此重构时不应该把“API 调整”理解成先重做 UI 协议。

当前旧 raw 读取：

```text
events
metric_samples
```

目标 raw 读取：

```text
events
telemetry
process_samples
```

推荐策略：

```text
优先保持 /review-* 的响应形状稳定
先把 recorder 内部的 review builder 切到新 raw 表
如果确实需要新的 raw 导出，再单独新增 timeline-v2 或 raw-v2
```

## 13. 关键取舍

### 为什么 telemetry 用宽表？

因为 PCUC 的核心场景是时间轴、图表和分析，不是通用 metrics database。

宽表更适合：

- 画图
- 范围查询
- AI summary
- session 对比
- 性能诊断

### 为什么仍然保留 JSON 弹性字段？

因为硬件传感器差异很大。

只用宽表会导致频繁 migration。

推荐方式是：

```text
核心指标宽表化
额外指标 JSON 化
```

### 为什么 process_samples 不保存所有进程？

因为全量进程每秒保存会产生大量低价值数据。

PCUC 不是任务管理器历史数据库，应该只保存对诊断有价值的进程：

- Top CPU
- Top memory
- foreground
- important

### 为什么不继续强调 ForegroundWindowChanged？

因为窗口标题变化不是 PCUC 的核心分析对象。

PCUC 真正需要的是：

```text
用户切到了哪个 app
```

而不是：

```text
窗口标题从 A 变成 B
```

所以应转为 `ForegroundAppChanged`。

## 14. 最终推荐结构

最终建议核心结构：

```text
sessions
  记录测试上下文

telemetry
  记录硬件时间序列，0.5 秒一条

process_samples
  记录关键进程状态，1 秒一条

events
  记录离散事件和时间轴标记
```

推荐事件策略：

```text
ProcessStarted              visible = true/medium
ProcessExited               visible = true/medium
ForegroundAppChanged        visible = true/high
ForegroundWindowChanged     不建议默认保存，或 visible = false
UserMark                    visible = true/high
```

推荐采样策略：

```text
telemetry: 500ms
process_samples: 1000ms
events: event-driven 或 poll diff
```

## 15. 给 Codex 的实现提示

实现时优先改这些位置：

```text
apps/recorder-agent/migrations/
apps/recorder-agent/src/session/models.rs
apps/recorder-agent/src/session/storage.rs
apps/recorder-agent/src/events/process_watcher.rs
apps/recorder-agent/src/events/window_watcher.rs
apps/recorder-agent/src/app/mod.rs
crates/contracts/src/lib.rs
```

不要第一步就删除旧表。

推荐先：

1. 新增 migration
2. 补齐或扩展现有 Rust model
3. 新增 storage insert/load 方法，并和现有 `process_resource_samples` 保持兼容
4. 新增 telemetry mapping 函数
5. 扩展 process sampling 函数，把 foreground / identity 等长期字段补进来
6. 先切换 recorder 内部 review builder 的底层读取来源，保持 `/review-*` 兼容
7. 如果需要，再新增 raw 导出接口（例如 `timeline-v2` 或 `raw-v2`）
8. 补测试
9. 最后再考虑弃用旧 `metric_samples` / `process_resource_samples`

```text
核心原则：
先兼容写入，再替换读取，最后清理旧结构。
```
