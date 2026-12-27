import type { CustomSeriesRenderItem } from "echarts";
import type { EChartsCoreOption } from "echarts/core";

import type { ReviewWindow, TemperatureRise } from "../api";
import { formatApp, formatClock, formatNumber } from "../format";
import type { VisibleRange } from "./Chart";
import { breakAtGaps, buildAppRows, CPU_TEMPERATURE_KEYS, buildPeakCorePoints, findSeries, toPoints, valueAt, type Point } from "./data";
import type { Palette } from "./palette";

export const PLOT_LEFT = 104;
export const PLOT_RIGHT = 16;
const CHART_HEIGHT = 92;
const CHART_GAP = 42;
const ROW_HEIGHT = 22;
const TOP = 28;

interface Line {
  name: string;
  color: string;
  points: Point[];
}

interface Panel {
  title: string;
  unit: string;
  digits: number;
  lines: Line[];
  fromZero: boolean;
}

function buildPanels(window: ReviewWindow, palette: Palette): Panel[] {
  const cpu = (...keys: string[]): Line => ({
    name: "CPU",
    color: palette.cpu,
    points: toPoints(findSeries(window, ...keys)),
  });
  const gpu = (key: string): Line => ({
    name: "GPU",
    color: palette.gpu,
    points: toPoints(findSeries(window, key)),
  });
  const panels: Panel[] = [
    {
      title: "温度",
      unit: "°C",
      digits: 1,
      fromZero: false,
      lines: [cpu(...CPU_TEMPERATURE_KEYS), gpu("gpu.core.temp")],
    },
    {
      title: "功耗",
      unit: "W",
      digits: 1,
      fromZero: true,
      lines: [cpu("cpu.ppt.power", "cpu.package.power", "raw.power.package"), gpu("gpu.package.power")],
    },
    {
      title: "CPU 有效频率",
      unit: "MHz",
      digits: 0,
      fromZero: true,
      lines: [
        { ...cpu("cpu.effective_clock"), name: "核心平均" },
        {
          name: "最快核心",
          color: palette.peakCore,
          points: buildPeakCorePoints(window),
        },
      ],
    },
    { title: "负载", unit: "%", digits: 0, fromZero: true, lines: [cpu("raw.load.cpu_total"), gpu("gpu.load")] },
  ];
  return panels
    .map((panel) => ({ ...panel, lines: panel.lines.filter((line) => line.points.length > 0) }))
    .filter((panel) => panel.lines.length > 0);
}

