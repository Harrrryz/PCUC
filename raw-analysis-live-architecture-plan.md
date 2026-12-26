# PCUC Raw / Analysis / Live UI 数据架构计划

> 2026-04-24 基于当前仓库代码校正后的结论：这份文档的总体方向是对的，但必须把“当前 Phase 2 已落地能力”和“后续实时架构目标”拆开理解。当前代码已经存在基于 raw 数据即时派生的 `/review-*` 读取面；因此 `Analysis Layer` 在现阶段首先是一个逻辑层和读取投影层，而不是已经落地完成的持久化 analysis 存储。`LiveState + WebSocket/SSE` 也应明确标成后续 phase，而不是当前默认工作项。

## 1. 背景

这份文档整理 PCUC 后续数据层和实时展示链路的设计方向。

之前讨论过三层：

```text
Raw Samples
Analysis Bundle
Prompt Context
```

进一步收敛后，当前建议不要把它理解成三个持久化数据层，也不要单独设计一个 UI 数据层。

更合适的方向是：

```text
Raw Layer
Analysis Layer
Consumer Projection
```

其中：

- `Raw Layer` 是事实层
- `Analysis Layer` 是理解层
- `Consumer Projection` 是输出形态，不一定落库

前端 UI、AI、报告导出都应该消费 `Analysis Layer`，必要时再下钻读取 raw 数据。

## 2. 核心结论

当前阶段只需要两个主要数据层：

```text
Raw
Analysis
```

不建议新增一个持久化的 UI 数据层。

原因：

- UI 还没有进入主战场，提前设计 UI 专属数据表容易过拟合
- UI 数据通常只是 analysis 的不同投影
- 如果同时维护 raw、analysis、ui 三套持久化数据，容易出现一致性问题
- PCUC 的核心是诊断和解释，不是复杂 BI 系统

一句话原则：

```text
Raw 是事实层，Analysis 是理解层，UI / AI / Export 都是消费层。
```

## 3. Raw Layer

Raw Layer 保存尽可能接近采集事实的数据。

它不应该承担复杂解释职责。

目标 raw 结构建议包含：

```text
sessions
telemetry
process_samples
events
```

但基于当前代码，必须明确区分“现状命名”和“目标命名”：

```text
当前 raw:
  sessions
  events
  metric_samples
  process_resource_samples

目标 raw:
  sessions
  telemetry
  process_samples
  events
```

### 3.1 sessions

记录一次测试会话的上下文。

建议方向：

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

说明：

- `pbo_settings` / `co_settings` / `cs_settings` 建议用 JSON text
- 不建议第一版拆成大量 BIOS 参数列
- 时间字段建议用 millisecond timestamp，方便范围查询和时间轴对齐

### 3.2 telemetry

记录硬件时间序列。

建议每 0.5 秒一条：

```text
2 rows/sec
7200 rows/hour/session
```

建议字段方向：

```text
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
extra_json
quality_flags_json
source_json
```

说明：

- 核心指标宽表化，方便 UI 图表和 analysis 查询
- 所有硬件指标列都应该允许 NULL
- 不同硬件传感器不一致，额外指标放 `extra_json`
- `quality_flags_json` 和 `source_json` 用于保留质量和来源信息

### 3.3 process_samples

记录关键进程状态。

不考虑磁盘字段：

```text
disk_read_mb_s
disk_write_mb_s
```

第一版建议字段：

```text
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

默认保存：

```text
Top 10 CPU 进程
Top 10 memory 进程
前台进程
用户标记的重要进程
```

说明：

- 当前 Rust 技术栈里的 `sysinfo` 可以拿 CPU 和内存
- CPU 占用需要连续刷新两次才有意义
- exe path 建议 hash 后保存，避免默认保存完整路径带来隐私问题
- `sample_reason` 记录为什么保存这条进程样本，例如 `top_cpu`、`top_memory`、`foreground`、`important`

### 3.4 events

记录离散事件。

建议字段方向：

```text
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

说明：

- events 只记录发生了什么，不记录连续状态
- `type` 建议用字符串，不要过早锁死 Rust enum
- `metadata_json` 保存事件差异字段
- `score` 用于排序、异常检测和摘要
- `visible` 控制 UI 默认是否展示

## 4. ForegroundAppChanged

当前项目里有 `ForegroundWindowChanged`。

