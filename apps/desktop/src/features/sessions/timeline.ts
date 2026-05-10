import type {
  EventRecord,
  PersistedTelemetrySample,
  ReviewMarker,
  SessionSummary,
  SessionTimeline,
} from "../../shared/contracts";

export interface DetailTimelineBounds {
  startMs: number;
  endMs: number;
}

export interface EventMarker {
  key: string;
  eventIdentity: string;
  label: string;
  details: string;
  timestampLabel: string;
  timestampUtc: string;
  timestampMs: number;
  eventType: string;
  offsetPercent: number;
}

export interface EventTrackMarker {
  key: string;
  eventIdentity: string;
  label: string;
  eventCount: number;
  timestampLabel: string;
  timestampUtc: string;
  timestampMs: number;
  offsetPercent: number;
  laneIndex: number;
  labelSide: "start" | "end";
}

export interface TimelineTick {
  key: string;
  label: string;
  offsetPercent: number;
}

export interface MetricSeries {
  key: string;
  unit: string;
  points: Array<[string, number]>;
}

export interface MetricSummary {
  key: string;
  unit: string;
  displayLabel: string;
  categoryLabel: string;
  latestValue: number;
  minValue: number;
  maxValue: number;
}

export interface HardwareOverviewItem {
  key: "cpu" | "gpu" | "memory";
  label: string;
  metricCount: number;
  statusLabel: string;
  detailLabel: string;
}

export interface TimelineWindowPreset {
  key: string;
  label: string;
  spanMs?: number;
}

const PREFERRED_METRIC_KEYS = [
  "cpu.package.temp",
  "cpu.ppt.power",
  "cpu.package.power",
  "cpu.effective_clock",
  "gpu.core.temp",
  "gpu.core.clock",
  "gpu.load",
  "gpu.package.power",
  "gpu.board.power",
  "raw.load.cpu_total",
  "raw.load.cpu_core_max",
  "raw.power.package",
  "raw.temperature.core_(tctl_tdie)",
  "raw.load.memory",
  "raw.load.virtual_memory",
  "raw.load.gpu_power",
  "raw.load.gpu_board_power",
  "raw.data.memory_available",
  "raw.data.memory_used",
  "raw.data.virtual_memory_available",
  "raw.data.virtual_memory_used",
];
const MAX_EVENT_TRACK_MARKERS = 18;
const MAX_EVENT_TRACK_LANES = 3;
const MIN_EVENT_TRACK_BUCKET_MS = 5_000;
const UNKNOWN_UNIT_LABEL = "Unknown";
const MAX_FALLBACK_METRIC_SERIES = 4;

export const TIMELINE_WINDOW_PRESETS: TimelineWindowPreset[] = [
  { key: "full", label: "全程" },
  { key: "1m", label: "1 分钟", spanMs: 60_000 },
  { key: "15m", label: "15 分钟", spanMs: 15 * 60_000 },
  { key: "1h", label: "1 小时", spanMs: 60 * 60_000 },
];

export function buildDetailTimelineBounds(
  session: SessionSummary | undefined,
  timeline: SessionTimeline,
): DetailTimelineBounds {
  const telemetry = resolveTimelineTelemetry(timeline);
  const timestamps = [
    session?.started_at_utc,
    session?.ended_at_utc ?? undefined,
    ...timeline.events.map((event) => event.timestamp_utc),
    ...telemetry.map((sample) => sample.timestamp_utc),
  ]
    .filter(Boolean)
    .map((value) => Date.parse(value as string))
    .filter((value) => Number.isFinite(value));

  if (timestamps.length === 0) {
    const now = Date.now();
    return { startMs: now, endMs: now + 1000 };
  }

  const startMs = Math.min(...timestamps);
  const maxTimestamp = Math.max(...timestamps);
  const endMs = maxTimestamp === startMs ? startMs + 1000 : maxTimestamp;

  return { startMs, endMs };
}

export function resolveTimelineTelemetry(timeline: SessionTimeline): PersistedTelemetrySample[] {
  return timeline.telemetry;
}

