import type { EChartsCoreOption } from "echarts/core";

import type { CurvePoint, FanPlan } from "../chatSteps";
import { formatNumber } from "../format";
import type { Palette } from "./palette";
import { escapeHtml } from "./timeline";
import { tr } from "../language";

const MARGIN = 5;

export const fanCurveColors = (palette: Palette) => [palette.cpu, palette.apps[1].fill];

/** 曲线两端以外转速不变，和主板的做法一致。 */
function extend(points: CurvePoint[], from: number, to: number): Array<[number, number]> {
  const inner = points.map((point): [number, number] => [point.temperature_c, point.duty_percent]);
  const [first, last] = [inner[0], inner[inner.length - 1]];
  return [
    ...(first[0] > from ? [[from, first[1]] as [number, number]] : []),
    ...inner,
    ...(last[0] < to ? [[to, last[1]] as [number, number]] : []),
  ];
}

/** 横轴温度，纵轴风扇百分比；虚线是现在的实际情况，底色是平时的温度范围。 */
export function buildFanCurveChart({ plans, current, usual }: FanPlan, palette: Palette): EChartsCoreOption {
  const colors = fanCurveColors(palette);
  const temperatures = [...plans.flatMap((plan) => plan.points), ...current].map((point) => point.temperature_c);
  const from = Math.floor((Math.min(...temperatures) - MARGIN) / 5) * 5;
  const to = Math.ceil((Math.max(...temperatures) + 1) / 5) * 5;
  const axisLabel = { color: palette.inkMuted, fontSize: 11 };
  const axis = { type: "value", axisLine: { show: false }, axisTick: { show: false }, splitLine: { show: false } };
  const label = (name: string, color: string) => ({
    show: true,
    formatter: escapeHtml(name),
    color,
    fontSize: 11,
  });
  return {
    animation: false,
    textStyle: { fontFamily: '"Segoe UI Variable Text", "Segoe UI", system-ui, "Microsoft YaHei UI", sans-serif' },
    grid: { left: 44, right: 16, top: 24, bottom: 26 },
    xAxis: { ...axis, min: from, max: to, axisLabel: { ...axisLabel, formatter: "{value}°C" } },
    yAxis: {
      ...axis,
      min: 0,
      max: 100,
      interval: 25,
      axisLabel: { ...axisLabel, formatter: "{value}%" },
      splitLine: { lineStyle: { color: palette.grid } },
    },
    tooltip: {
      trigger: "item",
      confine: true,
      borderWidth: 0,
      padding: 10,
      backgroundColor: palette.raised,
      textStyle: { color: palette.ink, fontSize: 12 },
      extraCssText: "border-radius:12px;box-shadow:0 6px 28px rgba(0,0,0,.18)",
      formatter: ({ seriesName, value }: { seriesName: string; value: [number, number] }) =>
        `${escapeHtml(seriesName)}<br><b>${formatNumber(value[0])}°C → ${formatNumber(value[1])}%</b>`,
    },
    series: [
      {
        type: "line",
        name: tr("Now", "现在"),
        data: current.map((point) => [point.temperature_c, point.duty_percent]),
        symbol: "circle",
        symbolSize: 5,
        lineStyle: { color: palette.inkMuted, width: 2, type: "dashed" },
        itemStyle: { color: palette.inkMuted },
        markArea: {
          silent: true,
          itemStyle: { color: palette.inkMuted, opacity: 0.12 },
          // 温度很集中时也要看得见。
          data: [
            [
              {
                xAxis: Math.min(usual[0], (usual[0] + usual[1]) / 2 - 0.5),
                label: { ...label(tr("Usual", "平时"), palette.inkMuted), position: "top" },
              },
              { xAxis: Math.max(usual[1], (usual[0] + usual[1]) / 2 + 0.5) },
            ],
          ],
        },
      },
      ...plans.map((plan, index) => ({
        type: "line",
        name: plan.name,
        data: extend(plan.points, from, to),
        symbol: "circle",
        symbolSize: 9,
        lineStyle: { color: colors[index], width: 2 },
        itemStyle: { color: colors[index], borderColor: palette.surface, borderWidth: 2 },
      })),
    ],
  };
}
