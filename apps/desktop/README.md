# PCUC Desktop

The PCUC interface, built with Tauri 2, React 19, TypeScript, Vite and ECharts.

## Development

Start the API in view-only mode, then the interface:

```powershell
.\scripts\windows\start-phase2-recorder.ps1 -Serve
cd apps/desktop
bun install
bun run dev          # open http://localhost:1420 in a browser
bun run tauri dev    # desktop window
```

Checks: `bun run test:run`, `bun run build`.

It connects to `http://127.0.0.1:18787` by default. Set `VITE_RECORDER_BASE_URL` to change that.

## Conventions

- Every text the user sees is written in both languages with `tr(english, chinese)` from `src/language.ts`. English is the default. `src/english.test.tsx` fails if Chinese shows up in the English interface.
- Each request sends the current language in `Accept-Language`, and the recorder answers in that language (`apps/recorder-agent/src/support/language.rs`).
- Metric names and categories come from the API's `display_label` and `category_label`.
- Chart colors live in `src/charts/palette.ts`: CPU is always blue and GPU always orange. Metrics with different units never share a vertical axis.