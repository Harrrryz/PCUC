import type { EChartsCoreOption } from "echarts/core";

import type { AppUsageReport } from "../api";
import { formatApp, formatClock, formatNumber, formatShortDate } from "../format";
import type { VisibleRange } from "./Chart";
import type { Palette } from "./palette";
import { escapeHtml, PLOT_LEFT, PLOT_RIGHT, ZOOM_INSIDE, zoomSlider } from "./timeline";
import { tr } from "../language";

export interface AppLoad {
  app: string;
  averagePercent: number;
  values: Array<number | null>;
}

export interface UsageLayer {
  name: string;
  color: string;
  values: Array<number | null>;
}

const MAX_TIP_APPS = 5;
const LONG_RANGE_MS = 12 * 3_600_000;
/** 每格这么长时，短暂的冲高没有代表性，改看平均占用。 */
const AVERAGE_BUCKET_MS = 30_000;

const sum = (left: Array<number | null>, right: Array<number | null>) =>
  left.map((value, index) => (value === null ? null : value + (right[index] ?? 0)));

const peak = (app: AppLoad) => Math.max(0, ...app.values.map((value) => value ?? 0));

/** 显示名称相同的进程合并成一个软件，按平均占用从高到低。 */
export function mergeApps(report: AppUsageReport): AppLoad[] {
  const merged = new Map<string, AppLoad>();
  for (const { app, average_percent, values } of report.apps) {
    const name = formatApp(app);
    const existing = merged.get(name);
    merged.set(
      name,
      existing
        ? {
            app: name,
            averagePercent: existing.averagePercent + average_percent,
            values: sum(existing.values, values),
          }
        : { app: name, averagePercent: average_percent, values },
    );
  }
  return [...merged.values()].sort((left, right) => right.averagePercent - left.averagePercent);
}

/**
 * 把颜色分给最值得看的软件：时间段短时看冲得多高，长时看平均占用。已有颜色的软件尽量不变，
 * 只有明显不如没分到颜色的软件时才让出来，避免实时刷新时颜色来回换。
 */
export function assignUsageColors(
  slots: Map<string, number>,
  apps: AppLoad[],
  colorCount: number,
  bucketMs: number,
): void {
  const score = bucketMs >= AVERAGE_BUCKET_MS ? (app: AppLoad) => app.averagePercent : peak;
  const scores = new Map(apps.map((app) => [app.app, score(app)]));
  for (const app of [...slots.keys()]) {
    if (!scores.has(app)) {
      slots.delete(app);
    }
  }
  const waiting = [...scores].filter(([app]) => !slots.has(app)).sort((left, right) => right[1] - left[1]);
  for (const [app, value] of waiting) {
    if (slots.size < colorCount) {
      const used = new Set(slots.values());
      slots.set(
        app,
        Array.from({ length: colorCount }, (_, slot) => slot).find((slot) => !used.has(slot))!,
      );
      continue;
    }
    const [lowest, slot] = [...slots].reduce((left, right) =>
      scores.get(left[0])! <= scores.get(right[0])! ? left : right,
    );
    if (scores.get(lowest)! * 2 >= value) {
      return;
    }
    slots.delete(lowest);
    slots.set(app, slot);
  }
}

const OTHERS = tr("Other", "其他");

/** 从下往上堆叠：最下面是没有单独上色的软件合计。 */
export function buildLayers(
  report: AppUsageReport,
  apps: AppLoad[],
  slots: Map<string, number>,
  palette: Palette,
): UsageLayer[] {
  const colored = apps
    .filter((app) => slots.has(app.app))
    .sort((left, right) => slots.get(left.app)! - slots.get(right.app)!);
  const others = apps
    .filter((app) => !slots.has(app.app))
    .reduce((total, app) => sum(total, app.values), report.others);
  return [
    { name: OTHERS, color: palette.otherApp, values: others },
    ...colored.map((app) => ({ name: app.app, color: palette.apps[slots.get(app.app)!].fill, values: app.values })),
  ];
}

/** 图例里隐藏的软件不参与堆叠和合计，纵轴随剩下的软件缩放。 */
export function hideApps(
  apps: AppLoad[],
  layers: UsageLayer[],
  hidden: ReadonlySet<string>,
): { apps: AppLoad[]; layers: UsageLayer[] } {
  const colored = new Set(layers.map((layer) => layer.name));
  return {
    apps: apps.filter((app) => !hidden.has(colored.has(app.app) ? app.app : OTHERS)),
    layers: layers.filter((layer) => !hidden.has(layer.name)),
  };
}

export function buildUsageChart(
  report: AppUsageReport,
  apps: AppLoad[],
  layers: UsageLayer[],
  bounds: VisibleRange,
  palette: Palette,
  /** 单独显示时带时间和滚动条；在时间轴里和上面的图共用。 */
  isStandalone: boolean,
): EChartsCoreOption {
  const axisLabel = { color: palette.inkMuted, fontSize: 11 };
  const formatTime = bounds.endMs - bounds.startMs >= LONG_RANGE_MS ? formatShortDate : formatClock;
  const middleOf = (bucket: number) => report.start_ms + (bucket + 0.5) * report.bucket_ms;

  const describe = (ms: number) => {
    const bucket = Math.floor((ms - report.start_ms) / report.bucket_ms);
    if ((report.others[bucket] ?? null) === null) {
      return "";
    }
    const total = layers.reduce((value, layer) => value + (layer.values[bucket] ?? 0), 0);
    const colors = new Map(layers.map((layer) => [layer.name, layer.color]));
    const rows = apps
      .map((app) => ({ app: app.app, percent: app.values[bucket] ?? 0 }))
      .sort((left, right) => right.percent - left.percent)
      .slice(0, MAX_TIP_APPS)
      .filter(({ percent }) => percent >= 0.05)
      .map(
        ({ app, percent }) =>
          `<div class="tip-row"><i style="background:${colors.get(app) ?? palette.otherApp}"></i>${escapeHtml(app)}<b>${formatNumber(percent, 1)}%</b></div>`,
      )
      .join("");
    return `<div class="tip"><strong>${formatTime(middleOf(bucket))}</strong><div class="tip-group">${tr("Total", "合计")} ${formatNumber(total, 1)}%</div>${rows}</div>`;
  };

  return {
    animation: false,
    textStyle: { fontFamily: '"Segoe UI Variable Text", "Segoe UI", system-ui, "Microsoft YaHei UI", sans-serif' },
    grid: { left: PLOT_LEFT, right: PLOT_RIGHT, top: 8, bottom: isStandalone ? 46 : 6 },
    xAxis: {
      type: "time",
      min: bounds.startMs,
      max: bounds.endMs,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { show: false },
      axisLabel: { ...axisLabel, show: isStandalone, hideOverlap: true, formatter: formatTime },
    },
    yAxis: {
      type: "value",
      min: 0,
      splitNumber: 2,
      axisLabel: { ...axisLabel, formatter: "{value}%" },
      splitLine: { lineStyle: { color: palette.grid } },
    },
    dataZoom: isStandalone ? [zoomSlider(palette), ZOOM_INSIDE] : [ZOOM_INSIDE],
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
    series: layers.map((layer) => ({
      type: "line",
      name: layer.name,
      stack: "usage",
      silent: true,
      symbol: "none",
      data: layer.values.map((value, bucket) => [middleOf(bucket), value]),
      lineStyle: { width: 0 },
      itemStyle: { color: layer.color },
      areaStyle: { color: layer.color, opacity: 1 },
      emphasis: { disabled: true },
    })),
  };
}
