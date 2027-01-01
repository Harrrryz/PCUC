import type { ForegroundActivity, MetricSeries, ReviewWindow } from "../api";
import { formatApp } from "../format";
import { tr } from "../language";

export type Point = [number, number];

export const GPU_TEMPERATURE_KEY = "gpu.core.temp";
export const CPU_TEMPERATURE_KEYS = ["cpu.package.temp", "raw.temperature.core_(tctl_tdie)"];

export function toPoints(series: MetricSeries | undefined): Point[] {
  return series?.points.map((point) => [Date.parse(point.timestamp_utc), point.value]) ?? [];
}

const MIN_GAP_MS = 10_000;

/** 暂停或关机期间没有数据，插入空点让曲线断开，而不是连成一条直线。 */
export function breakAtGaps(points: Point[]): Array<[number, number | null]> {
  if (points.length < 2) {
    return points;
  }
  // 用中位数作为正常间隔，不受空档本身影响。
  const intervals = points.slice(1).map((point, index) => point[0] - points[index][0]).sort((a, b) => a - b);
  const gapMs = Math.max(MIN_GAP_MS, intervals[intervals.length >> 1] * 5);
  return points.flatMap((point, index): Array<[number, number | null]> =>
    index > 0 && point[0] - points[index - 1][0] > gapMs ? [[points[index - 1][0] + 1, null], point] : [point],
  );
}

export function findSeries(window: ReviewWindow, ...keys: string[]): MetricSeries | undefined {
  for (const key of keys) {
    const series = window.metric_series.find((item) => item.key === key);
    if (series) {
      return series;
    }
  }
  return undefined;
}

/** 返回不晚于指定时刻的最近一个值。 */
export function valueAt(points: Point[], ms: number): number | undefined {
  let low = 0;
  let high = points.length - 1;
  let found: number | undefined;
  while (low <= high) {
    const middle = (low + high) >> 1;
    if (points[middle][0] <= ms) {
      found = points[middle][1];
      low = middle + 1;
    } else {
      high = middle - 1;
    }
  }
  return found;
}

export type CoreMetric = "effective_clock" | "temp" | "power" | "c0_residency";

export interface Grid<Row> {
  startMs: number;
  binMs: number;
  rows: Array<Row & { values: Array<number | null> }>;
  min: number;
  max: number;
}

export type CoreGrid = Grid<{ index: number }>;
export type GpuGrid = Grid<{ label: string }>;

const MAX_BINS = 240;
/** 采样时间略有抖动时会出现个别空格，用前一格补上；更长的空白表示没有数据。 */
const MAX_FILLED_BINS = 2;

export function buildCoreGrid(
  window: ReviewWindow,
  metric: CoreMetric,
  rangeStartMs: number,
  endMs: number,
): CoreGrid {
  const series = window.metric_series
    .map((item) => ({ match: /^cpu\.core\.(\d+)\.(.+)$/.exec(item.key), item }))
    .filter(({ match }) => match?.[2] === metric)
    .map(({ match, item }) => ({ index: Number(match![1]), points: toPoints(item) }))
    .sort((left, right) => left.index - right.index);
  return buildGrid(series, rangeStartMs, endMs);
}

/** 显卡没有可以分开看的核心，改为每行一个部分，都是占用百分比；读不到的不显示。 */
const GPU_PARTS: Array<[string, string]> = [
  [tr("Core", "核心"), "gpu.load"],
  [tr("Mem bus", "显存读写"), "raw.load.gpu_memory_controller"],
  [tr("VRAM", "显存占用"), "raw.load.gpu_memory"],
  [tr("Video", "视频"), "raw.load.gpu_video_engine"],
  [tr("Fan 1", "风扇 1"), "raw.control.gpu_fan_1"],
  [tr("Fan 2", "风扇 2"), "raw.control.gpu_fan_2"],
];

export const GPU_PART_KEYS = GPU_PARTS.map(([, key]) => key);

export function buildGpuGrid(window: ReviewWindow, startMs: number, endMs: number): GpuGrid {
  const rows = GPU_PARTS.map(([label, key]) => ({ label, points: toPoints(findSeries(window, key)) }));
  const known = rows.filter((row) => row.points.length > 0);
  return { ...buildGrid(known, startMs, endMs), min: 0, max: 100 };
}

/** 把每行的曲线按时间等分，每格取最高值。格子对齐到固定时刻，实时刷新时已有的格子不会变。 */
function buildGrid<Row extends { points: Point[] }>(
  allRows: Row[],
  rangeStartMs: number,
  endMs: number,
): Grid<Omit<Row, "points">> {
  const series = allRows.map((row) => ({
    ...row,
    points: row.points.filter(([ms]) => ms >= rangeStartMs && ms <= endMs),
  }));
  const longest = Math.max(1, ...series.map(({ points }) => points.length));
  const binMs = Math.max(1, (endMs - rangeStartMs) / Math.min(MAX_BINS, longest));
  const startMs = Math.floor(rangeStartMs / binMs) * binMs;
  const binCount = Math.max(1, Math.ceil((endMs - startMs) / binMs));

  let min = Infinity;
  let max = -Infinity;
  const rows = series.map(({ points, ...row }) => {
    const values = new Array<number | null>(binCount).fill(null);
    for (const [ms, value] of points) {
      const bin = Math.min(binCount - 1, Math.floor((ms - startMs) / binMs));
      values[bin] = Math.max(values[bin] ?? -Infinity, value);
      min = Math.min(min, value);
      max = Math.max(max, value);
    }
    let lastFilled = -Infinity;
    values.forEach((value, bin) => {
      if (value !== null) {
        lastFilled = bin;
      } else if (bin - lastFilled <= MAX_FILLED_BINS) {
        values[bin] = values[lastFilled];
      }
    });
    return { ...row, values };
  });
  return { startMs, binMs, rows, min: Number.isFinite(min) ? min : 0, max: Number.isFinite(max) ? max : 0 };
}

/** 每个时刻有效频率最高的核心。 */
export function buildPeakCorePoints(window: ReviewWindow): Point[] {
  const startMs = Date.parse(window.bounds.start_at_utc);
  const endMs = Date.parse(window.bounds.end_at_utc);
  const grid = buildCoreGrid(window, "effective_clock", startMs, endMs);
  const binCount = grid.rows[0]?.values.length ?? 0;
  return Array.from({ length: binCount }, (_, bin): Point | null => {
    const values = grid.rows.map((core) => core.values[bin]).filter((value) => value !== null);
    return values.length > 0 ? [grid.startMs + (bin + 0.5) * grid.binMs, Math.max(...values)] : null;
  }).filter((point) => point !== null);
}

export interface AppUsage {
  app: string;
  durationMs: number;
}

/** 时间段内每个软件的使用时长，从长到短；同一软件的不同进程按显示名称合并。 */
export function summarizeApps(activities: ForegroundActivity[], startMs: number, endMs: number): AppUsage[] {
  const durations = new Map<string, number>();
  for (const activity of activities) {
    const start = Math.max(startMs, Date.parse(activity.start_at_utc));
    const end = Math.min(endMs, Date.parse(activity.end_at_utc));
    if (end > start) {
      const app = formatApp(activity.app);
      durations.set(app, (durations.get(app) ?? 0) + end - start);
    }
  }
  return [...durations]
    .map(([app, durationMs]) => ({ app, durationMs }))
    .sort((left, right) => right.durationMs - left.durationMs);
}