这个事件来源于前台窗口标题变化，粒度太细。

问题：

- title 变化频繁
- 浏览器、IDE、聊天软件会产生大量噪声
- 标题可能包含隐私信息
- 对性能诊断直接价值有限

PCUC 更需要知道：

```text
用户当时主要在使用哪个 app / exe？
```

因此建议从 `ForegroundWindowChanged` 改为：

```text
ForegroundAppChanged
```

判断逻辑：

```text
如果 foreground pid 或 process_name 变化，则生成 ForegroundAppChanged
如果只是 window title 变化，则默认不生成可见事件
```

建议：

- `ForegroundAppChanged` 作为 Level 1 通用事件，默认可见
- 不默认保存完整窗口标题
- 如果未来需要，可保存 `window_title_hash` 或提供显式开关
- 同时在 `process_samples` 中把当前前台进程标记为 `foreground = true`

## 5. Analysis Layer

Analysis Layer 从 raw 数据生成面向理解的数据。

它不是 AI 专属层。

它应该同时服务：

- UI 时间轴
- 实时摘要
- 历史回看
- Markdown 报告
- JSON 导出
- AI prompt context

建议包含或生成：

```text
session_summary
timeline_view
metric_summary
anomaly_candidates
evidence_refs
analysis_bundles
```

但在当前仓库里，最先落地的 analysis / projection 已经是：

```text
review_overview
review_window
app_lanes
rankings
```

它们来自 `apps/recorder-agent/src/session/review.rs`，并通过：

```text
GET /sessions/:session_id/review-overview
GET /sessions/:session_id/review-window
GET /sessions/:session_id/app-lanes
GET /sessions/:session_id/rankings
```

暴露给桌面端。

所以这里更准确的说法应该是：

- 当前已经有“派生读取层”
- 但还没有“持久化 analysis bundles / evidence refs”体系
- `session_summary / timeline_view / metric_summary` 等名称首先是逻辑对象，不要求在本阶段先新增同名持久化表

### 5.1 session_summary

用于会话列表和会话详情头部。

示例内容：

```text
session_id
duration_ms
max_cpu_temp_c
max_gpu_temp_c
avg_cpu_package_power_w
max_cpu_package_power_w
foreground_apps
top_cpu_processes
top_memory_processes
important_events_count
anomaly_count
```

### 5.2 timeline_view

用于 UI 时间轴默认展示。

它可以由 raw events、telemetry、process_samples 聚合生成。

示例内容：

```text
time ranges
foreground app segments
visible events
metric highlights
process highlights
anomaly markers
```

### 5.3 metric_summary

用于图表旁边的摘要、报告和 AI 证据。

示例内容：

```text
range_start_ms
range_end_ms
metric_key
min
max
avg
p95
slope
peak_timestamp_ms
```

### 5.4 anomaly_candidates

用于记录候选异常，不一定代表最终结论。

示例：

```text
thermal_limit_suspected
power_limit_suspected
clock_drop_detected
high_cpu_process_detected
high_memory_process_detected
```

### 5.5 evidence_refs

Analysis 必须能回溯 raw 证据。

不要只保存无法验证的解释文本。

建议每个 analysis item 都能指回：

```text
session_id
range_start_ms
range_end_ms
source_table
source_row_id
metric_key
event_id
process_name
```

这样 UI 可以展示证据，AI 也可以引用证据。

## 6. Consumer Projection

Consumer Projection 不是第三个持久化数据层。

它只是不同消费者需要的输出形态。

消费者包括：

```text
UI
AI
Markdown report
JSON export
debug tools
```

### 6.1 UI Projection

UI 默认读取 analysis，而不是自己从 raw 里重新计算所有内容。

在当前仓库里，这条原则已经部分落地：

```text
desktop 默认读取 /review-overview /review-window /app-lanes /rankings
而不是自己从 /timeline 重新派生全部默认视图
```

默认 UI 应该消费：

```text
session_summary
timeline_view
metric_summary
anomaly_candidates
evidence_refs
```

只有用户下钻时，UI 才读取 raw：

```text
telemetry range
process_samples range
events range
```

推荐原则：

```text
默认视图读 Analysis
细节下钻读 Raw
```

### 6.2 AI Projection

AI 不应该直接读全部 raw。

AI 应该读取经过裁剪和脱敏的 analysis context。

示例：

