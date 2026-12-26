# PCUC 技术栈与架构方案

版本：v0.1  
状态：草案  
更新时间：2026-04-17

## 1. 文档目标

本文档定义 PCUC 的建议技术栈、分层架构、关键框架、数据存储方案和技术取舍，目标是支持以下产品要求：

1. Windows 优先
2. 本地优先
3. 低打扰后台采集
4. 高可解释时间轴分析
5. 为未来 AI 分析保留结构化接口

## 2. 技术选型原则

1. 优先保证 Windows 采集能力和稳定性。
2. 优先保证默认链路不依赖第三方付费工具。
3. 优先保证本地可部署和可维护性。
4. 对复杂度敏感，首发避免三套数据库、两套消息总线、复杂插件运行时。
5. UI 与采集服务分离，避免 UI 影响录制稳定性。

## 3. 推荐总架构

### 3.1 架构分层

建议采用五层结构：

1. `Recorder Agent`
2. `Hardware Probe Sidecar`
3. `Data Store`
4. `Desktop App`
5. `Analysis Layer`

### 3.2 分层职责

#### Recorder Agent

负责会话管理、事件采集、sidecar 协调、缓冲、写入和本地接口暴露。

#### Hardware Probe Sidecar

负责默认硬件遥测采样，并向 Recorder Agent 提供统一的指标输出。

#### Data Store

负责原始证据、派生回看对象、异常片段和分析包的持久化。

#### Desktop App

负责回看工作台、缩略图、硬件波形、标记轨、应用泳道、过滤、导出和 AI 面板。

#### Analysis Layer

负责异常检测、摘要生成、报告生成和后续 AI 输入组装。

### 3.3 建议运行形态

1. 后台录制器独立运行。
2. 默认硬件探针以 sidecar 形式独立运行。
3. 桌面 UI 按需打开。
4. UI 通过本地接口读取 Recorder Agent。
5. 外部适配器作为可选模块挂接到 Recorder Agent。

## 4. 核心技术栈建议

## 4.1 后台采集与本地服务

推荐选型：

- 语言：`Rust`
- 运行时：原生二进制
- 进程形态：后台常驻进程 + 本地 `HTTP` / `WebSocket` 接口
- 关键库方向：
  - 异步运行时：`Tokio`
  - 本地 API：`Axum`
  - 序列化：`Serde`
  - SQLite：`sqlx`
  - 结构化日志：`tracing`

选择理由：

1. Rust 更适合作为长期核心引擎语言，便于控制性能、并发和内存占用。
2. 原生二进制部署简单，适合做低打扰后台录制器。
3. 事件采集、存储协调、本地 API 和分析主链路都适合放在 Rust 内统一管理。
4. 与 Tauri 生态天然相邻，后续桌面端整合成本更低。

不建议首发使用纯 Rust 承担所有采集职责，原因是：

1. Windows 事件采集适合放在 Rust，但硬件遥测这部分在 .NET 生态里更务实。
2. 纯 Rust 会迫使项目在首发阶段自己啃大量硬件库绑定和兼容性细节。
3. 会让关键路径同时承受底层硬件集成和产品交付两类风险。

## 4.2 默认硬件探针 sidecar

推荐选型：

- 语言：`C#`
- 运行时：`.NET 10 LTS`
- 进程形态：独立 sidecar 进程
- 核心依赖：`LibreHardwareMonitorLib`
- 功耗精度增强：`AMD Ryzen Master Monitoring SDK`、`AMD ADLX`、`NVIDIA NVML`
- 对外协议：本地 `HTTP`、命名管道或 `stdio` JSON-RPC

选择理由：

