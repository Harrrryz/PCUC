# PCUC Desktop

`apps/desktop` 是 `Phase 2` 的桌面回看工作台工程。

当前代码已经从“只读回看 MVP 骨架”进入“正式消费 review API 的回看工作台”阶段，不再满足于：

1. 事件列表
2. 最小波形图
3. 简单时间窗口滑杆

正式目标见：

- [Session Review Workspace Target](./docs/session-review-target.md)

当前已落代码范围：

1. 会话列表页
2. 基于正式 `/review-*` 读取面的详情工作台
3. 顶部工具栏与时间范围控制
4. 全局时间缩略图
5. 硬件微观波形区
6. 瞬态触发标记轨
7. 应用生命周期泳道
8. 智能过滤与排行侧栏
9. 基于本机时间的时间窗口 preset / 滑杆联动回看
10. loading / empty / error 基础状态

当前仍待补范围：

1. 接入更准确的 `app lanes`、`timeline markers` 与 `process rankings`
2. 让应用泳道和排行不再依赖缺失资源样本时的降级状态
3. 接入真正的进程资源连续样本
4. 保持工作台页面结构稳定，继续替换底层数据质量

当前约束：

1. 现有代码仍主要消费 `GET /sessions` 与 `GET /sessions/:session_id/review-*`
2. 前端仍保留本地 workspace adapter 作为测试与过渡用工具，不再是详情页主数据源
3. `Phase 2` 不做实时录制刷新
4. `ActivityWatch` 与 `HWiNFO` 适配器不属于当前阶段

后端状态：

1. `recorder-agent` 已经提供：
   - `GET /sessions/:session_id/review-overview`
   - `GET /sessions/:session_id/review-window`
   - `GET /sessions/:session_id/app-lanes`
   - `GET /sessions/:session_id/rankings`
2. 当前桌面端已经切到这些正式读取面。

开发命令：

```bash
bun install
bun run test:run
bun run build
```

如果需要跑 Tauri 桌面壳：

```bash
bun run tauri dev
```

说明：

- 当前前端默认直连 `http://127.0.0.1:18787`
- 如需改成本地 recorder 其他地址，可设置 `VITE_RECORDER_BASE_URL`
- Linux 开发宿主若缺少 `pkg-config`、`webkit2gtk` / `rsvg2`，Tauri 壳层可能无法本机启动；这不影响前端测试与构建
