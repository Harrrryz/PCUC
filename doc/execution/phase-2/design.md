# Phase 2 回看工作台与规范化数据模型设计

更新时间：2026-04-24

## 1. 设计目标

`Phase 2` 不是从零开始做一个“能看 timeline 的详情页”。

基于当前仓库现状，`Phase 2` 已经有两个明确基础：

1. `recorder-agent` 已经提供正式的 `/review-*` 派生读取面。
2. `apps/desktop` 已经把这些读取面作为详情工作台主数据源。

因此，当前 `Phase 2` 的真实目标是：

1. 让现有回看工作台的数据语义变得诚实、稳定、可用。
2. 在不打断现有 `/review-*` 读取面的前提下，逐步把 raw schema 从过渡态推进到长期形态。
3. 为后续 analysis/export/AI 留出结构化演进空间，但不把实时模式和未来层次一起塞进当前阶段。

一句话说：

```text
Phase 2 要解决的是“让现有回看链路变成可信产品”，
而不是重新发明一套新的 UI 协议或实时系统。
```

## 2. 当前基线

### 2.1 已落地能力

当前仓库已经有：

1. 正式历史读取面：
   - `/sessions`
   - `/sessions/:session_id/timeline`
   - `/sessions/:session_id/review-overview`
   - `/sessions/:session_id/review-window`
   - `/sessions/:session_id/app-lanes`
   - `/sessions/:session_id/rankings`
2. 桌面端详情页已经默认消费 `/review-*`，而不是前端本地 timeline adapter。
3. `/status` 已经显式暴露 runtime truth：
   - `host_os`
   - `host_is_windows`
   - `capture_mode`
   - `foreground_window_support`
4. 当前 raw 存储已经收口为：
   - `sessions`
   - `events`
   - `telemetry`
   - `process_samples`
5. `/timeline` 与当前 JSON export 已经统一暴露：
   - `telemetry`
   - `process_samples`
6. 桌面端本地 timeline helper 已经切到：
   - `telemetry`
   - `process_samples`

### 2.2 当前主要问题

当前真正阻塞 `Phase 2` 质量的，不是“完全没有回看接口”，而是：

1. 真实 Windows host 新录 session 的实机验收还没完成；该项必须在 Windows 原生 host 上执行，不能用 Linux / WSL2 开发环境替代。
2. raw rename 的运行时兼容窗口已经结束；当前只剩数据库启动时对 legacy 表的一次性迁移与删除逻辑。
3. 前台焦点事件仍然是 `ForegroundWindowChanged` 过渡模型，虽然现在已尽量补进真实 `pid/process_name`，但还没有升级成新的长期事件模型。
4. 默认 marker / swimlane 已经过滤掉明显占位噪声，但 raw evidence 与更高层 analysis 之间还没有正式持久化桥梁。
5. `analysis bundle / evidence refs` 已经能作为 additive export 工件生成，但还没有独立持久化体系或单独读取 API。

## 3. 范围内

当前 `Phase 2` 范围内的工作应该收敛为四条主线：

1. 固化 `/review-*` 作为正式回看 projection，并继续改进其语义质量。
2. 修复 Windows host 数据质量问题，让默认工作台不再把非 Windows preview 噪声当成真实 app 证据。
3. 收口 raw schema 到当前正式命名：
   - `telemetry`
   - `process_samples`
4. 在前面三条稳定后，再补最小可验证的 analysis/export 工件，例如：
   - `analysis_bundle`
   - `evidence_refs`

## 4. 范围外

以下内容不属于当前 `Phase 2` 默认范围：

1. 实时监看模式
2. `LiveState`
3. `WebSocket` / `SSE`
4. `ActivityWatch` 适配器
5. `HWiNFO Shared Memory` 适配器
6. 云同步
7. AI 对话、推荐或自动诊断
8. 为了“看起来规范”而一次性引入大量 session 上下文规范化表

最后一条要特别强调：

```text
如果当前还没有明确消费方，
就不要在 Phase 2 里先发明一整套 config / scenario / outcome / experiment 关系表。
```

## 5. 核心决策

### 5.1 `/review-*` 是当前正式读取层

`Phase 2` 不再把“重新设计一个新的 UI 数据协议”当起点。

当前正式默认读取层就是：

1. `review_overview`
2. `review_window`
3. `app_lanes`
4. `rankings`

后续 raw schema 如何演进，应优先通过这些 projection 的内部实现切换来完成，而不是先要求桌面端重写消费协议。

### 5.2 当前 raw schema 是过渡态，不是终态

当前 raw 层现状：

```text
sessions
events
telemetry
process_samples
```

历史 legacy raw 层：

```text
metric_samples
process_resource_samples
```

这意味着 `Phase 2` 的 schema 工作已经完成为：

```text
先增量兼容
再切读取来源
最后清理旧结构
```