1. `LibreHardwareMonitorLib` 位于 .NET 生态，复用成本最低。
2. 将硬件探针独立成 sidecar，可把硬件兼容性风险从主录制器中隔离出来。
3. 即使 sidecar 异常，也可以让 Rust 主链路保持存活并进入降级模式。
4. 未来若要替换为纯 Rust 探针或厂商 SDK 适配器，也能保持主链路稳定。
5. 对功耗这类精度敏感指标，不应只依赖 `LibreHardwareMonitor` 的单一路径；更稳妥的策略是在 sidecar 内建立 provider 优先级链，优先使用厂商 SDK，`LibreHardwareMonitor` 只做 fallback。

## 4.3 桌面壳与前端

推荐选型：

- 桌面壳：`Tauri 2`
- 前端框架：`React 19`
- 语言：`TypeScript`
- 构建工具：`Vite`
- 状态管理：`Zustand`
- 服务端状态：`TanStack Query`
- 图表：`Apache ECharts`
- 样式方案：`CSS Modules` + `CSS Variables`

选择理由：

1. Tauri 体积小，桌面包装轻。
2. React 生态适合做复杂时间轴交互、图表联动和 AI 对话面板。
3. ECharts 对大数据量折线和时间轴联动支持成熟。
4. `CSS Modules` 与 `CSS Variables` 比引入重型设计系统更克制，适合首发阶段。

为什么不建议首发用 Electron：

1. 包体和内存开销更大。
2. 对一个后台分析工具来说收益不成比例。

## 4.4 数据存储

推荐首发方案：

- 主数据库：`SQLite`
- 模式：`WAL`
- 访问方式：`sqlx` 或 `rusqlite`

选择理由：

1. 部署简单。
2. 单机写入稳定。
3. 不需要额外安装数据库。
4. 足够支撑 MVP 的录制、查询和导出。

关于 `DuckDB` 的建议：

- 不建议作为 MVP 主写库。
- 建议作为后续分析加速层或离线分析导出层。

原因：

1. DuckDB 在时间序列分析和 `ASOF JOIN` 上非常强。
2. 但 MVP 更需要稳定写入和低运维复杂度。
3. 先用 SQLite 打通主链路更符合 `KISS` 和 `YAGNI`。

## 4.5 日志与诊断

推荐选型：

- Rust 主链路：`tracing` + `tracing-subscriber`
- C# sidecar：`Serilog`
- 日志输出：文件 + 控制台 + 可选调试窗口

选择理由：

1. 便于排查数据源异常和采样问题。
2. 便于后续导出诊断包。

## 4.6 测试栈

推荐选型：

- Rust 单元测试：`cargo test`
- Rust 断言与快照：按需使用 `insta`
- C# sidecar 测试：`xUnit`
- C# 断言：`FluentAssertions`
- 前端单元测试：`Vitest` + `React Testing Library`
- UI 集成测试：`Playwright`

选择理由：

1. Rust、C# 和前端都使用各自生态成熟的测试工具。
2. Playwright 适合验证关键路径交互。

## 5. 数据采集方案

## 5.1 进程事件

推荐优先级：

1. 首选：`ETW` 的进程相关事件
2. 备选：快照 diff 或其他兼容性 fallback

选择理由：

1. ETW 时间精度更好，更适合瞬态分析。
2. Rust 主录制器可优先围绕 ETW 建模，兼容 fallback 只作为开发初期或降级路径。

记录字段建议：

- 时间戳
- 事件类型
- PID
- 父进程 ID
- 进程名
- 路径
- 发布者或签名信息（可选）
- 退出码（可选）

关键约束：

1. 所有 `.exe` 生命周期原始事件都进入 `raw evidence` 层。
2. UI 的过滤与排行不能反向决定是否记录。
3. 主视图不应直接消费全量原始事件流。

## 5.2 前台窗口变化

推荐方案：

- `SetWinEventHook`
- 必要时配合低频轮询兜底

选择理由：

1. 能更及时感知焦点窗口变化。
2. 比单纯轮询更节制。

记录建议：

1. 补齐 `pid`、`process_name`、`window_title`、`exe_path`
2. 在读取层或派生层生成 `focus segments`

## 5.3 硬件遥测

默认方案：

- `C# sidecar + LibreHardwareMonitorLib`

