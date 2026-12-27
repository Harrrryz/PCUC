# PCUC Desktop

录制回看界面，使用 Tauri 2、React 19、TypeScript、Vite 和 ECharts。

## 页面

- **实时**：不断更新的最近 24 小时，可以开始录制、保存刚才 5 分钟或暂停记录。
- **录制**：保存下来的录制，可以删除。
- **时间轴**：温度、功耗、频率、负载、正在使用的软件和每个核心共用一条时间轴；列出每次快速升温及当时的线索。
- **核心调校**：每个核心的满载表现、硬件错误和 BIOS 偏移，可以对比两次录制。
- **设置**：浅色、深色或跟随系统。

## 开发

先启动只看不录的接口，再启动前端：

```powershell
.\scripts\windows\start-phase2-recorder.ps1 -Serve
cd apps/desktop
bun install
bun run dev          # 浏览器打开 http://localhost:1420
bun run tauri dev    # 桌面窗口
```

检查：`bun run test:run`、`bun run build`。

默认连接 `http://127.0.0.1:18787`，可以用 `VITE_RECORDER_BASE_URL` 修改。

## 约定

- 指标名称和分类直接使用接口返回的 `display_label`、`category_label`。
- 图表配色集中在 `src/charts/palette.ts`：CPU 固定蓝色，GPU 固定橙色；不同单位的指标分开画，不共用纵轴。