```text
selected_time_range
session_context
key_events
metric_summaries
anomaly_candidates
evidence_refs
privacy_filtered_process_names
```

### 6.3 Export Projection

导出可以有不同模式：

```text
CSV raw export
JSON analysis bundle
Markdown report
```

其中：

- CSV 更接近 raw
- JSON analysis bundle 给二次分析或 AI
- Markdown report 给人阅读

## 7. 实时展示链路

这一节是后续实时 phase 的架构方向，不是当前 `Phase 2` 默认工作项。

前端要做类似 AppControl 的实时监控面板，不需要单独 UI 数据层。

关键是：

```text
实时 UI 不应该等数据库写入后再读回。
```

推荐链路：

```text
hardware-probe / process sampler
        |
        v
recorder-agent ingest
        |
        +--> live cache / live analysis
        |        |
        |        v
        |     WebSocket / SSE -> frontend
        |
        +--> write buffer
                 |
                 v
              SQLite
```

也就是说：

```text
UI 实时数据来自内存 LiveState
SQLite 负责持久化和历史回看
```

## 8. LiveState

这一节同样是后续实时 phase 的设计占位。

当前代码现状是：

```text
Phase 2 仍以 SQLite + HTTP pull 的历史回看为主
尚未引入 LiveState / WebSocket / SSE
```

recorder-agent 内部建议维护一个 `LiveState`。

它保存在内存中，用于低延迟实时 UI。

建议内容：

```text
recent_telemetry_ring_buffer
recent_process_samples_ring_buffer
current_foreground_app
current_top_cpu_processes
current_top_memory_processes
current_active_alerts
probe_status
recording_status
last_sample_timestamp_ms
```

建议窗口：

```text
recent telemetry: 最近 60 秒
recent process samples: 最近 10-30 秒
events: 最近 1-5 分钟或最近 N 条
```

LiveState 的职责：

- 支撑实时 dashboard
- 支撑实时图表
- 支撑低延迟当前状态
- 支撑轻量实时告警

LiveState 不替代 SQLite。

程序重启后，历史数据仍然从 SQLite 读取。

## 9. Live Analysis 和 Persisted Analysis

Analysis 可以分成两种：

```text
Live Analysis
Persisted Analysis
```

### 9.1 Live Analysis

Live Analysis 在内存中实时计算。

用于当前 UI。

它只做轻量计算：

```text
current values
rolling max/min
top processes
foreground app
simple threshold alerts
probe health
```

目标是低延迟。

不要在 live path 里做重分析、复杂报告或 AI bundle。

### 9.2 Persisted Analysis

Persisted Analysis 在会话结束后或用户请求时生成。

用于：

```text
历史回看
报告
AI 分析
跨 session 对比
```

它可以做更重的计算：

```text
异常区间检测
峰值和谷值
斜率变化
事件密度
前台 app 段聚合
进程影响分析
AI analysis bundle
```

## 10. API 建议

### 10.1 实时 API

建议增加：

```text
GET /status
```

这个接口当前仓库已经存在。

它用于返回 recorder 状态、probe 状态、采样频率等。

```text
GET /live/summary
```

返回当前整理过的实时摘要：

```text
cpu_temp
cpu_power
gpu_temp
gpu_power
foreground_app
top_cpu_processes
top_memory_processes
active_alerts
```

```text
GET /live/telemetry?window_ms=60000
```

返回最近 60 秒硬件曲线。

```text
GET /live/processes?window_ms=10000
```

返回最近 10 秒 Top 进程。

```text
GET /live/events?limit=100
```

返回最近事件。

### 10.2 实时推送

实时 UI 推荐使用：

```text
WebSocket
```

或：

```text
SSE
```

不要让前端每 500ms 轮询 SQLite。

推荐消息类型：

```text
telemetry_batch
process_sample_batch
event_batch
live_summary
status_changed
```

### 10.3 历史 API

当前仓库已经存在的正式历史读取包括：

```text
GET /sessions
GET /sessions/:session_id/timeline
GET /sessions/:session_id/review-overview
GET /sessions/:session_id/review-window
GET /sessions/:session_id/app-lanes
GET /sessions/:session_id/rankings
```

后续如果要补充更统一的 analysis / raw 导出接口，再考虑保留或新增：

