# PCUC

PCUC is a local-first Windows recorder for aligning process activity, foreground window changes, and CPU/GPU telemetry on the same timeline.

It is being built for a very specific frustration: existing tools usually give you only half of the picture.

- `HWiNFO` is good at hardware telemetry, but weak at explaining what you were doing when a spike, drop, or instability happened.
- `ActivityWatch` is good at behavior and app activity, but does not tell you what your CPU, GPU, power, voltage, clocks, and thermals were doing at that exact moment.

If you build PCs, tune PBO, undervolt a GPU, chase benchmark variance, or debug random stutter and thermal behavior, reading those tools side by side is tiring. PCUC exists to turn that fragmented workflow into one aligned, searchable, replayable timeline.

## Why This Repo Exists

This project started from a practical need:

- I wanted one place to see what I launched, what was focused, and how the machine reacted.
- I wanted overclocking and undervolting analysis to be easier than manually comparing windows, CSV exports, screenshots, and logs.
- I wanted the data to stay local and structured instead of becoming another pile of ad hoc monitoring output.
- I also wanted the recorded data to be AI-friendly, so a future agent can help answer questions like:
  - Why did clocks drop here?
  - Why was this benchmark run slower than yesterday?
  - Which hardware parameter is the most likely bottleneck?
  - What should I try next to improve stability, thermals, or efficiency?

PCUC is not trying to replace every monitoring tool. It is trying to provide the missing integration layer between user activity and hardware behavior, while keeping the output structured enough for later automated analysis.

## Current Scope

The repository has completed the `Phase 1` recorder baseline and has started the first `Phase 2` UI slice.

Current priorities:

- keep the recorder and telemetry pipeline stable
- preserve the existing `/sessions` and `/sessions/:session_id/timeline` read surface
- ship the first read-only desktop review path before real-time streaming
- keep the data model explainable and AI-consumable

The repo is still data-foundation heavy, but it now also contains the formal desktop UI skeleton for read-only session review.

## What Is Already Working

- The `Rust` recorder agent has session lifecycle, storage, and local API foundations.
- The `C#/.NET` hardware sidecar already uses a prioritized provider chain.
- `quality_flag` is propagated through `hardware-probe -> contracts -> SQLite -> timeline`.
- `gpu.package.power` has been validated on the current machine through the official `NVML` path.
- `cpu.ppt.power` has been validated on the current machine through the official `Ryzen Master Monitoring SDK` path.

## Current Validation Boundary

As of `2026-04-17`, the primary validation machine is:

- CPU: `AMD Ryzen 9 9900X`
- GPU: `NVIDIA GeForce RTX 5070 Ti`

Confirmed working paths:

- `gpu.package.power` via `NVML`
- `cpu.ppt.power` via `Ryzen Master Monitoring SDK`
- provider priority and `quality_flag` persistence through the storage pipeline

Still in progress or not yet finalized:

- AMD CPU 官方采样当前仍按管理员 sidecar 边界看待；首次使用的 SDK/bootstrap 已开始收敛为 bundled 资产 + 启动前 ensure
- Intel CPU official power path is still under investigation
- UI, `ActivityWatch`, and `HWiNFO` integration are not part of the current Phase 1 delivery

## Architecture

- `apps/recorder-agent`
  - `Rust` recorder agent
  - handles session lifecycle, ingestion, storage coordination, and local APIs
- `apps/desktop`
  - `Tauri 2 + React 19 + TypeScript + Vite`
  - consumes recorder-agent read endpoints for session review UI
- `apps/hardware-probe`
  - `C#/.NET` hardware sidecar
  - handles hardware sampling, vendor SDK integration, and fallback providers
- `crates/contracts`
  - shared contracts between Rust and C#
- `SQLite`
  - current default persistence layer

Design rules for the current phase:

- official provider first, fallback second
- obviously bad values should not be promoted as stable metrics
- raw information should be preserved whenever it still has diagnostic value
- recorder and hardware probe stay decoupled to contain hardware-specific risk

## Why AI-Friendly Data Matters

The long-term goal is not just to collect telemetry. It is to make the telemetry usable.

Most hardware monitoring output is difficult to consume programmatically because it is fragmented, noisy, inconsistent across tools, and poorly aligned with actual user activity. PCUC is being shaped so that later an AI agent can operate on structured evidence instead of guessing from screenshots or raw logs.

That means:

- timestamps must align across behavior and telemetry
- data provenance must be explicit
- metric quality must be preserved
- raw observations and normalized metrics must be distinguishable
- the storage model must support later analysis bundles instead of only human eyeballing

## Repository Layout

```text
PCUC/
├── apps/
│   ├── hardware-probe/      # C#/.NET hardware sidecar
│   └── recorder-agent/      # Rust recorder agent
├── crates/
│   └── contracts/           # shared data contracts
└── doc/                     # PRD, roadmap, and execution docs
```