export function buildEventMarkers(
  events: EventRecord[],
  bounds: DetailTimelineBounds,
): EventMarker[] {
  const durationMs = Math.max(bounds.endMs - bounds.startMs, 1000);

  return events.map((event) => {
    const timestampMs = Date.parse(event.timestamp_utc);
    const offsetPercent = Number.isFinite(timestampMs)
      ? Math.max(0, Math.min(100, ((timestampMs - bounds.startMs) / durationMs) * 100))
      : 0;

    return {
      key: buildEventIdentity(event),
      eventIdentity: buildEventIdentity(event),
      label: resolveEventLabel(event),
      details: event.details,
      timestampLabel: formatLocalDateTime(event.timestamp_utc),
      timestampUtc: event.timestamp_utc,
      timestampMs,
      eventType: event.event_type,
      offsetPercent,
    };
  });
}

export function buildReviewEventMarkers(
  markers: ReviewMarker[],
  bounds: DetailTimelineBounds,
): EventMarker[] {
  return buildEventMarkers(markers.map(asEventRecord), bounds);
}

export function buildEventTrackMarkers(
  events: EventRecord[],
  bounds: DetailTimelineBounds,
): EventTrackMarker[] {
  const durationMs = Math.max(bounds.endMs - bounds.startMs, 1000);
  const normalizedEvents = events
    .map((event) => {
      const timestampMs = Date.parse(event.timestamp_utc);
      if (!Number.isFinite(timestampMs)) {
        return undefined;
      }

      return {
        event,
        timestampMs,
        label: resolveEventLabel(event),
      };
    })
    .filter((event): event is NonNullable<typeof event> => event !== undefined)
    .sort((left, right) => left.timestampMs - right.timestampMs);

  if (normalizedEvents.length === 0) {
    return [];
  }

  const bucketCount = Math.min(
    MAX_EVENT_TRACK_MARKERS,
    Math.max(1, Math.ceil(durationMs / MIN_EVENT_TRACK_BUCKET_MS)),
  );
  const buckets = new Map<
    number,
    {
      representative: (typeof normalizedEvents)[number];
      eventCount: number;
    }
  >();

  for (const entry of normalizedEvents) {
    const bucketIndex =
      bucketCount === 1
        ? 0
        : Math.min(
            bucketCount - 1,
            Math.max(
              0,
              Math.floor(((entry.timestampMs - bounds.startMs) / durationMs) * bucketCount),
            ),
          );
    const existing = buckets.get(bucketIndex);

    if (!existing) {
      buckets.set(bucketIndex, {
        representative: entry,
        eventCount: 1,
      });
      continue;
    }

    existing.eventCount += 1;
  }

  return Array.from(buckets.values()).map((bucket, index) => {
    const offsetPercent = Math.max(
      0,
      Math.min(100, ((bucket.representative.timestampMs - bounds.startMs) / durationMs) * 100),
    );

    return {
      key: `${buildEventIdentity(bucket.representative.event)}-${index}`,
      eventIdentity: buildEventIdentity(bucket.representative.event),
      label:
        bucket.eventCount > 1
          ? `${bucket.representative.label} +${bucket.eventCount - 1}`
          : bucket.representative.label,
      eventCount: bucket.eventCount,
      timestampLabel: formatLocalDateTime(bucket.representative.event.timestamp_utc),
      timestampUtc: bucket.representative.event.timestamp_utc,
      timestampMs: bucket.representative.timestampMs,
      offsetPercent,
      laneIndex: index % MAX_EVENT_TRACK_LANES,
      labelSide: offsetPercent >= 82 ? "end" : "start",
    };
  });
}

export function buildReviewEventTrackMarkers(
  markers: ReviewMarker[],
  bounds: DetailTimelineBounds,
): EventTrackMarker[] {
  return buildEventTrackMarkers(markers.map(asEventRecord), bounds);
}

export function buildTimelineTicks(
  bounds: DetailTimelineBounds,
  tickCount = 5,
  timeZone?: string,
): TimelineTick[] {
  const durationMs = Math.max(bounds.endMs - bounds.startMs, 1000);
  const normalizedTickCount = Math.max(2, tickCount);

  return Array.from({ length: normalizedTickCount }, (_, index) => {
    const ratio = normalizedTickCount === 1 ? 0 : index / (normalizedTickCount - 1);
    const timestampMs = bounds.startMs + durationMs * ratio;

    return {
      key: `${bounds.startMs}-${bounds.endMs}-${index}`,
      label: formatLocalClock(timestampMs, timeZone),
      offsetPercent: ratio * 100,
    };
  });
}