增强方案：

- `HWiNFO Shared Memory Adapter`
- `Vendor Power Providers`
  - AMD CPU：`Ryzen Master Monitoring SDK`
  - AMD GPU：`ADLX`
  - NVIDIA GPU：`NVML`

选择理由：

1. 通过 sidecar 复用 LibreHardwareMonitor 可以覆盖温度、风扇、负载、电压、时钟等关键指标。
2. HWiNFO 在部分主板和高级传感器维度更强，但不能成为默认强依赖。
3. 功耗指标应区分“通用可读”和“高精度可信”两层：前者可由 `LibreHardwareMonitor` 提供，后者优先走厂商 SDK。

注意事项：

1. 不同硬件可读指标不一致，数据层必须允许缺失。
2. 同一指标可能存在多个候选来源，必须建立优先级和来源标识。
3. sidecar 输出必须被标准化为统一指标模型，不能把 .NET 类型细节泄漏给 Rust 主链路。
4. 对 `0`、`255` 这类明显可疑值，sidecar 需要做质量判定，不能直接作为稳定功耗或温度样本输出。
5. Phase 1 应冻结 power provider 优先级链：
   - AMD CPU：`Ryzen Master Monitoring SDK`，稳定 key 优先为 `cpu.ppt.power`
   - AMD GPU：`ADLX`，稳定 key 优先为 `gpu.package.power` / `gpu.board.power`
   - NVIDIA GPU：`NVML`，稳定 key 优先为 `gpu.package.power`
   - Fallback：`LibreHardwareMonitor`，保留 `quality_flag=fallback`
6. Phase 1 的 `quality_flag` 最小枚举冻结为：`valid`、`fallback`、`invalid_zero`、`sentinel_value`、`unsupported`。
7. `0` 不自动视为有效功耗值，`255` 视为 sentinel value，`NaN/Infinity` 与非法范围值应直接丢弃，不进入稳定样本流。
8. 2026-04-17 当前验证机型实际为 `AMD CPU + NVIDIA GPU`，因此当前机的 GPU 高精度功耗路径应优先走 `NVML`，而不是 `ADLX`。

## 5.4 进程资源采样

推荐策略：

1. 不对所有进程做全时段连续 `CPU/内存` 高密度采样
2. 连续采样覆盖：
   - 前台进程
   - `CPU Top N`
   - 内存 `Top N`
   - 新启动进程的短期 burst
   - 已被异常窗口命中的关联进程

原因：

1. 用户要求保留所有 `.exe` 生命周期证据，但这不等于所有进程都需要连续资源曲线。
2. 对所有进程持续采样会让磁盘、内存和读取成本迅速失控。
3. “全量事件 + 受控资源采样 + 派生视图”更接近成熟监控产品的工程形态。

## 5.5 ActivityWatch 适配

接入方式建议：

- 通过本地 REST API 或本地导出数据读取

适用场景：

1. 增强网页和窗口行为视角
2. 弥补默认采集器不直接覆盖的行为维度

限制：

1. ActivityWatch 更偏“焦点行为”，不等于系统级瞬时触发事件。
2. 只能作为补充，不应替代系统事件采集。

## 6. 本地接口设计

建议由 Rust Recorder Agent 暴露本地 `HTTP` 或 `WebSocket` 接口，仅监听 `127.0.0.1`。

推荐原因：

1. UI 与采集器解耦。
2. 后续 MCP、CLI、调试工具都可复用同一接口。
3. 调试与测试成本低于自定义 IPC。

建议接口分组：

1. `/sessions`
2. `/review-overview`
3. `/review-window`
4. `/app-lanes`
5. `/rankings`
6. `/analysis`
7. `/settings`
8. `/adapters`

兼容建议：

1. 现有 `/sessions/:session_id/timeline` 可以暂时保留给最小 UI 与调试使用。
2. 正式工作台应逐步迁移到窗口化读取接口。

## 7. 数据模型建议