const escapeHtml = (text: string) =>
  text.replace(/[&<>"']/g, (character) => `&#${character.charCodeAt(0)};`);

const drawActivity: CustomSeriesRenderItem = (params, api) => {
  const start = api.coord([api.value(1), api.value(0)]);
  const end = api.coord([api.value(2), api.value(0)]);
  const plot = params.coordSys as unknown as { x: number; width: number };
  const left = Math.max(start[0], plot.x);
  const right = Math.min(end[0], plot.x + plot.width);
  if (right <= left) {
    return null;
  }
  return {
    type: "rect",
    // 相邻活动之间留 2px 空隙，网页或文件变化也能看出分段。
    shape: { x: left, y: start[1] - 6, width: Math.max(2, right - left - 2), height: 12, r: 3 },
    style: { fill: api.visual("color") },
  };
};

export function buildTimeline(
  window: ReviewWindow,
  rises: TemperatureRise[],
  bounds: VisibleRange,
  palette: Palette,
): { option: EChartsCoreOption; height: number; legend: Array<{ name: string; color: string }> } {
  const panels = buildPanels(window, palette);
  const rows = buildAppRows(window.foreground_activity);
  const rowsTop = TOP + panels.length * (CHART_HEIGHT + CHART_GAP);
  const rowsHeight = rows.length * ROW_HEIGHT;
  const hasRows = rows.length > 0;
  const bottom = hasRows ? rowsTop + rowsHeight : rowsTop - CHART_GAP;
  const axisLabel = { color: palette.inkMuted, fontSize: 11 };
  const lastIndex = panels.length - (hasRows ? 0 : 1);

  const xAxis = (index: number) => ({
    type: "time",
    gridIndex: index,
    min: bounds.startMs,
    max: bounds.endMs,
    axisLine: { show: index === lastIndex, lineStyle: { color: palette.axis } },
    axisTick: { show: false },
    splitLine: { show: false },
    axisLabel: { ...axisLabel, show: index === lastIndex, hideOverlap: true, formatter: formatClock },
  });
  const title = (text: string, top: number) => ({
    text,
    left: 0,
    top,
    padding: 0,
    textStyle: { color: palette.ink, fontSize: 13, fontWeight: 600 },
  });

  const lineSeries = panels.flatMap((panel, index) =>
    panel.lines.map((line, lineIndex) => ({
      type: "line",
      name: line.name,
      xAxisIndex: index,
      yAxisIndex: index,
      data: breakAtGaps(line.points),
      connectNulls: false,
      showSymbol: false,
      symbolSize: 8,
      lineStyle: { width: 2, color: line.color, join: "round", cap: "round" },
      itemStyle: { color: line.color, borderColor: palette.surface, borderWidth: 2 },
      emphasis: { disabled: true },
      markArea:
        lineIndex === 0 && rises.length > 0
          ? {
              silent: true,
              itemStyle: { color: palette.rise },
              label: { show: index === 0, color: palette.ink, fontSize: 11, position: "top", distance: 3 },
              data: rises.map((rise) => [
                { name: "▲", xAxis: Date.parse(rise.start_at_utc) },
                { xAxis: Date.parse(rise.end_at_utc) },
              ]),
            }
          : undefined,
    })),
  );
  const activitySeries = hasRows
    ? [
        {
          type: "custom",
          xAxisIndex: panels.length,
          yAxisIndex: panels.length,
          renderItem: drawActivity,
          encode: { x: [1, 2], y: 0 },
          itemStyle: { color: palette.cpu },
          silent: true,
          data: rows.flatMap((row, index) =>
            row.activities.map((activity) => [index, activity.startMs, activity.endMs]),
          ),
        },
        {
          // 不可见的线，让鼠标停在软件区域时也能触发同一个提示框。
          type: "line",
          xAxisIndex: panels.length,
          yAxisIndex: panels.length,
          data: (panels[0]?.lines[0].points ?? []).map(([ms]) => [ms, 0]),
          showSymbol: false,
          silent: true,
          lineStyle: { opacity: 0 },
        },
      ]
    : [];

  const describe = (ms: number) => {
    const values = panels.map((panel) => {
      const items = panel.lines
        .map((line) => {
          const value = valueAt(line.points, ms);
          return value === undefined
            ? ""
            : `<div class="tip-row"><i style="background:${line.color}"></i>${line.name}<b>${formatNumber(value, panel.digits)} ${panel.unit}</b></div>`;
        })
        .join("");
      return items && `<div class="tip-group">${panel.title}</div>${items}`;
    });
    const activity = window.foreground_activity.find(
      (item) => Date.parse(item.start_at_utc) <= ms && ms < Date.parse(item.end_at_utc),
    );
    const app = activity
      ? `<div class="tip-group">正在使用</div><div class="tip-app">${escapeHtml(formatApp(activity.app))}<span>${escapeHtml(activity.title)}</span></div>`
      : "";
    return `<div class="tip"><strong>${formatClock(ms)}</strong>${values.join("")}${app}</div>`;
  };

  const usedColors = new Set(panels.flatMap((panel) => panel.lines.map((line) => line.color)));
  const legend = [
    { name: "CPU", color: palette.cpu },
    { name: "GPU", color: palette.gpu },
    { name: "最快核心", color: palette.peakCore },
  ].filter((item) => usedColors.has(item.color));

  return {
    legend,
    height: bottom + 64,
    option: {
      animation: false,
      textStyle: { fontFamily: 'system-ui, "Segoe UI", "Microsoft YaHei UI", sans-serif' },
      title: [
        ...panels.map((panel, index) => title(`${panel.title}（${panel.unit}）`, index * (CHART_HEIGHT + CHART_GAP))),
        ...(hasRows ? [title("正在使用的软件", rowsTop - TOP)] : []),
      ],
      grid: [
        ...panels.map((_, index) => ({
          left: PLOT_LEFT,
          right: PLOT_RIGHT,
          top: TOP + index * (CHART_HEIGHT + CHART_GAP),
          height: CHART_HEIGHT,
        })),
        ...(hasRows ? [{ left: PLOT_LEFT, right: PLOT_RIGHT, top: rowsTop, height: rowsHeight }] : []),
      ],
      xAxis: Array.from({ length: lastIndex + 1 }, (_, index) => xAxis(index)),
      yAxis: [
        ...panels.map((panel, index) => ({
          type: "value",
          gridIndex: index,
          scale: !panel.fromZero,
          splitNumber: 3,
          axisLabel,
          splitLine: { lineStyle: { color: palette.grid } },
        })),
        ...(hasRows
          ? [
              {
                type: "category",
                gridIndex: panels.length,
                inverse: true,
                data: rows.map((row) => formatApp(row.app)),
                axisLine: { show: false },
                axisTick: { show: false },
                axisLabel: { ...axisLabel, width: PLOT_LEFT - 14, overflow: "truncate", interval: 0 },
              },
            ]
          : []),
      ],
      axisPointer: { link: [{ xAxisIndex: "all" }] },
      tooltip: {
        trigger: "axis",
        confine: true,
        backgroundColor: palette.surface,
        borderColor: palette.axis,
        textStyle: { color: palette.ink, fontSize: 12 },
        axisPointer: { type: "line", lineStyle: { color: palette.inkMuted, width: 1 }, label: { show: false } },
        formatter: (params: { axisValue: number } | Array<{ axisValue: number }>) => {
          const first = Array.isArray(params) ? params[0] : params;
          return first ? describe(Number(first.axisValue)) : "";
        },
      },
      dataZoom: [
        {
          type: "slider",
          xAxisIndex: "all",
          filterMode: "none",
          minValueSpan: 5_000,
          left: PLOT_LEFT,
          right: PLOT_RIGHT,
          top: bottom + 34,
          height: 18,
          showDataShadow: false,
          showDetail: false,
          brushSelect: false,
          borderColor: palette.grid,
          fillerColor: palette.grid,
          handleStyle: { color: palette.surface, borderColor: palette.inkMuted },
          moveHandleSize: 0,
        },
        {
          type: "inside",
          xAxisIndex: "all",
          filterMode: "none",
          minValueSpan: 5_000,
          zoomOnMouseWheel: "ctrl",
          moveOnMouseWheel: false,
          moveOnMouseMove: true,
        },
      ],
      series: [...lineSeries, ...activitySeries],
    },
  };
}
