# Windows Host Data Quality Recovery Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the Phase 2 review workspace show sane, Windows-host-oriented application data instead of raw Linux/WSL noise, while keeping raw evidence available and preserving the existing `/review-*` API shape.

**Architecture:** Keep current raw evidence complete on top of the existing storage and `/review-*` projection shape. This slice improves host/runtime truth, process identity, and default review filtering without introducing a separate UI store, without adding LiveState/WebSocket, and without requiring the raw-table rename (`metric_samples -> telemetry`, `process_resource_samples -> process_samples`) to complete first.

**Tech Stack:** Rust 2021, axum, rusqlite, sysinfo, windows crate, React 19, TypeScript, React Query, Vitest

---

## Context Captured On 2026-04-18

- Default dev chain is currently usable again:
  - desktop: `http://127.0.0.1:4173`
  - recorder: `http://127.0.0.1:8787`
- `process_resource_samples` is already implemented and verified in `apps/recorder-agent`.
- The currently inspected preview data is **not** valid Windows-host application data.
  - Evidence:
    - focus title falls back to `unsupported-non-windows` in non-Windows builds, see [apps/recorder-agent/src/events/window_watcher.rs](/home/harry/code/PCUC/apps/recorder-agent/src/events/window_watcher.rs:16)
    - captured processes include Linux/WSL-style names like `zsh`, `systemd`, `snapd`
- Current recorder process snapshot is too raw:
  - only `process_name / cpu_percent / rss_bytes`
  - no `exe_path`
  - no `parent_pid`
  - no `has_window`
  - no signer/product metadata
  - source: [apps/recorder-agent/src/events/process_watcher.rs](/home/harry/code/PCUC/apps/recorder-agent/src/events/process_watcher.rs:21)
- Current foreground window event is still a placeholder model:
  - process name hardcoded as `foreground-window`
  - pid is `0`
  - only title is stored in `details`
  - source: [apps/recorder-agent/src/session/models.rs](/home/harry/code/PCUC/apps/recorder-agent/src/session/models.rs:181)
- Current review swimlanes visually duplicate processes:
  - grouping key is effectively `process_name + pid`
  - rendered lane label is only `process_name`
  - source: [apps/recorder-agent/src/session/review.rs](/home/harry/code/PCUC/apps/recorder-agent/src/session/review.rs:70)
- Current review markers are too noisy:
  - almost all raw events are turned into markers
  - no significance filter yet
  - source: [apps/recorder-agent/src/session/review.rs](/home/harry/code/PCUC/apps/recorder-agent/src/session/review.rs:325)
- Existing old sessions such as `f23ce211-3b09-4b63-9b03-e9f7c31df82f` do not contain the new process-resource samples, so CPU/memory rankings remain `insufficient` there.

## Non-Goals For The Next Session

- Do **not** add AI recommendation logic.
- Do **not** redesign the whole visual style again.
- Do **not** invent fake causality or guessed Windows data from Linux/WSL recordings.
- Do **not** mix this slice with the separate raw-schema redesign (`telemetry / process_samples`) work.
- Do **not** introduce `LiveState`, `WebSocket`, or `SSE` in this plan.

## Scope Alignment On 2026-04-24

- The current desktop detail page already consumes:
  - `/review-overview`
  - `/review-window`
  - `/app-lanes`
  - `/rankings`
- This plan should refine those existing projections rather than replace them with a new UI protocol.
- If new raw fields are added here, they should be additive and backward-compatible first.
- `metric_samples` and `process_resource_samples` are still the current raw tables in the repo; this plan can extend them, but should not assume the rename to `telemetry / process_samples` has already happened.

## Task 1: Expose Host Runtime Truth

**Files:**
- Modify: `apps/recorder-agent/src/events/window_watcher.rs`
- Modify: `apps/recorder-agent/src/session/models.rs`
- Modify: `apps/recorder-agent/src/api/mod.rs`
- Modify: `apps/desktop/src/shared/contracts.ts`
- Modify: `apps/desktop/src/shared/recorder-api.ts`
- Modify: `apps/desktop/src/App.tsx`
- Test: `apps/recorder-agent/tests/api/smoke.rs`
- Test: `apps/desktop/src/App.review-api.test.tsx`

