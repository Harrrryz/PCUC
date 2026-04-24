# Windows Host Validation

## 目标

在 Windows 原生 host 上录一条新 session，并自动导出 `Phase 2` 验收需要的 6 份 JSON 证据：

1. `/status`
2. `/sessions/:session_id/review-window`
3. `/sessions/:session_id/app-lanes`
4. `/sessions/:session_id/rankings`
5. `/sessions/:session_id/timeline`
6. `/sessions/:session_id/export-session-json`

## 前提

1. 在 Windows 原生环境执行，不用 WSL 替代。
2. 仓库已拉到最新。
3. 已安装 Rust 工具链。
4. 如只验证 host truth / foreground identity / app-like 默认视图，可先禁用 probe。

## 启动录制

在仓库根目录的 PowerShell 中运行：

```powershell
.\scripts\windows\start-phase2-recorder.ps1 -NoProbe
```

如要带 probe，可去掉 `-NoProbe`：

```powershell
.\scripts\windows\start-phase2-recorder.ps1
```

录制期间至少做这些动作：

1. 切换几个真实前台窗口。
2. 打开或关闭 1 到 2 个桌面应用。
3. 保留一段稳定前台停留时间。

注意：证据要在 recorder 还在运行时抓取；如果先按 `Ctrl+C`，本地 API 也会一起退出。

## 抓取证据

保持 recorder 继续运行，另开一个 PowerShell，在仓库根目录运行：

```powershell
.\scripts\windows\capture-phase2-evidence.ps1
```

脚本会自动：

1. 读取 `/status`
2. 读取 `/sessions`
3. 选取最新 session
4. 导出验收所需 JSON
5. 在 `.artifacts/phase2-windows-evidence/<timestamp>/` 下生成：
   - `status.json`
   - `sessions.json`
   - `review-window.json`
   - `app-lanes.json`
   - `rankings.json`
   - `timeline.json`
   - `export-session-json.json`
   - `summary.txt`

如需指定 session：

```powershell
.\scripts\windows\capture-phase2-evidence.ps1 -SessionId "<session-id>"
```

抓取完成后，再回到 recorder 窗口按 `Ctrl+C` 正常结束录制。

## 验收重点

1. `summary.txt` 中：
   - `host_is_windows=true`
   - `capture_mode=windows-host`
2. `status.json` 不应表达 non-Windows degraded truth。
3. `app-lanes.json` 默认不应退化成明显 raw noise。
4. `review-window.json` / `timeline.json` 中的 foreground identity 不应长期停留在占位符。
5. `export-session-json.json` 中应继续包含：
   - `telemetry`
   - `process_samples`
   - `analysis_bundle`