## 7.1 表设计思路

建议采用“三层处理链”，并额外维护一组共享的 session 上下文对象：

1. `raw evidence`
2. `derived review model`
3. `analysis bundles`

建议至少拆成以下几类表：

1. 配置与设备元数据
2. 会话与时间片
3. `config_snapshots`
4. `config_snapshot_items`
5. `scenario_labels`
6. `session_scenarios`
7. `outcome_labels`
8. `session_outcomes`
9. `experiments`
10. `experiment_runs`
11. `process_instances`
12. `raw_process_events`
13. `focus_segments`
14. `telemetry`
15. `process_samples`
16. `timeline_markers`
17. `app_lane_segments`
18. `anomaly_spans`
19. `analysis_bundles`

建议的归属：

1. `raw evidence`
   - `process_instances`
   - `raw_process_events`
   - `focus_segments`
   - `telemetry`
   - `process_samples`
2. `derived review model`
   - `timeline_markers`
   - `app_lane_segments`
   - `anomaly_spans`
3. `analysis bundles`
   - `analysis_bundles`

共享 session 上下文对象：
   - `config_snapshots`
   - `config_snapshot_items`
   - `scenario_labels`
   - `session_scenarios`
   - `outcome_labels`
   - `session_outcomes`
   - `experiments`
   - `experiment_runs`

## 7.2 指标建模策略

建议采用：

1. 硬件指标继续使用长表模型
2. 进程资源样本单独建表
3. 主工作台尽量消费派生对象，不直接拼原始事件流
4. `sessions` 只保存会话本身字段，不把配置、场景、结果标签和实验关系直接塞进主表

原因：

1. 易于兼容不同硬件指标集合
2. 易于增加新指标
3. 易于给 AI 生成统一摘要
4. 可以把“原始证据保真”和“回看视图可读性”分开治理
5. 可以通过规范化关系复用配置、场景和实验上下文，而不是做扁平重复字段

## 7.3 重复控制与复用规则

1. `raw evidence` 是唯一事实源，原始大数据只在这里完整保存。
2. `derived review model` 只保存高频复用的派生结果，不复制原始大 payload。
3. `analysis_bundles` 只保存摘要、统计和证据引用，不复制整段时间线。
4. `prompt context` 作为运行时对象按需生成，默认不作为长期持久层。
5. `config_snapshot_id`、`scenario_label_id`、`outcome_label_id`、`experiment_run_id` 作为跨层复用键。

## 7.4 时间片分析模型

建议在查询层支持：

1. 按时间范围读取硬件样本
2. 按时间范围读取派生标记轨
3. 按时间范围读取应用泳道
4. 生成 `CPU` / 内存嫌疑排行
5. 生成峰值、谷值、斜率变化和异常区间

未来如果引入 DuckDB，可在分析层中使用 `ASOF JOIN` 进行时间对齐增强。

## 8. AI 分析架构

## 8.1 推荐思路

不要让 AI 直接读取全部原始数据，而是经过三层加工：

1. `Raw Samples`
2. `Analysis Bundle`
3. `Prompt Context`

### Raw Samples

原始事件、遥测数据和会话上下文引用。

### Analysis Bundle

按选中时间片生成：

- 关键事件列表
- 指标峰值和谷值
- 异常候选
- 环境概况
- 证据引用
- 关联的配置快照、场景标签、结果标签和实验关系

### Prompt Context

面向 AI 的最终上下文，只保留必要信息，并尽量由运行时生成而不是长期落库。

## 8.2 推荐接入方式

1. 本地模型适配器
2. OpenAI 兼容接口适配器
3. MCP 服务器作为后续扩展

首发建议：

- 先做本地摘要与导出
- 再接 AI

## 9. 建议代码组织

建议代码仓库按以下模块拆分：

```text
pcuc/
  apps/
    desktop/
    recorder-agent/
    hardware-probe/
  crates/
    contracts/
    analysis-core/
    adapters/
  docs/
```

