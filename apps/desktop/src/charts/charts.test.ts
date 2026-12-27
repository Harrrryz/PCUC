import { describe, expect, it } from "vitest";

import { formatRange } from "../format";
import { at, reviewWindow } from "../test/fixtures";
import { breakAtGaps, buildAppRows, buildCoreGrid, buildPeakCorePoints, OTHER_APPS, valueAt } from "./data";
import { buildHeatmap } from "./heatmap";
import { PALETTES, rampColor } from "./palette";
import { buildTimeline } from "./timeline";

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

  it("keeps the most used apps and merges the rest", () => {
    const activities = Array.from({ length: 12 }, (_, index) => ({
      app: `app-${index}`,
      title: "",
      start_at_utc: at(0),
      end_at_utc: at(index + 1),
    }));

    const rows = buildAppRows(activities);

    expect(rows).toHaveLength(8);
    expect(rows[0].app).toBe("app-5");
    expect(rows[7]).toMatchObject({ app: OTHER_APPS });
    expect(rows[7].activities).toHaveLength(5);
  });
});

describe("time labels", () => {
  it("adds dates only to long ranges", () => {
    const start = new Date(2026, 0, 1, 8, 30, 5).getTime();

    expect(formatRange(start, start + 60_000)).toBe("08:30:05 – 08:31:05");
    expect(formatRange(start, start + 24 * 3_600_000)).toBe("01-01 08:30 – 01-02 08:30");
  });
});

describe("chart options", () => {
  it("gives every measure its own axis and escapes window titles", () => {
    const { option } = buildTimeline(reviewWindow, reviewWindow.anomaly_spans, bounds, PALETTES.light);
    const titles = (option.title as Array<{ text: string }>).map((title) => title.text);
    expect(titles).toEqual(["温度（°C）", "CPU 有效频率（MHz）", "正在使用的软件"]);
    expect(option.yAxis).toHaveLength(3);

    const formatter = (option.tooltip as { formatter: (params: unknown) => string }).formatter;
    const html = formatter([{ axisValue: Date.parse(at(2)) }]);
    expect(html).toContain("62.0 °C");
    expect(html).not.toContain("<b>哔哩哔哩");
  });

  it("separates CCDs with an empty row", () => {
    const grid = buildCoreGrid(reviewWindow, "effective_clock", bounds.startMs, bounds.endMs);
    const { option } = buildHeatmap(grid, "effective_clock", new Map([[0, 0], [2, 0], [10, 1]]), PALETTES.dark);

    expect((option.yAxis as { data: string[] }).data).toEqual(["CCD0 核心 0", "CCD0 核心 2", "", "CCD1 核心 10"]);
  });

  it("interpolates the ramp between its ends", () => {
    expect(rampColor(["#000000", "#ffffff"], 0.5)).toBe("rgb(128, 128, 128)");
    expect(rampColor(["#000000", "#ffffff"], 9)).toBe("rgb(255, 255, 255)");
  });
});
