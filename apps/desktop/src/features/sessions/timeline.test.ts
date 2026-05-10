import { describe, expect, it } from "vitest";

import {
  buildFocusedTimelineBounds,
  buildMetricSummaries,
  buildDetailTimelineBounds,
  buildEventTrackMarkers,
  buildTimelineTicks,
  buildVisibleTimelineBounds,
  buildWindowStartPercent,
  formatLocalClock,
  formatLocalDateTime,
  selectMetricSeries,
} from "./timeline";

describe("buildEventTrackMarkers", () => {
  it("会把高密度事件收敛成较少的摘要标记", () => {
    const markers = buildEventTrackMarkers(
      [
        {
          timestamp_utc: "2026-04-16T20:00:00Z",
          event_type: "ProcessStarted",
          process_name: "R23.exe",
          pid: 1001,
          details: "manual launch",
        },
        {
          timestamp_utc: "2026-04-16T20:00:01Z",
          event_type: "ProcessStarted",
          process_name: "GameBar.exe",
          pid: 1002,
          details: "overlay launch",
        },
        {
          timestamp_utc: "2026-04-16T20:00:02Z",
          event_type: "ForegroundWindowChanged",
          process_name: "foreground-window",
          pid: 0,
          details: "Cinebench R23",
        },
        {
          timestamp_utc: "2026-04-16T20:00:03Z",
          event_type: "ProcessExited",
          process_name: "GameBar.exe",
          pid: 1002,
          details: "overlay exit",
        },
        {
          timestamp_utc: "2026-04-16T20:00:40Z",
          event_type: "ForegroundWindowChanged",
          process_name: "foreground-window",
          pid: 0,
          details: "桌面",
        },
      ],
      {
        startMs: Date.parse("2026-04-16T20:00:00Z"),
        endMs: Date.parse("2026-04-16T20:01:00Z"),
      },
    );

    expect(markers).toHaveLength(2);
    expect(markers[0].label).toBe("R23.exe +3");
    expect(markers[0].eventCount).toBe(4);
    expect(markers[1].label).toBe("桌面");
    expect(markers.every((marker) => marker.laneIndex >= 0 && marker.laneIndex <= 2)).toBe(true);
  });
});

describe("buildTimelineTicks", () => {
  it("会给事件轨生成固定数量的时间刻度", () => {
    const ticks = buildTimelineTicks(
      {
        startMs: Date.parse("2026-04-16T20:00:00Z"),
        endMs: Date.parse("2026-04-16T20:01:00Z"),
      },
      5,
      "America/New_York",
    );

    expect(ticks).toHaveLength(5);
    expect(ticks[0].label).toBe("16:00:00 EDT");
    expect(ticks[2].label).toBe("16:00:30 EDT");
    expect(ticks[4].label).toBe("16:01:00 EDT");
    expect(ticks[4].offsetPercent).toBe(100);
  });
});

describe("local time formatters", () => {
  it("会把 UTC 时间格式化为本地日期时间", () => {
    expect(formatLocalDateTime("2026-04-16T20:00:00Z", "America/New_York")).toBe(
      "2026-04-16 16:00:00 EDT",
    );
  });

  it("会把时间戳格式化为本地时钟刻度", () => {
    expect(
      formatLocalClock(Date.parse("2026-04-16T20:00:00Z"), "America/New_York"),
    ).toBe("16:00:00 EDT");
  });
});

describe("buildVisibleTimelineBounds", () => {
  it("会在缩放后返回可平移的可见时间窗口", () => {
    const window = buildVisibleTimelineBounds(
      {
        startMs: Date.parse("2026-04-16T20:00:00Z"),
        endMs: Date.parse("2026-04-16T20:05:00Z"),
      },
      60_000,
      1,
    );

    expect(window.startMs).toBe(Date.parse("2026-04-16T20:04:00Z"));
    expect(window.endMs).toBe(Date.parse("2026-04-16T20:05:00Z"));
  });
});