export function buildVisibleTimelineBounds(
  bounds: DetailTimelineBounds,
  windowSpanMs?: number,
  windowStartRatio = 0,
): DetailTimelineBounds {
  const durationMs = Math.max(bounds.endMs - bounds.startMs, 1000);
  if (windowSpanMs === undefined || windowSpanMs >= durationMs) {
    return bounds;
  }

  const clampedRatio = Math.max(0, Math.min(1, windowStartRatio));
  const maxOffsetMs = durationMs - windowSpanMs;
  const startMs = bounds.startMs + maxOffsetMs * clampedRatio;

  return {
    startMs,
    endMs: startMs + windowSpanMs,
  };
}

export function buildFocusedTimelineBounds(
  bounds: DetailTimelineBounds,
  windowSpanMs: number,
  focusTimestampMs: number,
): DetailTimelineBounds {
  const durationMs = Math.max(bounds.endMs - bounds.startMs, 1000);
  if (windowSpanMs >= durationMs) {
    return bounds;
  }

  const rawWindowIndex = Math.floor((focusTimestampMs - bounds.startMs) / windowSpanMs);
  const clampedWindowIndex = Math.max(
    0,
    Math.min(rawWindowIndex, Math.floor((durationMs - windowSpanMs) / windowSpanMs)),
  );
  const startMs = bounds.startMs + clampedWindowIndex * windowSpanMs;

  return {
    startMs,
    endMs: startMs + windowSpanMs,
  };
}

export function buildWindowStartPercent(
  bounds: DetailTimelineBounds,
  windowSpanMs: number,
  visibleStartMs: number,
): number {
  const durationMs = Math.max(bounds.endMs - bounds.startMs, 1000);
  const movableRangeMs = durationMs - windowSpanMs;
  if (movableRangeMs <= 0) {
    return 0;
  }

  const clampedStartMs = Math.max(bounds.startMs, Math.min(bounds.endMs - windowSpanMs, visibleStartMs));
  return Math.round(((clampedStartMs - bounds.startMs) / movableRangeMs) * 100);
}

export function selectMetricSeries(samples: PersistedTelemetrySample[]): MetricSeries[] {
  const grouped = new Map<string, MetricSeries>();

  for (const sample of samples) {
    const existing = grouped.get(sample.key);
    const point: [string, number] = [sample.timestamp_utc, sample.value];

    if (existing) {
      existing.points.push(point);
      continue;
    }

    grouped.set(sample.key, {
      key: sample.key,
      unit: normalizeMetricUnit(sample.key, sample.unit),
      points: [point],
    });
  }

  const ordered = Array.from(grouped.values()).sort((left, right) => {
    const leftRank = metricPriority(left.key);
    const rightRank = metricPriority(right.key);

    if (leftRank !== rightRank) {
      return leftRank - rightRank;
    }

    return left.key.localeCompare(right.key);
  });

  const prioritized = ordered.filter((series) => metricPriority(series.key) !== Number.MAX_SAFE_INTEGER);
  if (prioritized.length > 0) {
    return prioritized;
  }

  return ordered.slice(0, MAX_FALLBACK_METRIC_SERIES);
}

export function buildMetricSummaries(seriesCollection: MetricSeries[]): MetricSummary[] {
  return seriesCollection
    .map((series) => {
      if (series.points.length === 0) {
        return undefined;
      }

      const values = series.points.map(([, value]) => value);
      const descriptor = describeMetric(series.key);

      return {
        key: series.key,
        unit: normalizeMetricUnit(series.key, series.unit),
        displayLabel: descriptor.displayLabel,
        categoryLabel: descriptor.categoryLabel,
        latestValue: values[values.length - 1],
        minValue: Math.min(...values),
        maxValue: Math.max(...values),
      };
    })
    .filter((summary): summary is MetricSummary => summary !== undefined);
}