### 5.3 先保证数据诚实，再做默认过滤

如果当前 session 不是来自 Windows host，或者当前前台 identity 仍是退化模型，UI 必须明确告诉用户。

不能用“更干净的界面”掩盖“不可靠的数据来源”。

因此顺序必须是：

1. 暴露 host/runtime truth
2. 标记 degraded capture
3. 再做 filtered default view

### 5.4 `derived review model` 当前首先是逻辑层

当前仓库里，`derived review model` 已经以 Rust builder + `/review-*` 读取面形式存在。

因此在当前阶段：

1. 它首先是逻辑层 / projection 层
2. 不要求先把它们全部做成新表持久化
3. 只有当导出、证据回溯、跨 session 对比真的需要时，才补持久化 analysis 工件

### 5.5 不新增独立 UI 持久层

默认规则保持不变：

1. `raw` 是事实层
2. `review projection` 是当前消费层
3. `analysis artifacts` 只在必要时持久化
4. 不单独引入 UI 专属数据库或 UI 专属持久化表

## 6. 数据对象

### 6.1 当前必须承认的对象

当前实际存在并正在被消费的对象：

1. raw：
   - `sessions`
   - `events`
   - `telemetry`
   - `process_samples`
2. projections：
   - `review_overview`
   - `review_window`
   - `app_lanes`
   - `rankings`

### 6.2 当前阶段建议推进的目标对象

1. raw：
   - `telemetry`
   - `process_samples`
   - 仍保留 `sessions`
   - 仍保留 `events`
2. optional persisted analysis：
   - `analysis_bundle`
   - `evidence_refs`
   - `session_summary`
   - `metric_summary`
   - `anomaly_candidates`

这些 analysis 对象当前应被理解为“逻辑目标对象”，不是“必须立即新建同名持久化表”。

## 7. 阶段拆分

### 7.1 P2A：稳定现有回看读取面

目标：

1. 保持 `/review-*` 为桌面端正式主读取面
2. 让桌面端继续围绕这些读取面工作
3. 停止把本地 adapter 当成主链路

### 7.2 P2B：Windows host 数据质量修复

目标：

1. 暴露 host/runtime truth
2. 明确 non-Windows preview 的退化状态
3. 改进 process identity 与 foreground identity
4. 让默认 marker / swimlane / ranking 更接近用户真正想看的 app 视图

### 7.3 P2C：兼容式 raw schema 重构

目标：

1. 把 raw 正式命名收口到 `telemetry / process_samples`
2. 在不破坏 `/review-*` 的前提下切换底层 builder 读取来源
3. 只把 legacy 表保留在启动迁移路径里

当前已落地：

1. recorder 采样链路已收口为：
   - `telemetry`
   - `process_samples`
2. recorder 启动时会自动迁移 legacy 表并删除：
   - `metric_samples`
   - `process_resource_samples`
3. `/timeline` 与 export 已统一提供：
   - `telemetry`
   - `process_samples`

### 7.4 P2D：analysis/export 工件

目标：

1. 只在前面三条稳定后，再补最小持久化 analysis 工件
2. 导出优先复用现有 review projection
3. 任何 analysis 结果都必须能回指 raw evidence

当前已落地：

1. recorder CLI `export_session_json` 已 additive 提供最小 `analysis_bundle`
2. recorder 已新增只读 `GET /sessions/:session_id/export-session-json`
3. desktop “导出当前视图” 已附带同形 `analysis_bundle`
4. desktop 已新增“导出完整会话”，直接读取 recorder export API
5. `analysis_bundle` 当前只包含：
   - `session_summary`
   - `metric_summary`
   - `anomaly_candidates`
   - `evidence_refs`
6. 当前仍未引入新的 analysis 持久层

## 8. 完成标准

当前 `Phase 2` 的完成标准应收敛为：

1. 桌面回看工作台继续以 `/review-*` 为主读取面，并保持稳定。
2. 默认工作台不再把 Linux/WSL preview 噪声伪装成 Windows app 证据。
3. 默认 marker / swimlane / rankings 在真实 Windows session 下具备可用性。
4. raw schema 已经完成收口：
   - 运行时只使用 `telemetry / process_samples`
   - legacy 表只在启动迁移阶段出现
   - 当前仓库中该迁移路径已进入可运行状态，而不只是纸面设计
5. 如交付 analysis/export 工件，它们必须可追溯到 raw evidence。

## 9. 主要风险

1. 如果把数据质量修复、schema 重构、实时链路三件事混在一个切片里，`Phase 2` 会持续失焦。
2. 如果 schema 重构直接打断 `/review-*`，桌面端会同时承担数据和协议双重返工。
3. 如果继续用非 Windows preview 数据评判工作台质量，会持续得出错误结论。
4. 如果过早引入大批上下文规范化表，会造成 YAGNI 式过度设计。