- [ ] Add explicit runtime metadata that tells the UI whether the recorder is running on a Windows host or a non-Windows environment.
- [ ] Add a failing recorder API test that expects the runtime/platform payload to be available.
- [ ] Surface a clear warning banner in the desktop workspace when the recorder is not running on Windows.
- [ ] Make the UI copy explicit:
  - this session is using non-Windows capture
  - foreground-window identity is degraded
  - app/process noise is expected
- [ ] Run:
  - `cargo test --manifest-path "apps/recorder-agent/Cargo.toml" --test api_smoke`
  - `cd "apps/desktop" && bun test:run src/App.review-api.test.tsx`

**Done when:**
- A user can immediately tell whether the current dataset is Windows-host data or not.
- The product stops pretending Linux/WSL preview data is equivalent to Windows `.exe` evidence.

## Task 2: Capture Better Windows Process Identity

**Files:**
- Modify: `apps/recorder-agent/src/events/process_watcher.rs`
- Modify: `apps/recorder-agent/src/events/window_watcher.rs`
- Modify: `apps/recorder-agent/src/session/models.rs`
- Modify: `apps/recorder-agent/src/session/storage.rs`
- Modify: `apps/recorder-agent/src/db.rs`
- Test: `apps/recorder-agent/tests/events/process_resources.rs`
- Test: `apps/recorder-agent/tests/session/sqlite_persistence.rs`

- [ ] Extend the process snapshot model so it can carry richer identity fields needed for Windows review:
  - `exe_path`
  - `parent_pid`
  - `has_window` or equivalent displayability hint
- [ ] Prefer additive changes around the existing `process_resource_samples` pipeline so the current `/rankings` derivation can keep working while raw identity improves.
- [ ] Extend foreground-window capture on Windows so it can eventually include:
  - foreground pid
  - window title
  - resolved process identity
- [ ] Keep non-Windows behavior honest instead of fabricating values.
- [ ] Add failing persistence tests for any new stored fields before implementing the schema/storage change.
- [ ] Run:
  - `cargo test --manifest-path "apps/recorder-agent/Cargo.toml" --test session_sqlite_persistence`
  - `cargo test --manifest-path "apps/recorder-agent/Cargo.toml" --test events_process_resources`

**Done when:**
- Raw recorder data has enough identity to distinguish “real app rows” from background/system noise.
- Future UI filtering no longer depends on only `process_name`.

## Task 3: Build A Filtered Default Review Model

**Files:**
- Modify: `apps/recorder-agent/src/session/review.rs`
- Modify: `apps/recorder-agent/src/session/models.rs`
- Modify: `apps/recorder-agent/tests/session/review.rs`
- Modify: `apps/desktop/src/App.tsx`
- Modify: `apps/desktop/src/features/sessions/timeline.ts`
- Modify: `apps/desktop/src/App.detail.test.tsx`

- [ ] Keep raw evidence intact, but add a filtered/grouped review view for the workspace default presentation.
- [ ] Keep the existing `/review-*` response shape stable where possible, and improve the semantics behind those projections instead of forcing a simultaneous consumer rewrite.
- [ ] Change default swimlane behavior from “one visible lane per process instance label” to “group by app/binary for display”.
- [ ] Add a compact repeated-instance presentation:
  - one row label for the app
  - optional count badge for multiple live instances
- [ ] Add default marker filtering so the main event track prefers:
  - app start/stop worth noticing
  - focus changes
  - top resource participants
  - any future anomaly-correlated markers
- [ ] Keep an escape hatch so raw events can still be inspected later, but do not put that raw noise on the default track.
- [ ] Run:
  - `cargo test --manifest-path "apps/recorder-agent/Cargo.toml" --test session_review`
  - `cd "apps/desktop" && bun test:run src/App.detail.test.tsx`

