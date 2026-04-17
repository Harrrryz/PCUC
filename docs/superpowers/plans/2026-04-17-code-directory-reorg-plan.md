# Code Directory Reorg Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Reorganize `apps/hardware-probe` and `apps/recorder-agent` source and test files into function-oriented subdirectories without changing runtime behavior.

**Architecture:** Keep all runtime behavior, public APIs, schemas, and metric contracts unchanged. Only move files, adjust C# namespaces/usings and Rust module paths/exports, and mirror the same functional grouping in tests so production code and tests stay aligned.

**Tech Stack:** C#/.NET 10, xUnit, Rust 2021, cargo, rusqlite

---

### Task 1: Reorganize `hardware-probe` production code

**Files:**
- Modify: `apps/hardware-probe/Services/**/*`
- Modify: `apps/hardware-probe/PCUCHardwareProbe.csproj`

- [ ] Move `Services` files into `Composition/`, `Normalization/`, `Reading/`, and `Providers/*` directories.
- [ ] Update C# namespaces to match new folder structure.
- [ ] Fix all `using` directives and intra-service references.
- [ ] Run `dotnet test apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj` and keep behavior unchanged.

### Task 2: Reorganize `hardware-probe` tests

**Files:**
- Modify: `apps/hardware-probe/tests/PCUCHardwareProbe.Tests/**/*`

- [ ] Move test files to mirror the new `Services` layout.
- [ ] Update test namespaces/usings.
- [ ] Re-run `dotnet test apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj`.

### Task 3: Reorganize `recorder-agent` production code

**Files:**
- Modify: `apps/recorder-agent/src/**/*`
- Modify: `apps/recorder-agent/src/lib.rs`
- Modify: `apps/recorder-agent/src/main.rs`

- [ ] Create `api/`, `app/`, `probe/`, `session/`, and `support/` module directories.
- [ ] Move files into new module paths and add `mod.rs` files.
- [ ] Update Rust module declarations and imports.
- [ ] Preserve API shape with `pub mod` / `pub use` where needed to avoid behavior changes.
- [ ] Run `cargo test --manifest-path apps/recorder-agent/Cargo.toml`.

### Task 4: Reorganize `recorder-agent` tests

**Files:**
- Modify: `apps/recorder-agent/tests/**/*`

- [ ] Move tests to mirror the new functional layout.
- [ ] Update test imports and module paths.
- [ ] Re-run `cargo test --manifest-path apps/recorder-agent/Cargo.toml`.

### Task 5: Final verification

**Files:**
- Modify: repository tree only as needed for cleanup

- [ ] Search for stale imports/paths with `rg`.
- [ ] Confirm no accidental behavior or contract changes were introduced.
- [ ] Report the final directory structure and verification results.
