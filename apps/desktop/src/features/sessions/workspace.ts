import type {
  AppLane,
  AppLaneCollection,
  AppLaneSegment,
  EventRecord,
  RankingEntry,
  RankingGroup,
  RankingPanel,
  ReviewAnomalySpan,
  ReviewMarker,
  ReviewMetricSeries,
  ReviewMetricSummary,
  ReviewOverview,
  ReviewWorkspaceData,
  SessionSummary,
  SessionTimeline,
} from "../../shared/contracts";
import {
  buildDetailTimelineBounds,
  buildEventIdentity,
  buildMetricSummaries,
  resolveTimelineTelemetry,
  selectMetricSeries,
  type DetailTimelineBounds,
} from "./timeline";

const MINIMAP_PREFERRED_KEYS = [
  "cpu.package.temp",
  "raw.temperature.core_(tctl_tdie)",
  "gpu.core.temp",
  "gpu.package.power",
  "raw.power.package",
];

export function buildReviewWorkspaceData({
  session,
  timeline,
  visibleBounds,
}: {
  session: SessionSummary | undefined;
  timeline: SessionTimeline;
  visibleBounds: DetailTimelineBounds;
}): ReviewWorkspaceData {
  const sessionBounds = buildDetailTimelineBounds(session, timeline);
  const allMetricSeries = selectMetricSeries(resolveTimelineTelemetry(timeline));
  const allMetricSummaries = buildMetricSummaries(allMetricSeries);
  const visibleMetricSeries = filterMetricSeries(allMetricSeries, visibleBounds);
  const visibleMetricSummaries = buildMetricSummaries(visibleMetricSeries);
  const markers = buildVisibleMarkers(timeline.events, visibleBounds);
  const anomalySpans = buildAnomalySpans(visibleMetricSeries, visibleMetricSummaries);
  const appLanes = buildAppLaneCollection(timeline.session_id, timeline.events, sessionBounds);

  return {
    overview: buildReviewOverview(session, timeline, sessionBounds, allMetricSeries, allMetricSummaries),
    window: {
      sessionId: timeline.session_id,
      bounds: visibleBounds,
      metricSeries: visibleMetricSeries,
      metricSummaries: visibleMetricSummaries,
      markers,
      anomalySpans,
    },
    appLanes,
    rankings: buildRankingPanel(timeline.session_id, visibleBounds, markers, anomalySpans),
  };
}

function buildReviewOverview(
  session: SessionSummary | undefined,
  timeline: SessionTimeline,
  sessionBounds: DetailTimelineBounds,
  metricSeries: ReviewMetricSeries[],
  metricSummaries: ReviewMetricSummary[],
): ReviewOverview {
  return {
    sessionId: timeline.session_id,
    probeStatus: timeline.probe_status,
    endReason: timeline.end_reason,
    startedAtUtc: session?.started_at_utc ?? null,
    endedAtUtc: session?.ended_at_utc ?? null,
    bounds: sessionBounds,
    minimapMetric: pickMinimapMetric(metricSeries),
    metricSummaries,
  };
}

function pickMinimapMetric(metricSeries: ReviewMetricSeries[]): ReviewMetricSeries | null {
  for (const key of MINIMAP_PREFERRED_KEYS) {
    const matched = metricSeries.find((series) => series.key === key);
    if (matched) {
      return matched;
    }
  }

  return metricSeries[0] ?? null;
}

function filterMetricSeries(
  metricSeries: ReviewMetricSeries[],
  visibleBounds: DetailTimelineBounds,
): ReviewMetricSeries[] {
  return metricSeries
    .map((series) => ({
      ...series,
      points: series.points.filter(([timestampUtc]) => {
        const timestampMs = Date.parse(timestampUtc);
        return (
          Number.isFinite(timestampMs) &&
          timestampMs >= visibleBounds.startMs &&
          timestampMs <= visibleBounds.endMs
        );
      }),
    }))
    .filter((series) => series.points.length > 0);
}