**Done when:**
- The default workspace no longer shows dozens of visually duplicated rows for the same app name.
- The marker lane stops looking like a raw event dump.

## Task 4: Add Review Filters That Match The Product Direction

**Files:**
- Modify: `apps/desktop/src/App.tsx`
- Modify: `apps/desktop/src/App.module.css`
- Modify: `apps/desktop/src/shared/contracts.ts`
- Test: `apps/desktop/src/App.detail.test.tsx`

- [ ] Add UI-side filters that match the agreed product direction:
  - show only app-like rows
  - show only focus rows
  - show only marked/resource-relevant rows
- [ ] Default the workspace to a useful filtered view rather than raw-all.
- [ ] Keep wording aligned with the actual data quality:
  - `Windows app`
  - `non-Windows noise`
  - `raw evidence`
- [ ] Run:
  - `cd "apps/desktop" && bun test:run src/App.detail.test.tsx`
  - `cd "apps/desktop" && bun run build`

**Done when:**
- A user opening the workspace for the first time sees a usable default view instead of everything-at-once noise.

## Task 5: Verify On A Real Windows Recorder Run

**Files:**
- Modify: `apps/desktop/docs/session-review-target.md`
- Modify: `doc/execution/phase-2/design.md`
- Modify: `doc/product/tech-stack.md`

- [ ] Record one fresh session from a real Windows-host recorder run.
- [ ] Verify that the dataset contains Windows-style app/process identity instead of Linux/WSL process names.
- [ ] Verify that:
  - focus rows look like real foreground apps
  - CPU/memory rankings are useful
  - duplicated rows are materially reduced
  - the non-Windows warning is absent on the Windows recorder path
- [ ] Update docs so the difference between:
  - raw evidence
  - filtered default UI
  - Windows-host vs non-Windows preview data
  is explicit.
- [ ] Run final verification:
  - `cargo test --manifest-path "apps/recorder-agent/Cargo.toml"`
  - `cd "apps/desktop" && bun test:run`
  - `cd "apps/desktop" && bun run build`

**Done when:**
- The Phase 2 workspace is no longer being judged on Linux/WSL preview noise.
- The docs say exactly what data quality guarantees exist today.

## Risks To Watch

- `sysinfo` on Windows may not provide every identity field cleanly; some fields may need Windows API fallbacks.
- Foreground-window to process resolution is currently under-modeled; trying to fake precision here will make the product worse.
- Old sessions cannot be magically upgraded into real Windows data; validate with a fresh Windows session before judging the new UI.

## Next Session Prompt

Use this exact prompt in the next session:

```text
继续 PCUC 的 Phase 2 数据质量修复。先读这份计划：
docs/superpowers/plans/2026-04-18-windows-host-data-quality-plan.md

关键背景：
1. 现在默认链路是 4173 -> 8787，可用。
2. process_resource_samples 已经实现并通过测试。
3. 当前我看到的数据很乱，根因已经确认：
   - 现在 preview 里很多数据其实是 Linux/WSL 环境进程，不是 Windows 主机上的 .exe
   - 非 Windows 前台窗口会返回 unsupported-non-windows
   - app lanes 按 process_name + pid 建实例，但显示时只显示 process_name，所以看起来很多重复项
   - 默认 marker 轨和泳道还太接近 raw evidence，没有做好默认过滤
4. 明确目标：
   - raw evidence 继续保留
   - 默认 UI 必须是过滤/聚合后的可读视图
   - UI 要明确告诉我当前 recorder 是不是跑在 Windows host
   - 后面要以真实 Windows session 来验证，不再拿 Linux/WSL preview 数据当正确样例

这次不要再讨论方向，直接按计划执行。
要求：
- 先做根因对应的最小修复，不做 AI 相关内容
- 不要问我 step-by-step 确认，除非遇到真正阻塞
- 先测试，后实现，最后再做完整验证
- 完成后给我简洁汇报：做了什么、还剩什么、验证结果是什么
```
