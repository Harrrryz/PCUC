# PCUC Review Workspace And Normalized Context Design

更新时间：2026-04-17

## 1. 背景

当前仓库已经证明了：

1. 本地录制链路可跑通
2. 硬件 sidecar 可落库
3. 最小只读回看 UI 已起步

但当前主链路仍有一个结构性问题：

1. 用户要求保留所有 `.exe` 生命周期活动
2. 现有 `timeline.events` 过于接近原始噪声
3. UI 目标已经升级为同步回看工作台，而不是事件列表页

## 2. 决策

### 2.1 原始证据层保留全量 `.exe`

所有 `.exe` 生命周期原始事件必须记录。

这是一条证据保真决策，不等于主视图默认展示全部原始事件。

### 2.2 资源采样受控

不对所有进程做全时段连续 `CPU/内存` 采样。

连续资源采样只覆盖：

1. 前台进程
2. `CPU Top N`
3. 内存 `Top N`
4. 新启动进程的短期 burst
5. 异常窗口内的关联进程

### 2.3 正式采用三层处理链

1. `raw evidence`
   - `process_instances`
   - `raw_process_events`
   - `focus_segments`
   - `metric_samples`
   - `process_resource_samples`
2. `derived review model`
   - `review_overview`
   - `timeline_markers`
   - `app_lane_segments`
   - `process_rankings`
   - `anomaly_spans`
3. `analysis bundles`
   - `analysis_bundles`

### 2.4 共享 session 上下文独立建模

以下对象是 `session` 上下文，但不应直接全部塞进 `sessions` 主表：

1. `config_snapshots`
2. `config_snapshot_items`
3. `scenario_labels` / `session_scenarios`
4. `outcome_labels` / `session_outcomes`
5. `experiments` / `experiment_runs`

## 3. Phase 2 目标

`Phase 2` 不再只是“消费现有 `/timeline` 做详情页”。

`Phase 2` 的正式目标变为：

1. 完成回看读取 contracts 和读取面
2. 做出录制后回看工作台
3. 让用户能在一个窗口中完成缩略图定位、微观波形查看、瞬态触发理解和应用状态回放
4. 为未来 AI 先把配置、场景、结果和实验上下文规范化录入

## 4. 数据对象建议

### 4.1 原始证据层

1. `process_instances`
   - `instance_id`
   - `session_id`
   - `pid`
   - `parent_pid`
   - `process_name`
   - `exe_path`
   - `started_at_utc`
   - `ended_at_utc`
2. `raw_process_events`
   - `timestamp_utc`
   - `event_type`
   - `instance_id`
   - `payload_json`
3. `focus_segments`
   - `instance_id`
   - `window_title`
   - `start_at_utc`
   - `end_at_utc`
4. `process_resource_samples`
   - `timestamp_utc`
   - `instance_id`
   - `cpu_percent`
   - `rss_bytes`
   - `sample_reason`
5. `config_snapshots`
   - `snapshot_id`
   - `preset_name`
   - `captured_at_utc`
   - `source`
6. `config_snapshot_items`
   - `snapshot_id`
   - `key`
   - `value`
   - `source`
7. `session_scenarios`
   - `session_id`
   - `scenario_label_id`
   - `source`
   - `confidence`
   - `is_final`
8. `session_outcomes`
   - `session_id`
   - `outcome_label_id`
   - `source`
9. `experiment_runs`
   - `experiment_id`
   - `session_id`
   - `role`

### 4.2 派生回看层

1. `timeline_markers`
   - `marker_type`
   - `timestamp_utc`
   - `label`
   - `severity`
   - `evidence_refs`
2. `app_lane_segments`
   - `instance_id`
   - `start_at_utc`
   - `end_at_utc`
   - `lane_state`
3. `process_rankings`
   - `window_start`
   - `window_end`
   - `dimension`
   - `entries`
4. `anomaly_spans`
   - `start_at_utc`
   - `end_at_utc`
   - `anomaly_type`
   - `suspects`

### 4.3 分析层

1. `analysis_bundles`
   - `session_id`
   - `range_start`
   - `range_end`
   - `summary_json`
   - `evidence_refs`

注意：

- `analysis_bundles` 只存摘要和引用，不复制整段原始时间线。

## 5. 读取接口方向

建议保留原始导出面，同时新增工作台读取面：

1. `GET /sessions`
2. `GET /sessions/:session_id/review-overview`
3. `GET /sessions/:session_id/review-window`
4. `GET /sessions/:session_id/app-lanes`
5. `GET /sessions/:session_id/rankings`
6. `GET /sessions/:session_id/export`

## 6. 后续阶段影响

### 6.1 Phase 3

`Phase 3` 改为：

1. 实时监看模式
2. `ActivityWatch` 适配器
3. `HWiNFO Shared Memory` 适配器
4. 数据来源冲突治理

### 6.2 Phase 4

`Phase 4` 改为：

1. 更强的异常评分与解释
2. `analysis_bundle`
3. AI 输入裁剪与问答入口

## 7. 验收口径

1. 原始全量 `.exe` 生命周期记录成立。
2. `sessions` 与配置、场景、结果、实验关系通过规范化表关联。
3. 主工作台保持可读，不因全量原始事件直接失控。
4. `30` 分钟录制数据在回看工作台中可流畅缩放与过滤。
5. 用户能在异常片段中看到嫌疑应用、硬件波形与应用状态段的同步关系。
