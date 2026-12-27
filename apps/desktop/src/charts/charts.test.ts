import { describe, expect, it } from "vitest";

import { formatApp, formatRange } from "../format";
import { at, reviewWindow } from "../test/fixtures";
import { assignAppColors, breakAtGaps, buildCoreGrid, buildPeakCorePoints, summarizeApps, valueAt } from "./data";
import { buildHeatmap } from "./heatmap";
import { PALETTES, rampColor } from "./palette";
import { buildPanels, buildTimeline, describeRise } from "./timeline";

const bounds = { startMs: Date.parse(at(0)), endMs: Date.parse(at(4)) };

describe("chart data", () => {
  it("orders cores numerically and keeps sleeping cores as zero", () => {
    const grid = buildCoreGrid(reviewWindow, "effective_clock", bounds.startMs, bounds.endMs);

    expect(grid.cores.map((core) => core.index)).toEqual([0, 2, 10]);
    expect(grid.cores[0].values).toEqual([0, 0, 5200, 100]);
    expect([grid.min, grid.max]).toEqual([0, 5200]);
  });

  it("finds the fastest core at each moment", () => {
    const points = buildPeakCorePoints(reviewWindow);

    expect(points.map(([, value]) => value)).toEqual([20, 900, 5200, 100]);
  });

  it("breaks lines where recording was interrupted", () => {
    const points: Array<[number, number]> = [[0, 1], [1_000, 2], [60_000, 3], [61_000, 4], [62_000, 5], [63_000, 6]];

    expect(breakAtGaps(points).filter(([, value]) => value === null)).toEqual([[1_001, null]]);
  });

  it("reads the latest value not after the pointer", () => {
    expect(valueAt([[10, 1], [20, 2]], 19)).toBe(1);
    expect(valueAt([[10, 1]], 5)).toBeUndefined();
  });

  it("totals app usage inside the visible range", () => {
    const usage = summarizeApps(reviewWindow.foreground_activity, Date.parse(at(1)), Date.parse(at(4)));

    expect(usage).toEqual([
      { app: "chrome", durationMs: 2_000 },
      { app: "Code", durationMs: 1_000 },
    ]);
  });

  it("keeps app colors stable when the ranking changes", () => {
    const slots = new Map<string, number>();
    assignAppColors(slots, [{ app: "a", durationMs: 9 }], 2);
    assignAppColors(slots, [{ app: "b", durationMs: 9 }, { app: "a", durationMs: 1 }, { app: "c", durationMs: 1 }], 2);

    expect([...slots]).toEqual([["a", 0], ["b", 1]]);
  });
});

describe("labels", () => {
  it("uses recognizable names for system processes", () => {
    expect(formatApp("MsMpEng.exe")).toBe("Windows Defender 杀毒");
    expect(formatApp("svchost.exe ×101")).toBe("Windows 系统服务 ×101");
    expect(formatApp("chrome.exe")).toBe("chrome");
  });

  it("adds dates only to long ranges", () => {
    const start = new Date(2026, 0, 1, 8, 30, 5).getTime();

    expect(formatRange(start, start + 60_000)).toBe("08:30:05 – 08:31:05");
    expect(formatRange(start, start + 24 * 3_600_000)).toBe("01-01 08:30 – 01-02 08:30");
  });
});

describe("chart options", () => {
  it("draws one measure per axis and describes all of them in the tooltip", () => {
    const panels = buildPanels(reviewWindow, PALETTES.light);
    const option = buildTimeline(reviewWindow, panels, "clock", [], bounds, () => undefined, PALETTES.light);
    const names = (option.series as Array<{ name?: string }>).map((series) => series.name).filter(Boolean);
    expect(names).toEqual(["最快核心", "平均"]);

    const formatter = (option.tooltip as { formatter: (params: unknown) => string }).formatter;
    const html = formatter([{ axisValue: Date.parse(at(2)) + 600 }]);
    expect(html).toContain("62.0 °C");
    expect(html).toContain("5,200 MHz");
    expect(html).not.toContain("<b>哔哩哔哩");
  });

  it("explains the rise when pointing at its marker or highlighted area", () => {
    const panels = buildPanels(reviewWindow, PALETTES.light);
    const option = buildTimeline(reviewWindow, panels, "load", reviewWindow.anomaly_spans, bounds, () => undefined, PALETTES.light);
    const { formatter } = option.tooltip as { formatter: (params: unknown) => string };
    const area = formatter([{ axisValue: Date.parse(at(2)) }]);
    expect(area).toContain("1 秒升了 11°C");
    expect(area).toContain("chrome<b>多用了 1.2 个核心</b>");
    const gpuRise = { ...reviewWindow.anomaly_spans[0], device: "gpu" as const, usage_increases: [{ app: "game.exe", increase_percent: 93 }] };
    expect(describeRise(gpuRise)).toContain("显卡 1 秒升了");
    expect(describeRise(gpuRise)).toContain("占用高了 93%");

    const triangle = (option.series as Array<{ type: string; tooltip?: { formatter: (params: unknown) => string } }>).find(
      (series) => series.type === "scatter",
    )!;
    expect(triangle.tooltip!.formatter({ dataIndex: 0 })).toBe(area);
  });

  it("keeps heatmap cells in place while the live range moves", () => {
    const start = Date.parse(at(0));
    const spanMs = 300_000;
    const points = Array.from({ length: 400 }, (_, second) => ({
      timestamp_utc: new Date(start + second * 1_000).toISOString(),
      value: (second * 37) % 101,
    }));
    const live = { ...reviewWindow, metric_series: [{ ...reviewWindow.metric_series[0], key: "cpu.core.0.effective_clock", points }] };
    const cellsAt = (offsetMs: number) => {
      const grid = buildCoreGrid(live, "effective_clock", start + offsetMs, start + offsetMs + spanMs);
      return new Map(grid.cores[0].values.map((value, bin) => [grid.startMs + bin * grid.binMs, value]));
    };

    const before = [...cellsAt(10_000)].slice(1, -1);
    const after = cellsAt(12_000);
    const shared = before.filter(([ms]) => after.has(ms)).slice(2);
    expect(shared.length).toBeGreaterThan(200);
    expect(shared.every(([ms, value]) => after.get(ms) === value)).toBe(true);
  });

  it("separates CCDs with an empty row", () => {
    const grid = buildCoreGrid(reviewWindow, "effective_clock", bounds.startMs, bounds.endMs);
    const { option } = buildHeatmap(grid, "effective_clock", new Map([[0, 0], [2, 0], [10, 1]]), PALETTES.dark);

    expect((option.yAxis as { data: string[] }).data).toEqual(["C0", "C2", "", "C10"]);
  });

  it("interpolates the ramp between its ends", () => {
    expect(rampColor(["#000000", "#ffffff"], 0.5)).toBe("rgb(128, 128, 128)");
    expect(rampColor(["#000000", "#ffffff"], 9)).toBe("rgb(255, 255, 255)");
  });
});
