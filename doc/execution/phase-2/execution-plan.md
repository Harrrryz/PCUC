# Phase 2 Review Workspace Execution Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在保持现有 `/review-*` 兼容的前提下，把 `Phase 2` 从“已有回看工作台骨架”推进到“默认可用、数据诚实、raw schema 可继续演进”的稳定状态。

**Architecture:** 继续以当前 `recorder-agent -> /review-* -> apps/desktop` 作为主回看链路，不新增 UI 专属持久层，不把实时链路混入本阶段。工作顺序固定为：先修数据诚实和默认视图质量，再做兼容式 raw schema 重构，最后才考虑最小 analysis/export 工件。

**Tech Stack:** Rust 2021, axum, rusqlite, sysinfo, windows crate, React 19, TypeScript, React Query, Vitest, SQLite

---

> **执行约束**
>
> 1. `/review-overview`、`/review-window`、`/app-lanes`、`/rankings` 是当前 `Phase 2` 兼容线。
> 2. raw rename 已按“增量兼容 -> 切换读取 -> 清理旧结构”完成收口；不要重新引入旧名对外 surface。
> 3. 本计划不引入 `LiveState`、`WebSocket`、`SSE`、实时仪表盘。
> 4. 本计划不把 `ActivityWatch`、`HWiNFO`、AI 问答或推荐带进当前切片。
> 5. 数据质量判断必须以真实 Windows host session 为准，不能继续拿 Linux/WSL preview 噪声当正确样例。

## 当前基线（2026-04-24）

- `apps/desktop` 详情页已经默认消费：
  - `/review-overview`
  - `/review-window`
  - `/app-lanes`
  - `/rankings`
- `/status` 已经显式暴露 runtime truth：
  - `host_os`
  - `host_is_windows`
  - `capture_mode`
  - `foreground_window_support`
- 当前 raw 表实际是：
  - `sessions`
  - `events`
  - `telemetry`
  - `process_samples`
- 当前已完成的关键收口：
  - non-Windows capture 已显示诚实 degraded banner
  - foreground/process identity 已补进 `exe_path / parent_pid / has_window` 与 foreground `pid/process_name`
  - 默认 marker / swimlane / rankings 已做第一轮 app-like 收敛
  - raw rename 已完成收口，运行时只读写 `telemetry / process_samples`
  - 最小 export API 已落地：`/sessions/:session_id/export-session-json`
- 当前最主要的未完成项：
  - 真实 Windows host 新录 session 验收
  - analysis 持久化仍未做
  - 文档与验收记录持续回写

## Planned File Structure

- `apps/recorder-agent/src/api/mod.rs`
  - 保持 `/review-*` 与 `/status` 的兼容读取面
- `apps/recorder-agent/src/app/mod.rs`
  - 录制期事件与样本采样主链路
- `apps/recorder-agent/src/events/process_watcher.rs`
  - 进程 identity 与资源样本选择逻辑
- `apps/recorder-agent/src/events/window_watcher.rs`
  - foreground identity 与 host truth 相关采集
- `apps/recorder-agent/src/session/models.rs`
  - review / raw / status 读取模型
- `apps/recorder-agent/src/session/review.rs`
  - `review_overview`、`review_window`、`app_lanes`、`rankings` 的派生逻辑
- `apps/recorder-agent/src/session/storage.rs`
  - raw 与 review 读取、兼容式 schema 过渡
- `apps/recorder-agent/src/db.rs`
  - SQLite schema 补列与兼容 migration
- `apps/recorder-agent/migrations/0001_init.sql`
  - 现有最小 schema 基线
- `apps/desktop/src/App.tsx`
  - Phase 2 工作台主页面
- `apps/desktop/src/shared/contracts.ts`
  - 桌面端消费的 review/status 合同
- `apps/desktop/src/shared/recorder-api.ts`
  - recorder 读取封装
- `apps/desktop/src/features/sessions/timeline.ts`
  - 仍保留的旧 timeline 兼容与局部转换逻辑
- `apps/recorder-agent/tests/api/smoke.rs`
  - recorder 正式读取面集成验证
- `apps/recorder-agent/tests/session/review.rs`
  - review builder 语义验证
- `apps/recorder-agent/tests/session/sqlite_persistence.rs`
  - raw schema 与兼容读取验证
- `apps/desktop/src/App.review-api.test.tsx`
  - 桌面端对正式 `/review-*` 的主链路验证
- `apps/desktop/src/App.detail.test.tsx`
  - Phase 2 工作台主界面验证
- `doc/execution/phase-2/design.md`
  - Phase 2 边界与决策关口
- `doc/execution/phase-2/execution-plan.md`
  - 当前执行计划

## Workstream 1: 稳定现有回看读取面与 Host Truth

**Files:**
- Modify: `apps/recorder-agent/src/api/mod.rs`
- Modify: `apps/recorder-agent/src/session/models.rs`
- Modify: `apps/desktop/src/shared/contracts.ts`
- Modify: `apps/desktop/src/shared/recorder-api.ts`
- Modify: `apps/desktop/src/App.tsx`
- Test: `apps/recorder-agent/tests/api/smoke.rs`
- Test: `apps/desktop/src/App.review-api.test.tsx`

