# Recorder API

## Live view and recordings

The recorder always writes a rolling 24-hour buffer (at most 2 GB). Recordings are separate copies made from it, so the cleanup never touches them.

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

## Per-core tuning

On Ryzen 9000 desktop CPUs the recorder reads the active Curve Optimizer offset of every core once at startup and stores it with each recording. It needs administrator rights and PawnIO. The probe can only send the read command; it never changes BIOS or CPU settings.

The tuning page shows what was measured for every core and does not suggest offsets. "Copy for AI" copies the same data as text, without window titles.

On other CPUs, enter the offsets on the tuning page. A recorder started with `start-phase2-recorder.ps1` also loads them from `.artifacts/tuning-profile.json`. Core numbers start at 0 and match the `cpu.core.N.*` metrics.

```json
{ "note": "PBO +200", "core_offsets": { "0": -20, "6": -30 } }
```

- `GET /sessions/:id/core-tuning`: per-core clocks, temperature, power and WHEA errors under load. `clock_below_peers` only compares moments when all cores of a CCD are loaded.
- `GET /core-tuning/compare?base=:id&target=:id`: differences between two sessions
- `GET /sessions/:id/hardware-errors`: WHEA errors recorded by Windows during the session
- `GET` / `PUT /sessions/:id/tuning-profile`: read or correct the BIOS notes of a session

`apic_core_id` is the hardware core id. It skips disabled cores, so check it against the BIOS numbering before changing a single core.