function buildVisibleMarkers(
  events: EventRecord[],
  visibleBounds: DetailTimelineBounds,
): ReviewMarker[] {
  return events
    .filter((event) => {
      const timestampMs = Date.parse(event.timestamp_utc);
      return (
        Number.isFinite(timestampMs) &&
        timestampMs >= visibleBounds.startMs &&
        timestampMs <= visibleBounds.endMs
      );
    })
    .map((event) => {
      const timestampMs = Date.parse(event.timestamp_utc);
      const kind = resolveMarkerKind(event);
      const label = resolveMarkerLabel(event, kind);

      return {
        id: buildEventIdentity(event),
        kind,
        label,
        details: event.details,
        processName: kind === "focus" ? label : event.process_name,
        pid: event.pid > 0 ? event.pid : null,
        timestampUtc: event.timestamp_utc,
        timestampMs,
        severity: kind === "stop" ? "warning" : "info",
      };
    });
}

function resolveMarkerKind(event: EventRecord): ReviewMarker["kind"] {
  if (event.event_type === "ProcessStarted") {
    return "start";
  }

  if (event.event_type === "ProcessExited") {
    return "stop";
  }

  if (event.event_type === "ForegroundWindowChanged") {
    return "focus";
  }

  return "anomaly";
}

function resolveMarkerLabel(event: EventRecord, kind: ReviewMarker["kind"]): string {
  if (kind === "focus") {
    return event.details.trim() !== "" ? event.details : event.process_name;
  }

  if (kind === "start") {
    return `${event.process_name} 启动`;
  }

  if (kind === "stop") {
    return `${event.process_name} 退出`;
  }

  return event.process_name;
}

function buildAppLaneCollection(
  sessionId: string,
  events: EventRecord[],
  sessionBounds: DetailTimelineBounds,
): AppLaneCollection {
  const lanes = new Map<string, AppLane>();
  const openProcesses = new Map<string, EventRecord>();
  const focusEvents = events
    .filter((event) => event.event_type === "ForegroundWindowChanged")
    .sort((left, right) => Date.parse(left.timestamp_utc) - Date.parse(right.timestamp_utc));

  for (const event of events) {
    if (event.event_type === "ForegroundWindowChanged") {
      continue;
    }

    const key = `${event.process_name}:${event.pid}`;
    if (event.event_type === "ProcessStarted") {
      openProcesses.set(key, event);
      continue;
    }

    if (event.event_type === "ProcessExited") {
      const started = openProcesses.get(key);
      const startAtUtc = started?.timestamp_utc ?? event.timestamp_utc;
      appendLaneSegment(lanes, {
        laneId: `process:${key}`,
        label: event.process_name,
        kind: "process",
        segment: buildSegment(startAtUtc, event.timestamp_utc, "background"),
      });
      openProcesses.delete(key);
    }
  }

  for (const [key, started] of openProcesses.entries()) {
    appendLaneSegment(lanes, {
      laneId: `process:${key}`,
      label: started.process_name,
      kind: "process",
      segment: buildSegment(started.timestamp_utc, new Date(sessionBounds.endMs).toISOString(), "background"),
    });
  }

  focusEvents.forEach((event, index) => {
    const nextFocus = focusEvents[index + 1];
    const label = event.details.trim() !== "" ? event.details : event.process_name;
    const endAtUtc = nextFocus?.timestamp_utc ?? new Date(sessionBounds.endMs).toISOString();

    appendLaneSegment(lanes, {
      laneId: `focus:${label}`,
      label,
      kind: "focus",
      segment: buildSegment(event.timestamp_utc, endAtUtc, "in_focus"),
    });
  });

  return {
    sessionId,
    bounds: sessionBounds,
    lanes: Array.from(lanes.values()).sort(compareLanes),
  };
}

function appendLaneSegment(
  lanes: Map<string, AppLane>,
  input: {
    laneId: string;
    label: string;
    kind: "process" | "focus";
    segment: AppLaneSegment;
  },
) {
  const existing = lanes.get(input.laneId);
  if (existing) {
    existing.segments.push(input.segment);
    return;
  }

  lanes.set(input.laneId, {
    id: input.laneId,
    label: input.label,
    kind: input.kind,
    segments: [input.segment],
  });
}

function buildSegment(
  startAtUtc: string,
  endAtUtc: string,
  state: AppLaneSegment["state"],
): AppLaneSegment {
  return {
    id: `${startAtUtc}-${endAtUtc}-${state}`,
    startAtUtc,
    endAtUtc,
    startMs: Date.parse(startAtUtc),
    endMs: Date.parse(endAtUtc),
    state,
  };
}