describe("buildDetailTimelineBounds", () => {
  it("会直接从 telemetry 计算时间边界", () => {
    const bounds = buildDetailTimelineBounds(undefined, {
      session_id: "session-1",
      probe_status: "healthy",
      end_reason: "completed",
      events: [],
      telemetry: [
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
    });

    expect(bounds.startMs).toBe(Date.parse("2026-04-16T20:00:12Z"));
    expect(bounds.endMs).toBe(Date.parse("2026-04-16T20:00:22Z"));
  });
});

describe("event focus helpers", () => {
  it("会围绕事件时间计算聚焦窗口并限制在 session 边界内", () => {
    const focused = buildFocusedTimelineBounds(
      {
        startMs: Date.parse("2026-04-16T20:00:00Z"),
        endMs: Date.parse("2026-04-16T20:05:00Z"),
      },
      60_000,
      Date.parse("2026-04-16T20:04:20Z"),
    );

    expect(focused.startMs).toBe(Date.parse("2026-04-16T20:04:00Z"));
    expect(focused.endMs).toBe(Date.parse("2026-04-16T20:05:00Z"));
  });

  it("会把聚焦窗口换算成滑杆百分比", () => {
    const percent = buildWindowStartPercent(
      {
        startMs: Date.parse("2026-04-16T20:00:00Z"),
        endMs: Date.parse("2026-04-16T20:05:00Z"),
      },
      60_000,
      Date.parse("2026-04-16T20:04:00Z"),
    );

    expect(percent).toBe(100);
  });
});

describe("buildMetricSummaries", () => {
  it("会生成更可读的指标名称、类别和摘要值", () => {
    const summaries = buildMetricSummaries([
      {
        key: "cpu.package.temp",
        unit: "C",
        points: [
          ["2026-04-16T20:00:02Z", 65.2],
          ["2026-04-16T20:00:03Z", 68.4],
        ],
      },
      {
        key: "gpu.package.power",
        unit: "W",
        points: [["2026-04-16T20:00:04Z", 112.6]],
      },
    ]);

    expect(summaries[0].displayLabel).toBe("CPU 温度");
    expect(summaries[0].categoryLabel).toBe("温度");
    expect(summaries[0].latestValue).toBe(68.4);
    expect(summaries[0].minValue).toBe(65.2);
    expect(summaries[1].displayLabel).toBe("GPU 功耗");
    expect(summaries[1].categoryLabel).toBe("功耗");
  });

  it("会为内存类 Unknown 单位补全可读单位", () => {
    const summaries = buildMetricSummaries([
      {
        key: "raw.data.memory_available",
        unit: "Unknown",
        points: [["2026-04-16T20:00:02Z", 23.297016143798828]],
      },
    ]);

    expect(summaries[0].displayLabel).toBe("可用内存");
    expect(summaries[0].categoryLabel).toBe("内存");
    expect(summaries[0].unit).toBe("GiB");
  });
});

describe("selectMetricSeries", () => {
  it("会优先保留代表性的 CPU/GPU/内存指标，而不是只截前四条", () => {
    const series = selectMetricSeries([
      {
        timestamp_utc: "2026-04-16T20:00:00Z",
        key: "raw.load.cpu_total",
        value: 42.2,
        unit: "Unknown",
        quality_flag: "valid",
      },
      {
        timestamp_utc: "2026-04-16T20:00:00Z",
        key: "raw.load.cpu_core_max",
        value: 88.4,
        unit: "Unknown",
        quality_flag: "valid",
      },
      {
        timestamp_utc: "2026-04-16T20:00:00Z",
        key: "raw.power.package",
        value: 132.5,
        unit: "Unknown",
        quality_flag: "valid",
      },
      {
        timestamp_utc: "2026-04-16T20:00:00Z",
        key: "raw.temperature.core_(tctl_tdie)",
        value: 71.2,
        unit: "Unknown",
        quality_flag: "valid",
      },
      {
        timestamp_utc: "2026-04-16T20:00:00Z",
        key: "gpu.package.power",
        value: 144.2,
        unit: "W",
        quality_flag: "valid",
      },
      {
        timestamp_utc: "2026-04-16T20:00:00Z",
        key: "raw.data.memory_available",
        value: 23.3,
        unit: "Unknown",
        quality_flag: "valid",
      },
      {
        timestamp_utc: "2026-04-16T20:00:00Z",
        key: "raw.data.memory_used",
        value: 5.1,
        unit: "Unknown",
        quality_flag: "valid",
      },
    ]);

    expect(series).toHaveLength(7);
    expect(series.map((item) => item.key)).toEqual(
      expect.arrayContaining([
        "raw.load.cpu_total",
        "raw.load.cpu_core_max",
        "raw.power.package",
        "raw.temperature.core_(tctl_tdie)",
        "gpu.package.power",
        "raw.data.memory_available",
        "raw.data.memory_used",
      ]),
    );
  });
});
