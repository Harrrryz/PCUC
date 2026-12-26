# Desktop Review Workspace Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Status:** Core implementation complete on 2026-04-18. The desktop detail page now reads formal `/review-*` endpoints; remaining work is data-quality follow-up, not layout replacement.

**Goal:** Rebuild `apps/desktop` session detail view into the Phase 2 review workspace, then switch it onto the formal recorder review APIs without rewriting the page structure.

**Architecture:** The desktop app keeps review-workspace UI contracts, but the detail page now reads `/review-overview`, `/review-window`, `/app-lanes`, and `/rankings` directly. The old `SessionTimeline` adapter remains only for tests and compatibility scaffolding.

**Tech Stack:** React 19, TypeScript, React Query, React Router, Vitest, Testing Library, ECharts

---

### Task 1: Define workspace UI contracts and adapter tests

**Files:**
- Create: `apps/desktop/src/features/sessions/workspace.test.ts`
- Modify: `apps/desktop/src/shared/contracts.ts`

- [ ] Add review-workspace UI contract types for overview, window, markers, app lanes, anomaly spans, and rankings.
- [ ] Write adapter tests that describe how raw `SessionTimeline` data should be transformed into those UI objects.
- [ ] Run `bun test:run src/features/sessions/workspace.test.ts` from `apps/desktop` and confirm the new tests fail for the missing adapter module.

### Task 2: Implement the workspace adapter

**Files:**
- Create: `apps/desktop/src/features/sessions/workspace.ts`
- Modify: `apps/desktop/src/features/sessions/timeline.ts`
- Test: `apps/desktop/src/features/sessions/workspace.test.ts`

- [ ] Implement minimal transformation helpers that build `ReviewOverview`, `ReviewWindow`, `AppLaneCollection`, and `RankingPanel` from the current timeline payload.
- [ ] Reuse existing timeline helpers where they still fit, and move shared formatting/series logic only if it reduces duplication.
- [ ] Keep unsupported data honest: where current backend data cannot power final rankings or focus accuracy, return explicit empty or degraded UI objects instead of inventing fake precision.
- [ ] Run `bun test:run src/features/sessions/workspace.test.ts src/features/sessions/timeline.test.ts` from `apps/desktop`.

### Task 3: Rewrite the session detail page around the workspace model

**Files:**
- Modify: `apps/desktop/src/App.tsx`
- Modify: `apps/desktop/src/App.module.css`
- Test: `apps/desktop/src/App.detail.test.tsx`

- [ ] Replace the current “事件轨 + 硬件波形轨” detail layout with the Phase 2 workspace structure:
  - toolbar
  - minimap
  - hardware panel
  - trigger track
  - app swimlanes
  - ranking/filter side panel
- [ ] Keep current session list behavior unchanged.
- [ ] Add or update detail-page tests so they verify the new workspace sections render from the old timeline API payload.
- [ ] Run `bun test:run src/App.detail.test.tsx src/App.test.tsx` from `apps/desktop`.

### Task 4: Add small interaction polish without expanding scope

**Files:**
- Modify: `apps/desktop/src/App.tsx`
- Modify: `apps/desktop/src/App.module.css`
- Test: `apps/desktop/src/App.detail.test.tsx`

- [ ] Preserve time-window preset switching and slider movement through the new layout.
- [ ] Add current-view export for the derived workspace payload if it can be done locally without backend changes.
- [ ] Surface clear empty states for rankings or swimlanes when current timeline data is insufficient.
- [ ] Re-run `bun test:run src/App.detail.test.tsx`.

### Task 5: Documentation and verification

**Files:**
- Modify: `apps/desktop/docs/session-review-target.md`
- Modify: `apps/desktop/README.md`

- [ ] Update desktop docs so they explicitly describe the temporary “front-end adapter over old timeline API” phase.
- [ ] Run `bun test:run` from `apps/desktop`.
- [ ] Run `bun build` from `apps/desktop`.
- [ ] Summarize remaining gaps that still depend on backend Phase 2 data work.