function compareLanes(left: AppLane, right: AppLane): number {
  const leftStart = left.segments[0]?.startMs ?? Number.MAX_SAFE_INTEGER;
  const rightStart = right.segments[0]?.startMs ?? Number.MAX_SAFE_INTEGER;

  if (leftStart !== rightStart) {
    return leftStart - rightStart;
  }

  if (left.kind !== right.kind) {
    return left.kind === "process" ? -1 : 1;
  }

  return left.label.localeCompare(right.label);
}

function buildAnomalySpans(
  metricSeries: ReviewMetricSeries[],
  metricSummaries: ReviewMetricSummary[],
): ReviewAnomalySpan[] {
  const temperatureSummary = metricSummaries.find((summary) => summary.categoryLabel === "温度");
  if (!temperatureSummary) {
    return [];
  }

  const temperatureSeries = metricSeries.find((series) => series.key === temperatureSummary.key);
  if (!temperatureSeries || temperatureSeries.points.length < 2) {
    return [];
  }

  let strongestRise:
    | {
        startAtUtc: string;
        endAtUtc: string;
        delta: number;
      }
    | undefined;

  for (let index = 1; index < temperatureSeries.points.length; index += 1) {
    const [previousUtc, previousValue] = temperatureSeries.points[index - 1];
    const [currentUtc, currentValue] = temperatureSeries.points[index];
    const delta = currentValue - previousValue;

    if (delta <= 0) {
      continue;
    }

    if (!strongestRise || delta > strongestRise.delta) {
      strongestRise = {
        startAtUtc: previousUtc,
        endAtUtc: currentUtc,
        delta,
      };
    }
  }

  if (!strongestRise) {
    return [];
  }

  return [
    {
      id: `${temperatureSummary.key}-${strongestRise.startAtUtc}`,
      label: `${temperatureSummary.displayLabel} 抬升`,
      startAtUtc: strongestRise.startAtUtc,
      endAtUtc: strongestRise.endAtUtc,
      startMs: Date.parse(strongestRise.startAtUtc),
      endMs: Date.parse(strongestRise.endAtUtc),
      severity: "warning",
    },
  ];
}

function buildRankingPanel(
  sessionId: string,
  bounds: DetailTimelineBounds,
  markers: ReviewMarker[],
  anomalySpans: ReviewAnomalySpan[],
): RankingPanel {
  const thermalEntry = buildThermalRankingEntry(markers, anomalySpans);

  const groups: RankingGroup[] = [
    {
      id: "cpu",
      title: "CPU 当前占用 Top（整机口径）",
      status: "insufficient_data",
      emptyState: "当前后端还没有提供进程级 CPU 连续样本。",
      entries: [],
    },
    {
      id: "memory",
      title: "内存（工作集） Top",
      status: "insufficient_data",
      emptyState: "当前后端还没有提供进程级内存连续样本。",
      entries: [],
    },
    {
      id: "thermal",
      title: "温度关联候选",
      status: thermalEntry ? "available" : "insufficient_data",
      emptyState: "当前窗口内没有足够的温度异常证据。",
      entries: thermalEntry ? [thermalEntry] : [],
    },
    {
      id: "frequency",
      title: "频率下滑候选",
      status: "insufficient_data",
      emptyState: "当前窗口内没有频率下滑关联样本。",
      entries: [],
    },
  ];

  return {
    sessionId,
    bounds,
    groups,
  };
}

function buildThermalRankingEntry(
  markers: ReviewMarker[],
  anomalySpans: ReviewAnomalySpan[],
): RankingEntry | undefined {
  const anomaly = anomalySpans[0];
  if (!anomaly) {
    return undefined;
  }

  const candidate = markers
    .filter((marker) => marker.kind === "start" || marker.kind === "stop")
    .sort(
      (left, right) =>
        Math.abs(left.timestampMs - anomaly.startMs) - Math.abs(right.timestampMs - anomaly.startMs),
    )[0];

  if (!candidate) {
    return undefined;
  }

  return {
    id: `thermal-${candidate.id}`,
    label: candidate.processName,
    valueLabel: anomaly.label,
    reason: "该进程事件最接近当前窗口内的温度抬升区间。",
  };
}