模块职责建议：

- `desktop`：Tauri + React 桌面应用
- `recorder-agent`：Rust 后台录制器和本地 API
- `hardware-probe`：C# 默认硬件探针 sidecar
- `contracts`：Rust 侧共享 DTO、事件枚举、指标定义
- `analysis-core`：Rust 侧异常检测、摘要生成、报告逻辑
- `adapters`：ActivityWatch、HWiNFO 等外部接入模块

## 10. 关键技术决策

## 10.1 为什么核心主链路选择 Rust

1. Windows 优先场景下更务实。
2. 事件采集、本地 API、分析和存储协调更适合统一在一个高性能原生进程里。
3. 有利于未来演进到更强的本地分析和更轻量的常驻服务。

## 10.2 为什么默认硬件采集保留 C# sidecar

1. `LibreHardwareMonitorLib` 的复用价值非常高。
2. 首发真正难的是高质量硬件指标覆盖，而不是普通业务代码。
3. sidecar 方案可以把硬件兼容风险和主链路稳定性解耦。
4. 同一个 sidecar 内部可以逐步接入 `Ryzen Master`、`ADLX`、`NVML` 等 provider，而不需要重写 Rust 主录制器。

## 10.3 为什么 UI 选择 Tauri + React

1. 图形交互复杂，Web 技术更适合快速迭代。
2. Tauri 壳轻，适合作为桌面分发层。
3. 可为未来 AI 面板、报告视图和复杂时间轴提供更高 UI 灵活性。

## 10.4 为什么首发不引入 InfluxDB / Prometheus

1. 这类方案对单机桌面产品过重。
2. 会显著增加安装和维护复杂度。
3. 首发核心不是海量分布式监控，而是本地诊断闭环。

## 10.5 为什么 HWiNFO 只做适配器

1. 许可和使用条件有限制。
2. 用户不一定已安装。
3. 首发核心体验不能被外部闭源工具绑定。

## 11. 安全与隐私建议

1. 本地 API 只监听回环地址。
2. 所有联网能力默认关闭。
3. 敏感路径和窗口标题的展示支持脱敏。
4. AI 上传前必须显式确认。
5. 外部适配器的启用状态和数据来源必须透明可见。

## 12. 发布与运维建议

1. Recorder Agent 和桌面 UI 分开发版、联调、打包。
2. 安装包默认启用最保守采样预设。
3. 首发先做手动更新或简单自动更新，不引入复杂发布链。
4. 发布前必须做至少一轮长时录制压力测试。

## 13. 当前推荐基线

如果现在立项，建议采用以下基线：

- 核心服务：`Rust + Tokio + Axum`
- 默认硬件采集：`C#/.NET 10 sidecar + provider 优先级链（厂商 SDK 优先，LibreHardwareMonitor fallback）`
- 外部适配：`ActivityWatch`、`HWiNFO Shared Memory`
- 存储：`SQLite`
- 桌面壳：`Tauri 2`
- 前端：`React 19 + TypeScript + Vite`
- 图表：`Apache ECharts`
- Rust 测试：`cargo test`
- C# sidecar 测试：`xUnit`
- 前端测试：`Vitest` + `Playwright`

这套方案的优点是：

1. 默认链路完整
2. Rust 主链路与硬件探针风险被清晰隔离
3. 技术选择相对克制
4. 兼顾首发可做性和未来 AI 扩展空间

## 14. 参考依据

本文档中的关键技术判断参考了以下公开信息：

1. `.NET 10` 为当前官方 `LTS` 版本。
2. `Tauri 2` 已正式可用。
3. `React 19` 已稳定。
4. `LibreHardwareMonitorLib` 当前支持 `.NET 8 / 9 / 10`。
5. `DuckDB` 已支持 `ASOF JOIN`，适合后续时间序列分析增强。
6. `HWiNFO Shared Memory` 在非 Pro 环境存在使用限制，因此不适合作为首发核心依赖。