```text
GET /sessions/:session_id/analysis
GET /sessions/:session_id/raw/telemetry?start_ms=&end_ms=
GET /sessions/:session_id/raw/processes?start_ms=&end_ms=
GET /sessions/:session_id/raw/events?start_ms=&end_ms=
```

历史 UI 默认读：

```text
当前阶段：
  /sessions/:session_id/review-overview
  /sessions/:session_id/review-window
  /sessions/:session_id/app-lanes
  /sessions/:session_id/rankings

后续如果真的需要统一 analysis 聚合出口，
再考虑 /sessions/:session_id/analysis
```

用户下钻时再读：

```text
/sessions/:session_id/raw/...
```

## 11. 延迟控制

如果实时 UI 等待：

```text
采集 -> 写库 -> 前端轮询 -> 查询 -> 渲染
```

延迟可能变成：

```text
1s - 3s+
```

推荐改为：

```text
采集 -> recorder-agent ingest -> 更新 LiveState -> WebSocket/SSE 推送 UI
                       |
                       +-> 异步批量写 SQLite
```

这样 UI 延迟主要由采样间隔决定。

如果 telemetry 每 500ms 采样，实际 UI 延迟目标可以是：

```text
500ms - 800ms
```

降低延迟的关键措施：

1. 实时数据走内存 LiveState
2. UI 使用 WebSocket 或 SSE
3. SQLite 批量写入
4. SQLite 开 WAL
5. UI 打开时先连接 live stream，再异步拉最近历史补齐图表
6. live path 只做轻量 analysis
7. 重分析放到会话结束后或用户请求时执行

## 12. SQLite 写入建议

SQLite 仍然适合作为主存储。

建议：

```text
WAL mode
批量 insert
事务包裹批次
按 session_id + timestamp_ms 建索引
```

不要每条 telemetry 都单独 commit。

推荐 flush 策略：

```text
每 500ms 或 1s flush 一批
或积累到 N 条样本 flush
```

注意：

- SQLite 是事实落盘
- SQLite 不应该是实时 UI 的唯一数据源
- 实时 UI 读取 LiveState
- 历史回看读取 SQLite + persisted analysis

## 13. 前端实时展示是否可行

可行。

前端类似 AppControl 的实时面板可以这样取数：

```text
实时首页 / Dashboard
  读 live summary

实时图表
  读 recent telemetry stream

实时进程列表
  读 live top processes

事件时间轴
  读 event stream + analysis annotations
```

不需要持久化 UI 数据层。

前端只需要：

```text
订阅 live data
读取 analysis
必要时查询 raw range
```

## 14. 推荐最终架构

最终推荐：

```text
Raw Storage
  sessions
  telemetry
  process_samples
  events

Analysis
  live snapshot
  persisted analysis bundles
  anomaly candidates
  evidence refs

Consumers
  UI
  AI
  export
```

数据流：

```text
采集器
  -> recorder-agent ingest
    -> LiveState / Live Analysis
    -> WebSocket / SSE 给 UI
    -> SQLite Raw Storage
    -> Persisted Analysis
    -> AI / Report / Historical UI
```

核心原则：

```text
实时看板 = Live Analysis + Recent Raw
历史回看 = Persisted Analysis + Raw Range
AI/报告 = Analysis Bundle + Evidence Refs
```

## 15. 与前一份数据模型计划的关系

前一份文档：

```text
data-model-redesign-plan.md
```

主要讨论表结构如何从：

```text
sessions
events
metric_samples
```

演进到：

```text
sessions
telemetry
process_samples
events
```

本文件补充的是：

```text
这些 raw 表上面应该如何组织 analysis、live state 和前端实时读取。
```

两份文档不是互相替代关系。

结合当前仓库的实际落地，建议实现顺序调整为：

1. 先校正 raw schema：明确 `metric_samples -> telemetry`、`process_resource_samples -> process_samples` 的迁移策略
2. 在不破坏 `/review-*` 响应形状的前提下，把 review builder 的底层读取逐步切到新 raw 结构
3. 继续让 UI 默认读派生 projection，细节下钻才读 raw range
4. 只有在 export / AI / cross-session comparison 真正需要时，再补持久化 `analysis_bundles / evidence_refs`
5. `LiveState`、`live summary`、`live stream API` 放到实时 phase 单独推进
6. AI prompt context 最终从 analysis bundle 派生，而不是直接读全量 raw
