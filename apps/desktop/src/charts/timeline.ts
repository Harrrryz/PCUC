import type { CustomSeriesRenderItem } from "echarts";
import type { EChartsCoreOption } from "echarts/core";

import type { Device, ReviewWindow, TemperatureRise } from "../api";
import { formatApp, formatClock, formatNumber } from "../format";
import type { VisibleRange } from "./Chart";
import {
  breakAtGaps,
  buildPeakCorePoints,
  CPU_TEMPERATURE_KEYS,
  findSeries,
  GPU_TEMPERATURE_KEY,
  toPoints,
  valueAt,
  type Point,
} from "./data";
import type { Palette } from "./palette";
import { tr } from "../language";

export const PLOT_LEFT = 44;
export const PLOT_RIGHT = 8;
const PLOT_TOP = 18;
const STRIP_HEIGHT = 22;
/** 从底部往上排：缩放条、时间刻度、软件条，剩余高度都留给曲线。 */
const SLIDER_BOTTOM = 8;
const STRIP_BOTTOM = 48;
const PLOT_BOTTOM = STRIP_BOTTOM + STRIP_HEIGHT + 12;

export type ChartMetric = "temperature" | "power" | "clock" | "load";

const ZOOM = { xAxisIndex: "all", filterMode: "none", minValueSpan: 5_000 };

/** Ctrl+滚轮缩放，按住拖动；左右滑动由 Chart 处理。 */
export const ZOOM_INSIDE = {
  ...ZOOM,
  type: "inside",
  zoomOnMouseWheel: "ctrl",
  moveOnMouseWheel: false,
  moveOnMouseMove: true,
};

/** 图表下方的滚动条，拖两端缩放，拖中间左右移动。 */
export const zoomSlider = (palette: Palette) => ({
  ...ZOOM,
  type: "slider",
  left: PLOT_LEFT,
  right: PLOT_RIGHT,
  bottom: SLIDER_BOTTOM,
  height: 8,
  showDataShadow: false,
  showDetail: false,
  brushSelect: false,
  borderColor: "transparent",
  backgroundColor: palette.track,
  fillerColor: palette.trackActive,
  borderRadius: 4,
  handleIcon: "circle",
  handleSize: 16,
  handleStyle: { color: palette.raised, borderColor: palette.trackActive, borderWidth: 1 },
  moveHandleSize: 0,
});

interface Line {
  name: string;
  color: string;
  points: Point[];
}

export interface Panel {
  title: string;
  unit: string;
  digits: number;
  fromZero: boolean;
  lines: Line[];
}

export type Panels = Record<ChartMetric, Panel>;

export function buildPanels(window: ReviewWindow, palette: Palette, device: Device = "cpu"): Panels {
  const line = (name: string, color: string, ...keys: string[]): Line => ({
    name,
    color,
    points: toPoints(findSeries(window, ...keys)),
  });
  if (device === "gpu") {
    return {
      temperature: {
        title: tr("GPU temperature", "显卡温度"),
        unit: "°C",
        digits: 1,
        fromZero: false,
        lines: [
          line(tr("Core", "核心"), palette.gpu, GPU_TEMPERATURE_KEY),
          line(tr("Memory", "显存"), palette.peakCore, "raw.temperature.gpu_memory_junction"),
        ],
      },
      power: {
        title: tr("GPU power", "显卡功耗"),
        unit: "W",
        digits: 1,
        fromZero: true,
        lines: [line("GPU", palette.gpu, "gpu.package.power")],
      },
      clock: {
        title: tr("GPU clock", "显卡频率"),
        unit: "MHz",
        digits: 0,
        fromZero: true,
        lines: [line(tr("Core", "核心"), palette.gpu, "gpu.core.clock")],
      },
      load: {
        title: tr("GPU load", "显卡负载"),
        unit: "%",
        digits: 0,
        fromZero: true,
        lines: [
          line(tr("Core", "核心"), palette.gpu, "gpu.load"),
          line(tr("VRAM", "显存"), palette.peakCore, "raw.load.gpu_memory"),
        ],
      },
    };
  }
  return {
    temperature: {
      title: tr("Temperature", "温度"),
      unit: "°C",
      digits: 1,
      fromZero: false,
      lines: [line("CPU", palette.cpu, ...CPU_TEMPERATURE_KEYS), line("GPU", palette.gpu, GPU_TEMPERATURE_KEY)],
    },
    power: {
      title: tr("Power", "功耗"),
      unit: "W",
      digits: 1,
      fromZero: true,
      lines: [
        line("CPU", palette.cpu, "cpu.ppt.power", "cpu.package.power", "raw.power.package"),
        line("GPU", palette.gpu, "gpu.package.power"),
      ],
    },
    clock: {
      title: tr("CPU clock", "CPU 频率"),
      unit: "MHz",
      digits: 0,
      fromZero: true,
      lines: [
        { name: tr("Fastest core", "最快核心"), color: palette.peakCore, points: buildPeakCorePoints(window) },
        line(tr("Average", "平均"), palette.cpu, "cpu.effective_clock"),
      ],
    },
    load: {
      title: tr("Load", "负载"),
      unit: "%",
      digits: 0,
      fromZero: true,
      lines: [line("CPU", palette.cpu, "raw.load.cpu_total"), line("GPU", palette.gpu, "gpu.load")],
    },
  };
}

