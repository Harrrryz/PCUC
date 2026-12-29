import type { CustomSeriesRenderItem } from "echarts";
import type { EChartsCoreOption } from "echarts/core";

import type { CurvePoint } from "../api";
import { formatNumber } from "../format";
import { PLOT_LEFT, PLOT_RIGHT } from "./timeline";
import type { Palette } from "./palette";
import { tr } from "../language";

export interface CurveStyle {
  formatX: (value: number) => string;
  unit: string;
  digits: number;
}

export const VOLTAGE_CURVE: CurveStyle = {
  formatX: (mhz) => `${(mhz / 1_000).toFixed(2)}G`,
  unit: "V",
  digits: 3,
};
export const TEMPERATURE_CURVE: CurveStyle = {
  formatX: (watts) => `${formatNumber(watts, watts % 1 === 0 ? 0 : 1)} W`,
  unit: "°C",
  digits: 1,
};

/** 点太少连不成线，看不出关系。 */
export const MIN_CURVE_POINTS = 2;

/** 两个轴都是数值时不能用堆叠面积，直接画出范围的轮廓。 */
const drawBand =
  (points: CurvePoint[], color: string): CustomSeriesRenderItem =>
  (params, api) =>
    params.dataIndex === 0
      ? {
          type: "polygon",
          shape: {
            points: [
              ...points.map((point) => api.coord([point.x, point.high])),
              ...[...points].reverse().map((point) => api.coord([point.x, point.low])),
            ],
          },
          style: { fill: color, opacity: 0.16 },
        }
      : null;

/** 中间值连成线，浅色是 10% 到 90% 的范围；对比的录制只画虚线。 */
export function buildCurveChart(
  points: CurvePoint[],
  base: CurvePoint[],
  { formatX, unit, digits }: CurveStyle,
  palette: Palette,
): EChartsCoreOption {
  const axisLabel = { color: palette.inkMuted, fontSize: 11 };
  const format = (value: number) => `${formatNumber(value, digits)} ${unit}`;
  const describe = (x: number) => {
    const row = (name: string, color: string, list: CurvePoint[]) => {
      const point = list.find((item) => item.x === x);
      return point
        ? `<div class="tip-row"><i style="background:${color}"></i>${name}<b>${format(point.median)}</b></div><div class="tip-group">${tr("Mostly", "多数时候")} ${format(point.low)} – ${format(point.high)}</div>`
        : "";
    };
    return `<div class="tip"><strong>${formatX(x)}</strong>${row(tr("This one", "这次"), palette.cpu, points)}${row(tr("Compared", "对比"), palette.inkMuted, base)}</div>`;
  };

  return {
    animation: false,
    textStyle: { fontFamily: '"Segoe UI Variable Text", "Segoe UI", system-ui, "Microsoft YaHei UI", sans-serif' },
    grid: { left: PLOT_LEFT, right: PLOT_RIGHT + 12, top: 10, bottom: 24 },
    xAxis: {
      type: "value",
      scale: true,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { show: false },
      axisLabel: { ...axisLabel, hideOverlap: true, formatter: formatX },
    },
    yAxis: {
      type: "value",
      scale: true,
      splitNumber: 4,
      axisLine: { show: false },
      axisTick: { show: false },
      axisLabel,
      splitLine: { lineStyle: { color: palette.grid } },
    },
    tooltip: {
      trigger: "axis",
      confine: true,
      borderWidth: 0,
      padding: 14,
      backgroundColor: palette.raised,
      textStyle: { color: palette.ink, fontSize: 12 },
      extraCssText: "border-radius:12px;box-shadow:0 6px 28px rgba(0,0,0,.18)",
      axisPointer: {
        type: "line",
        lineStyle: { color: palette.inkMuted, width: 1, type: "solid" },
        label: { show: false },
      },
      formatter: (params: Array<{ axisValue: number }>) => (params[0] ? describe(Number(params[0].axisValue)) : ""),
    },
    series: [
      {
        type: "custom",
        silent: true,
        renderItem: drawBand(points, palette.cpu),
        // 上下边界都放进数据，纵轴才会留出足够的范围。
        data: points.flatMap((point) => [
          [point.x, point.low],
          [point.x, point.high],
        ]),
      },
      {
        type: "line",
        name: tr("Compared", "对比"),
        symbol: "none",
        data: base.map((point) => [point.x, point.median]),
        lineStyle: { color: palette.inkMuted, width: 2, type: "dashed" },
        itemStyle: { color: palette.inkMuted },
      },
      {
        type: "line",
        name: tr("This one", "这次"),
        symbol: "circle",
        symbolSize: 9,
        data: points.map((point) => [point.x, point.median]),
        lineStyle: { color: palette.cpu, width: 2 },
        itemStyle: { color: palette.cpu, borderColor: palette.surface, borderWidth: 2 },
      },
    ],
  };
}