export function buildHardwareOverview(seriesCollection: MetricSeries[]): HardwareOverviewItem[] {
  const categories: Array<Pick<HardwareOverviewItem, "key" | "label">> = [
    { key: "cpu", label: "CPU" },
    { key: "gpu", label: "GPU" },
    { key: "memory", label: "内存" },
  ];

  return categories.map((category) => {
    const matched = seriesCollection.filter(
      (series) => inferHardwareOverviewCategory(series.key) === category.key,
    );
    const statusLabel = matched.length > 0 ? `${matched.length} 项指标` : "暂无样本";
    const detailLabel =
      matched.length > 0
        ? matched
            .slice(0, 2)
            .map((series) => describeMetric(series.key).displayLabel)
            .join(" / ")
        : "当前 timeline 未包含相关指标";

    return {
      key: category.key,
      label: category.label,
      metricCount: matched.length,
      statusLabel,
      detailLabel,
    };
  });
}

export function buildEventIdentity(event: Pick<EventRecord, "timestamp_utc" | "process_name" | "pid">): string {
  return `${event.timestamp_utc}-${event.process_name}-${event.pid}`;
}

function asEventRecord(marker: ReviewMarker): EventRecord {
  return {
    timestamp_utc: marker.timestampUtc,
    event_type: marker.kind === "focus" ? "ForegroundWindowChanged" : marker.kind === "stop" ? "ProcessExited" : "ProcessStarted",
    process_name: marker.processName,
    pid: marker.pid ?? 0,
    details: marker.kind === "focus" && marker.details.trim() === "" ? marker.label : marker.details,
  };
}

function metricPriority(metricKey: string): number {
  const index = PREFERRED_METRIC_KEYS.indexOf(metricKey);
  return index === -1 ? Number.MAX_SAFE_INTEGER : index;
}

function resolveEventLabel(event: EventRecord): string {
  return event.event_type === "ForegroundWindowChanged" && event.details.trim() !== ""
    ? event.details
    : event.process_name;
}

function describeMetric(metricKey: string): { displayLabel: string; categoryLabel: string } {
  const known = KNOWN_METRIC_DESCRIPTORS[metricKey];
  if (known) {
    return known;
  }

  return {
    displayLabel: humanizeMetricKey(metricKey),
    categoryLabel: inferMetricCategory(metricKey),
  };
}

export function formatLocalDateTime(value: string | number | Date, timeZone?: string): string {
  const date = asDate(value);
  if (date === undefined) {
    return typeof value === "string" ? value : "";
  }

  const parts = collectDateParts(date, timeZone);
  const zone = parts.timeZoneName ? ` ${parts.timeZoneName}` : "";
  return `${parts.year}-${parts.month}-${parts.day} ${parts.hour}:${parts.minute}:${parts.second}${zone}`;
}

export function formatLocalClock(value: string | number | Date, timeZone?: string): string {
  const date = asDate(value);
  if (date === undefined) {
    return "";
  }

  const parts = collectDateParts(date, timeZone);
  const zone = parts.timeZoneName ? ` ${parts.timeZoneName}` : "";
  return `${parts.hour}:${parts.minute}:${parts.second}${zone}`;
}

function asDate(value: string | number | Date): Date | undefined {
  const date = value instanceof Date ? value : new Date(value);
  if (Number.isNaN(date.getTime())) {
    return undefined;
  }

  return date;
}

function collectDateParts(date: Date, timeZone?: string): Record<string, string> {
  const formatter = new Intl.DateTimeFormat("en-US", {
    timeZone,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
    timeZoneName: "short",
  });

  return formatter.formatToParts(date).reduce<Record<string, string>>((result, part) => {
    if (part.type !== "literal") {
      result[part.type] = part.value;
    }
    return result;
  }, {});
}