export const escapeHtml = (text: string) => text.replace(/[&<>"']/g, (character) => `&#${character.charCodeAt(0)};`);

export const DEVICE_NAMES = { cpu: "CPU", gpu: tr("GPU", "显卡") };

/** CPU 按核心数说明，显卡按整张卡的百分比说明。 */
export function describeIncrease(device: TemperatureRise["device"], percent: number): string {
  const cores = formatNumber(percent / 100, 1);
  return device === "cpu"
    ? tr(`+${cores} cores`, `多用了 ${cores} 个核心`)
    : tr(`+${formatNumber(percent)}% usage`, `占用高了 ${formatNumber(percent)}%`);
}

export function describeRiseSize(rise: TemperatureRise): string {
  const seconds = Math.max(1, Math.round((Date.parse(rise.end_at_utc) - Date.parse(rise.start_at_utc)) / 1000));
  const degrees = formatNumber(rise.peak_value - rise.start_value);
  return `${DEVICE_NAMES[rise.device]} ${tr(`rose ${degrees}°C in ${seconds} s`, `${seconds} 秒升了 ${degrees}°C`)}`;
}

export const describeRiseRange = (rise: TemperatureRise) =>
  tr(
    `From ${formatNumber(rise.start_value)}°C to ${formatNumber(rise.peak_value)}°C`,
    `从 ${formatNumber(rise.start_value)}°C 到 ${formatNumber(rise.peak_value)}°C`,
  );

/** 鼠标指到升温标记时，只显示这次升温的情况和最可能的原因。 */
export function describeRise(rise: TemperatureRise): string {
  const causes = rise.usage_increases ?? [];
  const list = causes
    .map(
      (cause) =>
        `<div class="tip-row">${escapeHtml(formatApp(cause.app))}<b>${describeIncrease(rise.device, cause.increase_percent)}</b></div>`,
    )
    .join("");
  return `<div class="tip"><strong>${describeRiseSize(rise)}</strong>
    <div class="tip-group">${formatClock(Date.parse(rise.start_at_utc))} · ${describeRiseRange(rise)}</div>
    <div class="tip-group">${tr("Possible causes", "可能的原因")}</div>${list || tr("No app got noticeably busier", "没有找到占用明显变高的软件")}</div>`;
}

const LABEL_CHARACTER_WIDTH = 7;

function drawActivity(names: string[], textColor: string): CustomSeriesRenderItem {
  return (params, api) => {
    const start = api.coord([api.value(0), 0]);
    const end = api.coord([api.value(1), 0]);
    const plot = params.coordSys as unknown as { x: number; y: number; width: number; height: number };
    const left = Math.max(start[0], plot.x);
    const right = Math.min(end[0], plot.x + plot.width);
    if (right <= left) {
      return null;
    }
    const name = names[params.dataIndex];
    const width = Math.max(2, right - left - 2);
    const hasRoom = width > name.length * LABEL_CHARACTER_WIDTH + 16;
    return {
      type: "rect",
      shape: { x: left, y: plot.y, width, height: plot.height, r: Math.min(6, width / 2) },
      style: { fill: api.visual("color") },
      textContent: {
        type: "text",
        style: { text: hasRoom ? name : "", fill: textColor, fontSize: 11 },
      },
      textConfig: { position: "insideLeft", distance: 8 },
    };
  };
}

export function buildTimeline(
  window: ReviewWindow,
  panels: Panels,
  metric: ChartMetric,
  rises: TemperatureRise[],
  bounds: VisibleRange,
  palette: Palette,
): EChartsCoreOption {
  const panel = panels[metric];
  const lines = panel.lines.filter((line) => line.points.length > 0);
  const activities = window.foreground_activity;
  const axisLabel = { color: palette.inkMuted, fontSize: 11 };
  const timeAxis = (index: number) => ({
    type: "time",
    gridIndex: index,
    min: bounds.startMs,
    max: bounds.endMs,
    axisLine: { show: false },
    axisTick: { show: false },
    splitLine: { show: false },
    axisLabel: { ...axisLabel, show: index === 1, hideOverlap: true, margin: 10, formatter: formatClock },
  });

  // 时间跨度很长时红色区域非常窄，放宽一点才容易指到。
  const riseMarginMs = Math.max(1_000, (bounds.endMs - bounds.startMs) * 0.003);
  const riseAt = (ms: number) =>
    rises.find(
      (rise) => ms >= Date.parse(rise.start_at_utc) - riseMarginMs && ms <= Date.parse(rise.end_at_utc) + riseMarginMs,
    );

  const describe = (ms: number) => {
    const rise = riseAt(ms);
    if (rise) {
      return describeRise(rise);
    }
    const groups = Object.values(panels).map((item) => {
      const values = item.lines
        .map((line) => {
          const value = valueAt(line.points, ms);
          return value === undefined
            ? ""
            : `<div class="tip-row"><i style="background:${line.color}"></i>${line.name}<b>${formatNumber(value, item.digits)} ${item.unit}</b></div>`;
        })
        .join("");
      return values && `<div class="tip-group">${item.title}</div>${values}`;
    });
    const activity = activities.find((item) => Date.parse(item.start_at_utc) <= ms && ms < Date.parse(item.end_at_utc));
    const app = activity
      ? `<div class="tip-app">${escapeHtml(formatApp(activity.app))}<span>${escapeHtml(activity.title)}</span></div>`
      : "";
    return `<div class="tip"><strong>${formatClock(ms)}</strong>${app}${groups.join("")}</div>`;
  };

  return {
    animation: false,
    textStyle: { fontFamily: '"Segoe UI Variable Text", "Segoe UI", system-ui, "Microsoft YaHei UI", sans-serif' },
    grid: [
      { left: PLOT_LEFT, right: PLOT_RIGHT, top: PLOT_TOP, bottom: PLOT_BOTTOM },
      { left: PLOT_LEFT, right: PLOT_RIGHT, bottom: STRIP_BOTTOM, height: STRIP_HEIGHT },
    ],
    xAxis: [timeAxis(0), timeAxis(1)],
    yAxis: [
      {
        type: "value",
        gridIndex: 0,
        scale: !panel.fromZero,
        splitNumber: 4,
        axisLabel,
        splitLine: { lineStyle: { color: palette.grid } },
      },
      { type: "value", gridIndex: 1, min: 0, max: 1, show: false },
      { type: "value", gridIndex: 0, min: 0, max: 1, show: false },
    ],
    axisPointer: { link: [{ xAxisIndex: "all" }] },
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
      formatter: (params: { axisValue: number } | Array<{ axisValue: number }>) => {
        const first = Array.isArray(params) ? params[0] : params;
        return first ? describe(Number(first.axisValue)) : "";
      },
    },
    dataZoom: [zoomSlider(palette), ZOOM_INSIDE],
    series: [
      ...lines.map((line, index) => ({
        type: "line",
        name: line.name,
        data: breakAtGaps(line.points),
        connectNulls: false,
        showSymbol: false,
        symbolSize: 9,
        lineStyle: { width: 2, color: line.color, join: "round", cap: "round" },
        itemStyle: { color: line.color, borderColor: palette.surface, borderWidth: 2 },
        emphasis: { disabled: true },
        areaStyle:
          index === 0
            ? {
                origin: "start",
                color: {
                  type: "linear",
                  x: 0,
                  y: 0,
                  x2: 0,
                  y2: 1,
                  colorStops: [
                    { offset: 0, color: `${line.color}2e` },
                    { offset: 1, color: `${line.color}00` },
                  ],
                },
              }
            : undefined,
        markArea:
          index === 0 && rises.length > 0
            ? {
                silent: true,
                itemStyle: { color: palette.rise },
                data: rises.map((rise) => [
                  { xAxis: Date.parse(rise.start_at_utc) },
                  { xAxis: Date.parse(rise.end_at_utc) },
                ]),
              }
            : undefined,
      })),
      {
        // 曲线上方的三角形，可以单独指到。
        type: "scatter",
        xAxisIndex: 0,
        yAxisIndex: 2,
        clip: false,
        symbol: "triangle",
        symbolSize: 11,
        symbolOffset: [0, -10],
        // 透明描边不可见，但能让鼠标更容易指到。
        itemStyle: { color: palette.ink, borderColor: "transparent", borderWidth: 14 },
        tooltip: {
          trigger: "item",
          formatter: ({ dataIndex }: { dataIndex: number }) => describeRise(rises[dataIndex]),
        },
        data: rises.map((rise) => [(Date.parse(rise.start_at_utc) + Date.parse(rise.end_at_utc)) / 2, 1]),
      },
      {
        type: "custom",
        xAxisIndex: 1,
        yAxisIndex: 1,
        silent: true,
        encode: { x: [0, 1] },
        renderItem: drawActivity(
          activities.map((activity) => formatApp(activity.app)),
          palette.ink,
        ),
        itemStyle: { color: palette.otherApp },
        data: activities.map((activity) => [Date.parse(activity.start_at_utc), Date.parse(activity.end_at_utc)]),
      },
      {
        // 不可见的线，让鼠标停在软件条上时也能触发同一个提示框。
        type: "line",
        xAxisIndex: 1,
        yAxisIndex: 1,
        silent: true,
        symbol: "none",
        lineStyle: { opacity: 0 },
        data: (lines[0]?.points ?? []).map(([ms]) => [ms, 0]),
      },
    ],
  };
}