- [x] 保持现有 `/review-*` 响应形状稳定，不把当前桌面端再打回旧 adapter 主链路。
- [x] 通过现有状态或新增兼容字段，明确暴露 recorder 当前是否运行在 Windows host。
- [x] 当数据来自 non-Windows capture 时，桌面端明确显示 degraded 文案，而不是继续伪装成正常 Windows app 数据。
- [x] 让用户能一眼区分：
  - Windows host evidence
  - non-Windows preview
  - 缺失 foreground identity 的退化情况

**Done when:**
- 桌面端已经能诚实表达当前 session 的 capture 可信度。
- `/review-*` 继续作为工作台主读取面工作。

## Workstream 2: Windows Host 数据质量与默认视图收敛

**Files:**
- Modify: `apps/recorder-agent/src/events/process_watcher.rs`
- Modify: `apps/recorder-agent/src/events/window_watcher.rs`
- Modify: `apps/recorder-agent/src/session/models.rs`
- Modify: `apps/recorder-agent/src/session/review.rs`
- Modify: `apps/desktop/src/App.tsx`
- Modify: `apps/desktop/src/features/sessions/timeline.ts`
- Test: `apps/recorder-agent/tests/events/process_resources.rs`
- Test: `apps/recorder-agent/tests/session/review.rs`
- Test: `apps/desktop/src/App.detail.test.tsx`

- [x] 扩展 process identity，使默认视图不再只依赖 `process_name + pid`。
- [x] 改进 foreground identity，使 focus lane 不再仅仅等于窗口标题占位符。
- [x] 让默认 app swimlane 从“实例噪声堆”变成“可读的 app 视图”。
- [x] 给默认 marker 轨加过滤与分组，避免它退化成 raw event dump。
- [x] 保留 raw evidence，但不要再把 raw noise 当成默认主视图。

**Done when:**
- 真实 Windows session 下，默认工作台不会再出现大量肉眼重复的 lane。
- marker、swimlane、rankings 都更接近用户真正关心的 app 层语义。

## Workstream 3: 兼容式 Raw Schema 重构

**Files:**
- Modify: `apps/recorder-agent/src/db.rs`
- Modify: `apps/recorder-agent/migrations/0001_init.sql`
- Modify: `apps/recorder-agent/src/session/storage.rs`
- Modify: `apps/recorder-agent/src/session/models.rs`
- Modify: `apps/recorder-agent/src/app/mod.rs`
- Modify: `apps/recorder-agent/src/session/review.rs`
- Modify: `crates/contracts/src/lib.rs`
- Test: `apps/recorder-agent/tests/session/sqlite_persistence.rs`
- Test: `apps/recorder-agent/tests/api/smoke.rs`

- [x] 为 `telemetry / process_samples` 完成增量迁移路径，并在 `open_database()` 时自动搬迁 legacy 表。
- [x] 完成 recorder 内部读写面切换，运行时不再依赖旧表或旧字段。
- [x] 保持 `/review-*`、`/timeline`、export 的响应形状稳定，同时收口旧 raw 命名。
- [x] 先切换 recorder 内部 review builder 的底层来源，再考虑是否需要新的 raw 导出接口。
- [x] 除非确实被 raw export 阻塞，否则不要把 `timeline-v2` 当当前入口目标。

**Done when:**
- 新 raw 结构已经成为唯一运行时读写面。
- legacy 表只在启动迁移阶段被识别，迁移后立即删除。
- 桌面端不需要因为 schema 重构而同时重写主消费协议。

## Workstream 4: 最小 Analysis / Export 工件

**Files:**
- Modify: `apps/recorder-agent/src/session/review.rs`
- Modify: `apps/recorder-agent/src/session/export.rs`
- Modify: `apps/desktop/src/App.tsx`
- Modify: `apps/desktop/docs/session-review-target.md`
- Modify: `doc/execution/phase-2/design.md`
- Modify: `doc/execution/phase-2/execution-plan.md`

- [x] 只在前面三条稳定后，再定义最小 analysis/export 工件。
- [x] 优先从当前 review projection 提取：
  - `session_summary`
  - `metric_summary`
  - `anomaly_candidates`
  - `evidence_refs`
- [x] 不新增 UI 专属持久层。
- [x] 所有 analysis/export 工件都必须能回指 raw evidence。

**Done when:**
- 用户可以导出当前视图或 analysis 工件。
- 导出的解释性对象不是“无法验证的自由文本”。

## Final Verification

- [x] 运行：
  - `cargo test --manifest-path "apps/recorder-agent/Cargo.toml"`
  - `cd "apps/desktop" && bun test:run`
  - `cd "apps/desktop" && bun run build`
- [ ] 使用真实 Windows host 新录一条 session，确认：
  - host truth 文案正确
  - 默认 marker / swimlane / rankings 可读
  - 不再把 Linux/WSL preview 噪声当作 Windows `.exe` 证据
  - 验收必须在 Windows 原生 host 执行，不能在 Linux / WSL2 开发环境替代完成
  - 至少保存这 6 份证据：`/status`、`/review-window`、`/app-lanes`、`/rankings`、`/timeline`、`/export-session-json`
  - 推荐直接使用：
    - `scripts/windows/start-phase2-recorder.ps1`
    - `scripts/windows/capture-phase2-evidence.ps1`
    - 说明见 `doc/execution/phase-2/windows-host-validation.md`
- [x] 回写文档：
  - `doc/execution/phase-2/design.md`
  - `doc/execution/phase-2/execution-plan.md`
  - `doc/README.md`
  - `doc/product/roadmap.md`
