import { describe, expect, it } from "vitest";

import type { SessionSummary, SessionTimeline } from "../../shared/contracts";
import { buildDetailTimelineBounds, buildVisibleTimelineBounds } from "./timeline";
import { buildReviewWorkspaceData } from "./workspace";

const session: SessionSummary = {
  session_id: "session-1",
  started_at_utc: "2026-04-16T20:00:00Z",
  ended_at_utc: "2026-04-16T20:02:00Z",
  probe_status: "healthy",
  end_reason: "completed",
};

const timeline: SessionTimeline = {
  session_id: "session-1",
  probe_status: "healthy",
  end_reason: "completed",
  events: [
    {
      timestamp_utc: "2026-04-16T20:00:01Z",
      event_type: "ProcessStarted",
      process_name: "R23.exe",
      pid: 1001,
      details: "manual launch",
    },
    {
      timestamp_utc: "2026-04-16T20:00:15Z",
      event_type: "ForegroundWindowChanged",
      process_name: "foreground-window",
      pid: 0,
      details: "Cinebench R23",
    },
    {
      timestamp_utc: "2026-04-16T20:00:45Z",
      event_type: "ForegroundWindowChanged",
      process_name: "foreground-window",
      pid: 0,
      details: "桌面",
    },
    {
      timestamp_utc: "2026-04-16T20:01:40Z",
      event_type: "ProcessExited",
      process_name: "R23.exe",
      pid: 1001,
      details: "manual exit",
    },
  ],
  telemetry: [
    {
      timestamp_utc: "2026-04-16T20:00:02Z",
      key: "cpu.package.temp",
      value: 65.2,
      unit: "C",
      quality_flag: "valid",
    },
    {
      timestamp_utc: "2026-04-16T20:00:12Z",
      key: "cpu.package.temp",
      value: 68.4,
      unit: "C",
      quality_flag: "valid",
    },
    {
      timestamp_utc: "2026-04-16T20:00:22Z",
      key: "gpu.package.power",
      value: 112.6,
      unit: "W",
      quality_flag: "valid",
    },
  ],
};

describe("buildReviewWorkspaceData", () => {
  it("会把 timeline 数据转换成回看工作台需要的 UI 对象", () => {
    const bounds = buildDetailTimelineBounds(session, timeline);
    const visibleBounds = buildVisibleTimelineBounds(bounds, 60_000, 0);
    const workspace = buildReviewWorkspaceData({
      session,
      timeline,
      visibleBounds,
    });

    expect(workspace.overview.sessionId).toBe("session-1");
    expect(workspace.overview.minimapMetric?.key).toBe("cpu.package.temp");
    expect(workspace.overview.metricSummaries.map((item) => item.key)).toEqual(
      expect.arrayContaining(["cpu.package.temp", "gpu.package.power"]),
    );

    expect(workspace.window.markers.map((marker) => marker.kind)).toEqual([
      "start",
      "focus",
      "focus",
    ]);
    expect(workspace.window.markers[0]?.label).toBe("R23.exe 启动");
    expect(workspace.window.markers[1]?.label).toBe("Cinebench R23");

    expect(workspace.appLanes.lanes.map((lane) => lane.label)).toEqual(
      expect.arrayContaining(["R23.exe", "Cinebench R23", "桌面"]),
    );
    expect(workspace.appLanes.lanes.find((lane) => lane.label === "R23.exe")?.segments).toEqual([
      expect.objectContaining({
        state: "background",
        startAtUtc: "2026-04-16T20:00:01Z",
        endAtUtc: "2026-04-16T20:01:40Z",
      }),
    ]);
    expect(workspace.appLanes.lanes.find((lane) => lane.label === "Cinebench R23")?.segments).toEqual([
      expect.objectContaining({
        state: "in_focus",
        startAtUtc: "2026-04-16T20:00:15Z",
        endAtUtc: "2026-04-16T20:00:45Z",
      }),
    ]);

    expect(workspace.rankings.groups).toEqual([
      expect.objectContaining({
        id: "cpu",
        status: "insufficient_data",
      }),
      expect.objectContaining({
        id: "memory",
        status: "insufficient_data",
      }),
      expect.objectContaining({
        id: "thermal",
        status: "available",
      }),
      expect.objectContaining({
        id: "frequency",
        status: "insufficient_data",
      }),
    ]);
    expect(workspace.rankings.groups.find((group) => group.id === "thermal")?.entries[0]).toEqual(
      expect.objectContaining({
        label: "R23.exe",
      }),
    );
  });

  it("会直接使用 telemetry 生成指标概览和窗口波形", () => {
    const bounds = buildDetailTimelineBounds(session, timeline);
    const visibleBounds = buildVisibleTimelineBounds(bounds, 60_000, 0);
    const workspace = buildReviewWorkspaceData({
      session,
      timeline,
      visibleBounds,
    });

    expect(workspace.overview.minimapMetric?.key).toBe("cpu.package.temp");
    expect(workspace.overview.metricSummaries.map((item) => item.key)).toEqual(
      expect.arrayContaining(["cpu.package.temp", "gpu.package.power"]),
    );
    expect(workspace.window.metricSeries.map((series) => series.key)).toEqual(
      expect.arrayContaining(["cpu.package.temp", "gpu.package.power"]),
    );
  });
});
