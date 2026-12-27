import type { ForegroundActivity, MetricSeries, ReviewWindow } from "../api";

export type Point = [number, number];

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

export interface CoreGrid {
  startMs: number;
  binMs: number;
  cores: Array<{ index: number; values: Array<number | null> }>;
  min: number;
  max: number;
}

const MAX_BINS = 240;
/** 采样时间略有抖动时会出现个别空格，用前一格补上；更长的空白表示没有数据。 */
const MAX_FILLED_BINS = 2;

/** 把每个核心的曲线按时间等分，每格取最高值。 */
export function buildCoreGrid(
  window: ReviewWindow,
  metric: CoreMetric,
  startMs: number,
  endMs: number,
): CoreGrid {
  const series = window.metric_series
    .map((item) => ({ match: /^cpu\.core\.(\d+)\.(.+)$/.exec(item.key), item }))
    .filter(({ match }) => match?.[2] === metric)
    .map(({ match, item }) => ({
      index: Number(match![1]),
      points: toPoints(item).filter(([ms]) => ms >= startMs && ms <= endMs),
    }))
    .sort((left, right) => left.index - right.index);
  const longest = Math.max(1, ...series.map(({ points }) => points.length));
  const binCount = Math.min(MAX_BINS, longest);
  const binMs = Math.max(1, (endMs - startMs) / binCount);

  let min = Infinity;
  let max = -Infinity;
  const cores = series.map(({ index, points }) => {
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
    return { index, values };
  });
  return { startMs, binMs, cores, min: Number.isFinite(min) ? min : 0, max: Number.isFinite(max) ? max : 0 };
}

/** 每个时刻有效频率最高的核心。 */
export function buildPeakCorePoints(window: ReviewWindow): Point[] {
  const startMs = Date.parse(window.bounds.start_at_utc);
  const endMs = Date.parse(window.bounds.end_at_utc);
  const grid = buildCoreGrid(window, "effective_clock", startMs, endMs);
  const binCount = grid.cores[0]?.values.length ?? 0;
  return Array.from({ length: binCount }, (_, bin): Point | null => {
    const values = grid.cores.map((core) => core.values[bin]).filter((value) => value !== null);
    return values.length > 0 ? [startMs + (bin + 0.5) * grid.binMs, Math.max(...values)] : null;
  }).filter((point) => point !== null);
}

export interface AppRow {
  app: string;
  activities: Array<ForegroundActivity & { startMs: number; endMs: number }>;
}

const MAX_APP_ROWS = 8;
export const OTHER_APPS = "其他";

/** 每个软件一行，按首次出现排序；使用时间最短的几个合并为“其他”。 */
export function buildAppRows(activities: ForegroundActivity[]): AppRow[] {
  const rows = new Map<string, AppRow>();
  for (const activity of activities) {
    const row = rows.get(activity.app) ?? { app: activity.app, activities: [] };
    row.activities.push({
      ...activity,
      startMs: Date.parse(activity.start_at_utc),
      endMs: Date.parse(activity.end_at_utc),
    });
    rows.set(activity.app, row);
  }
  const all = [...rows.values()];
  if (all.length <= MAX_APP_ROWS) {
    return all;
  }

  const duration = (row: AppRow) => row.activities.reduce((sum, item) => sum + item.endMs - item.startMs, 0);
  const kept = new Set([...all].sort((left, right) => duration(right) - duration(left)).slice(0, MAX_APP_ROWS - 1));
  const others = all.filter((row) => !kept.has(row)).flatMap((row) => row.activities);
  return [
    ...all.filter((row) => kept.has(row)),
    { app: OTHER_APPS, activities: others.sort((left, right) => left.startMs - right.startMs) },
  ];
}