function humanizeMetricKey(metricKey: string): string {
  const segments = metricKey.split(".");
  const leaf = segments[segments.length - 1] ?? metricKey;
  return leaf
    .split("_")
    .map((part: string) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(" ");
}

function inferMetricCategory(metricKey: string): string {
  if (metricKey.includes("load")) {
    return "负载";
  }

  if (metricKey.includes("temp")) {
    return "温度";
  }

  if (metricKey.includes("power")) {
    return "功耗";
  }

  if (metricKey.includes("clock")) {
    return "频率";
  }

  if (metricKey.includes("memory")) {
    return "内存";
  }

  if (metricKey.includes("voltage")) {
    return "电压";
  }

  return "其他";
}

function inferHardwareOverviewCategory(metricKey: string): HardwareOverviewItem["key"] | "other" {
  if (
    metricKey.startsWith("raw.data.memory_") ||
    metricKey.startsWith("raw.data.virtual_memory_") ||
    metricKey === "raw.load.memory" ||
    metricKey === "raw.load.virtual_memory"
  ) {
    return "memory";
  }

  if (
    metricKey.startsWith("gpu.") ||
    metricKey.startsWith("raw.load.gpu_")
  ) {
    return "gpu";
  }

  if (
    metricKey.startsWith("cpu.") ||
    metricKey.startsWith("raw.load.cpu") ||
    metricKey === "raw.power.package" ||
    metricKey === "raw.temperature.core_(tctl_tdie)"
  ) {
    return "cpu";
  }

  return "other";
}

export function formatMetricValue(value: number, unit: string): string {
  const normalizedUnit = unit.trim() === "" ? UNKNOWN_UNIT_LABEL : unit;
  const roundedValue = Number.isInteger(value) ? value.toString() : value.toFixed(1);
  return `${roundedValue} ${normalizedUnit}`;
}

function normalizeMetricUnit(metricKey: string, unit: string): string {
  const trimmedUnit = unit.trim();
  if (trimmedUnit !== "" && trimmedUnit !== UNKNOWN_UNIT_LABEL) {
    return trimmedUnit;
  }

  if (metricKey.startsWith("raw.data.memory_") || metricKey.startsWith("raw.data.virtual_memory_")) {
    return "GiB";
  }

  if (metricKey.startsWith("raw.load.") || metricKey === "gpu.load") {
    return "%";
  }

  if (metricKey.startsWith("raw.power.")) {
    return "W";
  }

  if (metricKey.startsWith("raw.temperature.") || metricKey === "gpu.core.temp") {
    return "C";
  }

  if (metricKey === "gpu.core.clock") {
    return "MHz";
  }

  return trimmedUnit === "" ? UNKNOWN_UNIT_LABEL : trimmedUnit;
}

const KNOWN_METRIC_DESCRIPTORS: Record<string, { displayLabel: string; categoryLabel: string }> = {
  "cpu.package.temp": { displayLabel: "CPU 温度", categoryLabel: "温度" },
  "cpu.ppt.power": { displayLabel: "CPU 功耗", categoryLabel: "功耗" },
  "cpu.package.power": { displayLabel: "CPU 功耗", categoryLabel: "功耗" },
  "gpu.package.power": { displayLabel: "GPU 功耗", categoryLabel: "功耗" },
  "gpu.board.power": { displayLabel: "GPU 功耗", categoryLabel: "功耗" },
  "cpu.effective_clock": { displayLabel: "CPU 频率", categoryLabel: "频率" },
  "gpu.core.temp": { displayLabel: "GPU 温度", categoryLabel: "温度" },
  "gpu.core.clock": { displayLabel: "GPU 频率", categoryLabel: "频率" },
  "gpu.load": { displayLabel: "GPU 负载", categoryLabel: "负载" },
  "raw.load.cpu_total": { displayLabel: "CPU 总负载", categoryLabel: "负载" },
  "raw.load.cpu_core_max": { displayLabel: "CPU 单核峰值负载", categoryLabel: "负载" },
  "raw.power.package": { displayLabel: "CPU 功耗", categoryLabel: "功耗" },
  "raw.temperature.core_(tctl_tdie)": { displayLabel: "CPU 温度", categoryLabel: "温度" },
  "raw.load.memory": { displayLabel: "内存负载", categoryLabel: "负载" },
  "raw.load.virtual_memory": { displayLabel: "虚拟内存负载", categoryLabel: "负载" },
  "raw.load.gpu_power": { displayLabel: "GPU 负载功耗", categoryLabel: "负载" },
  "raw.load.gpu_board_power": { displayLabel: "GPU 板卡功耗负载", categoryLabel: "负载" },
  "raw.data.memory_available": { displayLabel: "可用内存", categoryLabel: "内存" },
  "raw.data.memory_used": { displayLabel: "已用内存", categoryLabel: "内存" },
  "raw.data.virtual_memory_available": { displayLabel: "可用虚拟内存", categoryLabel: "内存" },
  "raw.data.virtual_memory_used": { displayLabel: "已用虚拟内存", categoryLabel: "内存" },
};
