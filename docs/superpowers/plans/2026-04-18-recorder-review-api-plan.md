# Recorder Review API Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add formal Phase 2 review read endpoints to `apps/recorder-agent` so the desktop app can stop depending on a front-end-only workspace adapter.

**Architecture:** Keep the current recorder storage tables unchanged for this slice and derive review-workspace objects from existing `sessions`, `events`, and `metric_samples`. Add focused Rust models plus builder functions for `review-overview`, `review-window`, `app-lanes`, and `rankings`, then expose them through new read-only API routes.

**Tech Stack:** Rust 2021, axum, rusqlite, serde, tokio, tower, tempfile

---

### Task 1: Define review read models and failing derivation tests

**Files:**
- Modify: `apps/recorder-agent/src/session/models.rs`
- Create: `apps/recorder-agent/tests/session/review.rs`

- [ ] Add serde models for:
  - `ReviewOverview`
  - `ReviewWindow`
  - `ReviewMarker`
  - `ReviewAnomalySpan`
  - `AppLaneCollection`
  - `AppLane`
  - `AppLaneSegment`
  - `RankingPanel`
  - `RankingGroup`
  - `RankingEntry`
- [ ] Write failing storage-level derivation tests that describe:
  - overview chooses a representative minimap metric
  - review window returns visible metrics, markers, and anomaly spans
  - app lanes are derived from process start/exit and foreground-window changes
  - rankings honestly return `insufficient_data` for CPU/memory/frequency when samples do not exist
- [ ] Run `cargo test --manifest-path apps/recorder-agent/Cargo.toml --test session_review`.
- [ ] Confirm the test fails because the derivation functions do not exist yet.

### Task 2: Implement review derivation helpers

**Files:**
- Create: `apps/recorder-agent/src/session/review.rs`
- Modify: `apps/recorder-agent/src/session/mod.rs`
- Modify: `apps/recorder-agent/src/session/storage.rs`
- Test: `apps/recorder-agent/tests/session/review.rs`

- [ ] Implement a focused builder module that derives review objects from `SessionTimeline` plus session summary metadata.
- [ ] Reuse existing timeline loading instead of duplicating SQL unless a query is clearly cheaper or simpler.
- [ ] Keep degraded truthfulness explicit:
  - CPU/memory/frequency rankings should return `insufficient_data`
  - thermal ranking may return a best-effort candidate from event-to-temperature proximity
- [ ] Run `cargo test --manifest-path apps/recorder-agent/Cargo.toml --test session_review`.
- [ ] Confirm the new derivation tests pass.

### Task 3: Expose formal review API routes

**Files:**
- Modify: `apps/recorder-agent/src/api/mod.rs`
- Modify: `apps/recorder-agent/tests/api/smoke.rs`

- [ ] Add read-only routes:
  - `GET /sessions/:session_id/review-overview`
  - `GET /sessions/:session_id/review-window`
  - `GET /sessions/:session_id/app-lanes`
  - `GET /sessions/:session_id/rankings`
- [ ] Keep `/sessions/:session_id/timeline` unchanged for compatibility.
- [ ] Add failing API smoke tests for the new routes first.
- [ ] Run:
  - `cargo test --manifest-path apps/recorder-agent/Cargo.toml --test api_smoke review_overview`
  - `cargo test --manifest-path apps/recorder-agent/Cargo.toml --test api_smoke review_window`
- [ ] Confirm the tests fail before wiring the routes.
- [ ] Implement the routes and make the new smoke tests pass.

### Task 4: Full recorder-agent verification

**Files:**
- Modify: `apps/recorder-agent/tests/session/sqlite_persistence.rs`
- Modify: `apps/desktop/docs/session-review-target.md`
- Modify: `apps/desktop/README.md`

- [ ] Add or update persistence-level tests if review derivation needs extra guard coverage.
- [ ] Update docs to state that recorder-agent now exposes formal review reads and desktop can start switching from local adapter to backend review endpoints.
- [ ] Run `cargo test --manifest-path apps/recorder-agent/Cargo.toml`.
- [ ] Report remaining gaps still blocked on `process_resource_samples` and normalized session context tables.
