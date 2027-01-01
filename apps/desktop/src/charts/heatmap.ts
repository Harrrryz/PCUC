import type { CustomSeriesRenderItem } from "echarts";
import type { EChartsCoreOption } from "echarts/core";

import { formatClock, formatNumber } from "../format";
import type { CoreGrid, CoreMetric, GpuGrid } from "./data";
import { rampColor, type Palette } from "./palette";
import { PLOT_LEFT, PLOT_RIGHT } from "./timeline";
import { tr } from "../language";

export const CORE_METRICS: Record<CoreMetric, { label: string; unit: string; digits: number; fromZero: boolean }> = {
  effective_clock: { label: tr("Clock", "频率"), unit: "MHz", digits: 0, fromZero: true },
  temp: { label: tr("Temperature", "温度"), unit: "°C", digits: 1, fromZero: false },
  power: { label: tr("Power", "功耗"), unit: "W", digits: 1, fromZero: true },
  c0_residency: { label: tr("Active time", "活跃占比"), unit: "%", digits: 0, fromZero: true },
};

const ROW_HEIGHT = 12;

const drawCell: CustomSeriesRenderItem = (_params, api) => {
  const [left, top] = api.coord([api.value(0), api.value(1)]);
  const [width, height] = api.size!([1, 1]) as number[];
  return {
    type: "rect",
    // 横向铺满表示时间连续，纵向留 2px 区分核心。
    shape: { x: left - width / 2, y: top - height / 2 + 1, width: width + 0.5, height: height - 2 },
    style: { fill: api.visual("color") },
  };
};

export function buildHeatmap(
  grid: CoreGrid,
  metric: CoreMetric,
  /** 每个核心所属的组，换组时空一行。 */
  groupByCore: Map<number, string>,
  palette: Palette,
): Heatmap {
  const { label, unit, digits, fromZero } = CORE_METRICS[metric];
  const groupAt = (position: number) => groupByCore.get(grid.rows[position].index) ?? "";
  const rows = grid.rows.map((core, position) => ({
    label: `C${core.index}`,
    values: core.values,
    startsGroup: position > 0 && groupAt(position) !== groupAt(position - 1),
    describe: (reading: number) => {
      const group = groupByCore.get(core.index);
      const isAsleep = metric === "effective_clock" && reading < 50;
      return `${group ? `${group} ` : ""}${tr("Core", "核心")} ${core.index} ${label}<b>${formatNumber(reading, digits)} ${unit}${isAsleep ? tr(" (asleep)", "（休眠）") : ""}</b>`;
    },
  }));
  return drawRows(rows, { ...grid, min: fromZero ? 0 : grid.min }, ROW_HEIGHT, palette);
}

/** 显卡的行数少，名称又是汉字，行高一些才看得清。 */
const GPU_ROW_HEIGHT = 16;

export function buildGpuHeatmap(grid: GpuGrid, palette: Palette): Heatmap {
  const rows = grid.rows.map(({ label, values }) => ({
    label,
    values,
    startsGroup: false,
    describe: (reading: number) => `${label}<b>${formatNumber(reading)}%</b>`,
  }));
  return drawRows(rows, grid, GPU_ROW_HEIGHT, palette);
}

export interface Heatmap {
  option: EChartsCoreOption;
  height: number;
}

interface HeatmapRow {
  label: string;
  values: Array<number | null>;
  /** 换组时上面空一行。 */
  startsGroup: boolean;
  describe: (reading: number) => string;
}

function drawRows(
  rows: HeatmapRow[],
  { startMs, binMs, min, max }: { startMs: number; binMs: number; min: number; max: number },
  rowHeight: number,
  palette: Palette,
): Heatmap {
  const spread = Math.max(max - min, 1e-6);
  const rowLabels: string[] = [];
  const cells: Array<{ value: [number, number, number, number]; itemStyle: { color: string } }> = [];
  rows.forEach(({ label, values, startsGroup }, position) => {
    if (startsGroup) {
      rowLabels.push("");
    }
    const row = rowLabels.length;
    rowLabels.push(label);
    values.forEach((value, bin) => {
      if (value !== null) {
        cells.push({
          value: [bin, row, value, position],
          itemStyle: { color: rampColor(palette.ramp, (value - min) / spread) },
        });
      }
    });
  });

  return {
    height: rowLabels.length * rowHeight + 4,
    option: {
      animation: false,
      grid: { left: PLOT_LEFT, right: PLOT_RIGHT, top: 0, bottom: 4 },
      xAxis: {
        type: "category",
        data: (rows[0]?.values ?? []).map((_, bin) => bin),
        show: false,
      },
      yAxis: {
        type: "category",
        inverse: true,
        data: rowLabels,
        axisLine: { show: false },
        axisTick: { show: false },
        axisLabel: { color: palette.inkMuted, fontSize: 10, interval: 0, margin: 4 },
      },
      tooltip: {
        trigger: "item",
        confine: true,
        borderWidth: 0,
        padding: 14,
        backgroundColor: palette.raised,
        extraCssText: "border-radius:12px;box-shadow:0 6px 28px rgba(0,0,0,.18)",
        textStyle: { color: palette.ink, fontSize: 12 },
        formatter: ({ value }: { value: [number, number, number, number] }) => {
          const [bin, , reading, position] = value;
          return `<div class="tip"><strong>${formatClock(startMs + bin * binMs)}</strong><div class="tip-row">${rows[position].describe(reading)}</div></div>`;
        },
      },
      series: [{ type: "custom", renderItem: drawCell, encode: { x: 0, y: 1 }, data: cells }],
    },
  };
}