## Local Development

The safest starting point today is to run the test suites and then read the execution docs.

```bash
cargo test --manifest-path "apps/recorder-agent/Cargo.toml"
dotnet test "apps/hardware-probe/tests/PCUCHardwareProbe.Tests/PCUCHardwareProbe.Tests.csproj"
cd "apps/desktop" && bun install && bun run test:run && bun run build
```

Environment assumptions:

- Windows is the primary target platform
- `Rust` toolchain
- `.NET 10 SDK`
- vendor runtime or SDK assets are required if you want to validate official AMD or NVIDIA telemetry paths

### Live view and recordings

The recorder always writes a rolling 24-hour buffer (at most 2 GB). Recordings are separate copies made from it, so the cleanup never touches them.

- `scripts/windows/build-installer.ps1` creates `PCUC_<version>_x64-setup.exe`, which needs no developer tools on the target PC. It installs to `Program Files\PCUC`, installs the PawnIO driver when it is missing, and runs the recorder at logon with administrator rights. Recordings are kept in `%LOCALAPPDATA%\PCUC\pcuc.sqlite`, also after uninstalling.
- `scripts/windows/install-autostart.ps1` builds the installer and installs it on this PC.
- The installer is not signed, so Windows warns about an unknown publisher. The signed-in user must be an administrator.
- The AMD Ryzen Master Monitoring SDK is optional and not included. Without it there are no power limits and no per-core temperatures.
- The installed recorder serves the interface at `http://127.0.0.1:18787`.
- `GET /live`: state and size of the buffer
- `POST /live/recording/start`, `POST /live/recording/stop`: record from now on
- `POST /live/save-recent?minutes=5`: keep what just happened
- `POST /live/pause`, `POST /live/resume`: stop and continue writing
- The buffer can be read like any session with the id `live`

- Repeated text is stored once and referenced by id. Databases from older versions are upgraded on first start, after a full copy is saved next to them as `<name>.v1-backup`.
- `GET /sessions/:id/review-window` returns at most 600 points per series and keeps peaks. Use `max_points` and `metrics=cpu.package.temp,cpu.core.*` to adjust it.
- `DELETE /sessions/:id` removes a finished session. `start-phase2-recorder.ps1 -RetainDays 30` also removes sessions older than 30 days at startup; nothing is removed by default.
- `start-phase2-recorder.ps1 -Serve` only serves existing recordings on `http://127.0.0.1:18787`. It records nothing and needs no administrator rights.
- Over SSH, use `start-phase2-recorder.ps1 -Desktop` so the recorder runs in the logged-on desktop session and can see windows. Stop it with `stop-phase2-recorder.ps1`.
- The API only answers pages served from this machine.
- `scripts/windows/build-release.ps1` creates a standalone build that needs neither Rust nor the .NET SDK.

### Per-core tuning

On Ryzen 9000 desktop CPUs the recorder reads the active Curve Optimizer offset of every core once at startup and stores it with each recording. It needs administrator rights and PawnIO. The probe can only send the read command; it never changes BIOS or CPU settings.

The tuning page shows what was measured for every core and does not suggest offsets. "复制给 AI" copies the same data as text, without window titles.

On other CPUs, describe the offsets in `.artifacts/tuning-profile.json`; it is loaded at startup. The note is used in both cases. Core numbers start at 0 and match the `cpu.core.N.*` metrics.

```json
{ "note": "PBO +200", "core_offsets": { "0": -20, "6": -30 } }
```

- `GET /sessions/:id/core-tuning`: per-core clocks, temperature, power and WHEA errors under load. `clock_below_peers` only compares moments when all cores of a CCD are loaded.
- `GET /core-tuning/compare?base=:id&target=:id`: differences between two sessions
- `GET /sessions/:id/hardware-errors`: WHEA errors recorded by Windows during the session
- `GET` / `PUT /sessions/:id/tuning-profile`: read or correct the BIOS notes of a session

`apic_core_id` is the hardware core id. It skips disabled cores, so check it against the BIOS numbering before changing a single core.

## Docs

- [Documentation Index](./doc/README.md)
- [Product Requirements](./doc/product/prd.md)
- [Tech Stack and Architecture](./doc/product/tech-stack.md)
- [Roadmap](./doc/product/roadmap.md)
- [Phase 0 Validation Report](./doc/execution/phase-0/validation-report.md)

## Project Status

Right now this repo is optimizing for three things:

1. make the default local recording path actually work
2. use official vendor telemetry where accuracy matters
3. build a structured, explainable data layer that future UI and AI tooling can rely on

If you want to continue from the current state, start with `doc/README.md` and the execution documents for Phase 0 and Phase 1.
