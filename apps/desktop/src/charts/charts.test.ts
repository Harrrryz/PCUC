import { describe, expect, it } from "vitest";

import { formatApp, formatRange } from "../format";
import { analysis, appUsage, at, reviewWindow } from "../test/fixtures";
import { breakAtGaps, buildCoreGrid, buildGpuGrid, buildPeakCorePoints, summarizeApps, valueAt } from "./data";
import { describeBands, describeOffsets, summarizeSwitches } from "../analysis";
import { buildCurveChart } from "./curve";
import { buildGpuHeatmap, buildHeatmap } from "./heatmap";
import { PALETTES, rampColor, readableInk } from "./palette";
import { buildPanels, buildTimeline, describeRise } from "./timeline";
import { assignUsageColors, buildLayers, buildUsageChart, hideApps, mergeApps, type AppLoad } from "./usage";

const bounds = { startMs: Date.parse(at(0)), endMs: Date.parse(at(4)) };

describe("chart data", () => {
  it("orders cores numerically and keeps sleeping cores as zero", () => {
    const grid = buildCoreGrid(reviewWindow, "effective_clock", bounds.startMs, bounds.endMs);

    expect(grid.rows.map((core) => core.index)).toEqual([0, 2, 10]);
    expect(grid.rows[0].values).toEqual([0, 0, 5200, 100]);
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

});

describe("app usage", () => {
  const load = (app: string, value: number): AppLoad => ({ app, averagePercent: value, values: [value] });

  it("merges processes of the same app and stacks the rest below", () => {
    const apps = mergeApps(appUsage);
    expect(apps.map((item) => [item.app, item.averagePercent])).toEqual([
      ["Steam", 11],
      ["Windows 系统服务", 10],
      ["Windows Defender 杀毒", 8],
      ["idle", 1],
    ]);

    const slots = new Map<string, number>();
    assignUsageColors(slots, apps, 2, 1_000);
    const layers = buildLayers(appUsage, apps, slots, PALETTES.light);
    expect(layers.map((layer) => layer.name)).toEqual(["其他", "Windows Defender 杀毒", "Steam"]);
    expect(layers[0].values).toEqual([13, 13, 13, null]);

    const option = buildUsageChart(appUsage, apps, layers, bounds, PALETTES.light, true);
    const { formatter } = option.tooltip as { formatter: (params: unknown) => string };
    const html = formatter([{ axisValue: Date.parse(at(2)) + 500 }]);
    expect(html).toContain("合计 273.0%");
    expect(html.indexOf("Windows Defender 杀毒")).toBeLessThan(html.indexOf("Steam"));
    expect(formatter([{ axisValue: Date.parse(at(3)) + 500 }])).toBe("");

    const shown = hideApps(apps, layers, new Set(["Windows Defender 杀毒", "其他"]));
    expect(shown.layers.map((layer) => layer.name)).toEqual(["Steam"]);
    expect(shown.apps.map((item) => item.app)).toEqual(["Steam"]);
  });

  it("prefers steady usage over short spikes in long ranges", () => {
    const steady = { app: "steady", averagePercent: 13, values: [13, 13] };
    const spike = { app: "spike", averagePercent: 1, values: [0, 90] };
    const pick = (bucketMs: number) => {
      const slots = new Map<string, number>();
      assignUsageColors(slots, [steady, spike], 1, bucketMs);
      return [...slots.keys()];
    };
    expect([pick(1_000), pick(60_000)]).toEqual([["spike"], ["steady"]]);
  });

  it("keeps colors stable until another app is clearly busier", () => {
    const slots = new Map<string, number>();
    assignUsageColors(slots, [load("a", 50), load("b", 40), load("c", 10)], 2, 1_000);
    expect([...slots]).toEqual([["a", 0], ["b", 1]]);
    assignUsageColors(slots, [load("a", 50), load("b", 40), load("c", 60)], 2, 1_000);
    expect(slots.has("c")).toBe(false);
    assignUsageColors(slots, [load("a", 50), load("b", 40), load("c", 90)], 2, 1_000);
    expect([...slots]).toEqual([["a", 0], ["c", 1]]);
    assignUsageColors(slots, [load("c", 90), load("d", 1)], 2, 1_000);
    expect([...slots]).toEqual([["c", 1], ["d", 0]]);
  });
});

describe("recording analysis", () => {
  it("ignores switches between processes of the same app", () => {
    const [steam, ...rest] = summarizeSwitches(analysis.foreground_apps);

    expect(rest).toEqual([]);
    expect(steam).toMatchObject({ app: "Steam", foregroundSeconds: 40, power: 42.4, temperature: 9.9, clock: 656 });
    expect(steam.averagePower).toBeCloseTo(50.05);
    expect(steam.switches[0].other_increases.map((item) => item.app)).toEqual(["MsMpEng.exe"]);
  });

  it("describes offsets and frequency bands", () => {
    expect(describeOffsets(analysis)).toBe("CCD0 CO -25，CCD1 CO -30");
    expect(describeOffsets({ ...analysis, cores: [] })).toBe("没有记录 CO 值");
    expect(describeBands(analysis.band_edges_mhz)).toEqual(["5.0G 以下", "5.0–5.2", "5.2–5.4", "5.4G 以上"]);
  });

  it("compares two recordings at the same frequency", () => {
    const style = { formatX: String, unit: "V", digits: 3 };
    const base = [{ ...analysis.voltage_by_clock[0], median: 1.2 }];
    const option = buildCurveChart(analysis.voltage_by_clock, base, style, PALETTES.dark);
    const { formatter } = option.tooltip as { formatter: (params: unknown) => string };

    expect(formatter([{ axisValue: 5250 }])).toMatch(/这次<b>1\.170 V.*对比<b>1\.200 V/);
    expect(formatter([{ axisValue: 5350 }])).not.toContain("对比");
  });

  it("picks readable text for every heat level", () => {
    expect(readableInk("#eef5fe")).toBe("#0b0b0b");
    expect(readableInk("#1757ac")).toBe("#ffffff");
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
    const option = buildTimeline(reviewWindow, panels, "clock", [], bounds, PALETTES.light);
    const names = (option.series as Array<{ name?: string }>).map((series) => series.name).filter(Boolean);
    expect(names).toEqual(["最快核心", "平均"]);

    const formatter = (option.tooltip as { formatter: (params: unknown) => string }).formatter;
    const html = formatter([{ axisValue: Date.parse(at(2)) + 600 }]);
    expect(html).toContain("62.0 °C");
    expect(html).toContain("5,200 MHz");
    expect(html).not.toContain("<b>哔哩哔哩");
  });

  it("shows GPU readings the same way as CPU readings", () => {
    const panels = buildPanels(reviewWindow, PALETTES.light, "gpu");
    const names = Object.values(panels).map((panel) => panel.lines.map((line) => [line.name, line.points.slice(-1)[0]?.[1]]));
    expect(names).toEqual([
      [["核心", 42], ["显存", 56]],
      [["GPU", undefined]],
      [["核心", 500]],
      [["核心", 3], ["显存", 41]],
    ]);

    // 读不到的部分不占一行；颜色固定按 0 到 100% 深浅，不随数据变化。
    const grid = buildGpuGrid(reviewWindow, bounds.startMs, bounds.endMs);
    expect(grid.rows.map((row) => row.label)).toEqual(["核心", "显存占用", "风扇 1"]);
    expect([grid.min, grid.max]).toEqual([0, 100]);
    const { option } = buildGpuHeatmap(grid, PALETTES.light);
    const { formatter } = option.tooltip as { formatter: (params: unknown) => string };
    expect(formatter({ value: [2, 0, 99, 0] })).toContain("核心<b>99%</b>");
  });

  it("explains the rise when pointing at its marker or highlighted area", () => {
    const panels = buildPanels(reviewWindow, PALETTES.light);
    const option = buildTimeline(reviewWindow, panels, "load", reviewWindow.anomaly_spans, bounds, PALETTES.light);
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
      return new Map(grid.rows[0].values.map((value, bin) => [grid.startMs + bin * grid.binMs, value]));
    };

    const before = [...cellsAt(10_000)].slice(1, -1);
    const after = cellsAt(12_000);
    const shared = before.filter(([ms]) => after.has(ms)).slice(2);
    expect(shared.length).toBeGreaterThan(200);
    expect(shared.every(([ms, value]) => after.get(ms) === value)).toBe(true);
  });

  it("separates CCDs with an empty row", () => {
    const grid = buildCoreGrid(reviewWindow, "effective_clock", bounds.startMs, bounds.endMs);
    const { option } = buildHeatmap(grid, "effective_clock", new Map([[0, "CCD0"], [2, "CCD0"], [10, "CCD1"]]), PALETTES.dark);

    expect((option.yAxis as { data: string[] }).data).toEqual(["C0", "C2", "", "C10"]);
  });

  it("interpolates the ramp between its ends", () => {
    expect(rampColor(["#000000", "#ffffff"], 0.5)).toBe("rgb(128, 128, 128)");
    expect(rampColor(["#000000", "#ffffff"], 9)).toBe("rgb(255, 255, 255)");
  });
});
