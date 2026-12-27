import type {
  AppLane,
  AppLaneCollection,
  RecorderSessionExport,
  AppLaneSegment,
  RecorderRuntimeStatus,
  RecorderRuntimeTruth,
  RankingEntry,
  RankingGroup,
  RankingPanel,
  ReviewAnomalySpan,
  ReviewMarker,
  ReviewMetricSeries,
  ReviewMetricSummary,
  ReviewOverview,
  ReviewWindow,
  SessionSummary,
} from "./contracts";

const DEFAULT_RECORDER_BASE_URL = "http://127.0.0.1:18787";

type ReviewRange = {
  startAtUtc: string;
  endAtUtc: string;
};

type ReviewTimeBoundsWire = {
  start_at_utc: string;
  end_at_utc: string;
};

type ReviewMetricPointWire = {
  timestamp_utc: string;
  value: number;
};

type ReviewMetricSeriesWire = {
  key: string;
  unit: string;
  points: ReviewMetricPointWire[];
};

type ReviewMetricSummaryWire = {
  key: string;
  unit: string;
  display_label: string;
  category_label: string;
  latest_value: number;
  min_value: number;
  max_value: number;
};

type ReviewOverviewWire = {
  session_id: string;
  probe_status: string;
  end_reason: string;
  started_at_utc: string;
  ended_at_utc: string | null;
  bounds: ReviewTimeBoundsWire;
  minimap_metric: ReviewMetricSeriesWire | null;
  metric_summaries: ReviewMetricSummaryWire[];
};

type ReviewMarkerWire = {
  id: string;
  kind: ReviewMarker["kind"];
  label: string;
  details: string;
  process_name: string;
  pid: number | null;
  timestamp_utc: string;
  severity: ReviewMarker["severity"];
};

type ReviewAnomalySpanWire = {
  id: string;
  label: string;
  start_at_utc: string;
  end_at_utc: string;
  severity: ReviewAnomalySpan["severity"];
};

type ReviewWindowWire = {
  session_id: string;
  bounds: ReviewTimeBoundsWire;
  metric_series: ReviewMetricSeriesWire[];
  metric_summaries: ReviewMetricSummaryWire[];
  markers: ReviewMarkerWire[];
  anomaly_spans: ReviewAnomalySpanWire[];
};

type AppLaneSegmentWire = {
  id: string;
  start_at_utc: string;
  end_at_utc: string;
  state: AppLaneSegment["state"];
};

type AppLaneWire = {
  id: string;
  label: string;
  kind: AppLane["kind"];
  instance_count?: number | null;
  is_app_like?: boolean | null;
  segments: AppLaneSegmentWire[];
};

type AppLaneCollectionWire = {
  session_id: string;
  bounds: ReviewTimeBoundsWire;
  lanes: AppLaneWire[];
};

type RankingEntryWire = {
  id: string;
  label: string;
  value_label: string;
  reason: string;
};

type RankingGroupWire = {
  id: RankingGroup["id"];
  title: string;
  status: RankingGroup["status"];
  empty_state: string;
  entries: RankingEntryWire[];
};

type RankingPanelWire = {
  session_id: string;
  bounds: ReviewTimeBoundsWire;
  groups: RankingGroupWire[];
};

type RecorderSamplingStatusWire = {
  poll_interval_ms: number;
  probe_enabled: boolean;
  probe_interval_ms: number | null;
};

type RecorderDataSourceStatusWire = {
  process_events: string;
  foreground_window: string;
  hardware_probe: string;
};

type RecorderRuntimeTruthWire = {
  host_os: string;
  host_is_windows: boolean;
  capture_mode: RecorderRuntimeTruth["captureMode"];
  foreground_window_support: RecorderRuntimeTruth["foregroundWindowSupport"];
};

type RecorderRuntimeStatusWire = {
  sampling: RecorderSamplingStatusWire;
  data_sources: RecorderDataSourceStatusWire;
  runtime: RecorderRuntimeTruthWire;
};

function recorderUrl(path: string): string {
  const baseUrl = import.meta.env.VITE_RECORDER_BASE_URL ?? DEFAULT_RECORDER_BASE_URL;
  return `${baseUrl}${path}`;
}

async function readJson<T>(path: string): Promise<T> {
  const response = await fetch(recorderUrl(path));

  if (!response.ok) {
    throw new Error(`request failed: ${response.status}`);
  }

  return (await response.json()) as T;
}

function buildRangeQuery(range: ReviewRange): string {
  const searchParams = new URLSearchParams({
    start_at_utc: range.startAtUtc,
    end_at_utc: range.endAtUtc,
  });

  return `?${searchParams.toString()}`;
}

function parseTimestamp(value: string): number {
  const timestampMs = Date.parse(value);
  return Number.isFinite(timestampMs) ? timestampMs : 0;
}

function mapBounds(bounds: ReviewTimeBoundsWire): { startMs: number; endMs: number } {
  return {
    startMs: parseTimestamp(bounds.start_at_utc),
    endMs: parseTimestamp(bounds.end_at_utc),
  };
}

function mapMetricSeries(series: ReviewMetricSeriesWire): ReviewMetricSeries {
  return {
    key: series.key,
    unit: series.unit,
    points: series.points.map((point) => [point.timestamp_utc, point.value]),
  };
}

function mapMetricSummary(summary: ReviewMetricSummaryWire): ReviewMetricSummary {
  return {
    key: summary.key,
    unit: summary.unit,
    displayLabel: summary.display_label,
    categoryLabel: summary.category_label,
    latestValue: summary.latest_value,
    minValue: summary.min_value,
    maxValue: summary.max_value,
  };
}

function mapMarker(marker: ReviewMarkerWire): ReviewMarker {
  return {
    id: marker.id,
    kind: marker.kind,
    label: marker.label,
    details: marker.details,
    processName: marker.process_name,
    pid: marker.pid,
    timestampUtc: marker.timestamp_utc,
    timestampMs: parseTimestamp(marker.timestamp_utc),
    severity: marker.severity,
  };
}

function mapAnomalySpan(span: ReviewAnomalySpanWire): ReviewAnomalySpan {
  return {
    id: span.id,
    label: span.label,
    startAtUtc: span.start_at_utc,
    endAtUtc: span.end_at_utc,
    startMs: parseTimestamp(span.start_at_utc),
    endMs: parseTimestamp(span.end_at_utc),
    severity: span.severity,
  };
}

function mapLaneSegment(segment: AppLaneSegmentWire): AppLaneSegment {
  return {
    id: segment.id,
    startAtUtc: segment.start_at_utc,
    endAtUtc: segment.end_at_utc,
    startMs: parseTimestamp(segment.start_at_utc),
    endMs: parseTimestamp(segment.end_at_utc),
    state: segment.state,
  };
}

function mapLane(lane: AppLaneWire): AppLane {
  return {
    id: lane.id,
    label: lane.label,
    kind: lane.kind,
    instanceCount: lane.instance_count ?? null,
    isAppLike: lane.is_app_like ?? null,
    segments: lane.segments.map(mapLaneSegment),
  };
}

function mapRankingEntry(entry: RankingEntryWire): RankingEntry {
  return {
    id: entry.id,
    label: entry.label,
    valueLabel: entry.value_label,
    reason: entry.reason,
  };
}

function mapRankingGroup(group: RankingGroupWire): RankingGroup {
  return {
    id: group.id,
    title: group.title,
    status: group.status,
    emptyState: group.empty_state,
    entries: group.entries.map(mapRankingEntry),
  };
}

export function listSessions(): Promise<SessionSummary[]> {
  return readJson<SessionSummary[]>("/sessions");
}

export async function loadRecorderStatus(): Promise<RecorderRuntimeStatus> {
  const payload = await readJson<RecorderRuntimeStatusWire>("/status");

  return {
    sampling: {
      pollIntervalMs: payload.sampling.poll_interval_ms,
      probeEnabled: payload.sampling.probe_enabled,
      probeIntervalMs: payload.sampling.probe_interval_ms,
    },
    dataSources: {
      processEvents: payload.data_sources.process_events,
      foregroundWindow: payload.data_sources.foreground_window,
      hardwareProbe: payload.data_sources.hardware_probe,
    },
    runtime: {
      hostOs: payload.runtime.host_os,
      hostIsWindows: payload.runtime.host_is_windows,
      captureMode: payload.runtime.capture_mode,
      foregroundWindowSupport: payload.runtime.foreground_window_support,
    },
  };
}

export async function loadReviewOverview(sessionId: string): Promise<ReviewOverview> {
  const payload = await readJson<ReviewOverviewWire>(`/sessions/${sessionId}/review-overview`);

  return {
    sessionId: payload.session_id,
    probeStatus: payload.probe_status,
    endReason: payload.end_reason,
    startedAtUtc: payload.started_at_utc,
    endedAtUtc: payload.ended_at_utc,
    bounds: mapBounds(payload.bounds),
    minimapMetric: payload.minimap_metric ? mapMetricSeries(payload.minimap_metric) : null,
    metricSummaries: payload.metric_summaries.map(mapMetricSummary),
  };
}

export async function loadReviewWindow(sessionId: string, range: ReviewRange): Promise<ReviewWindow> {
  const payload = await readJson<ReviewWindowWire>(
    `/sessions/${sessionId}/review-window${buildRangeQuery(range)}`,
  );

  return {
    sessionId: payload.session_id,
    bounds: mapBounds(payload.bounds),
    metricSeries: payload.metric_series.map(mapMetricSeries),
    metricSummaries: payload.metric_summaries.map(mapMetricSummary),
    markers: payload.markers.map(mapMarker),
    anomalySpans: payload.anomaly_spans.map(mapAnomalySpan),
  };
}

export async function loadAppLanes(sessionId: string, range: ReviewRange): Promise<AppLaneCollection> {
  const payload = await readJson<AppLaneCollectionWire>(
    `/sessions/${sessionId}/app-lanes${buildRangeQuery(range)}`,
  );

  return {
    sessionId: payload.session_id,
    bounds: mapBounds(payload.bounds),
    lanes: payload.lanes.map(mapLane),
  };
}

export async function loadRankingPanel(sessionId: string, range: ReviewRange): Promise<RankingPanel> {
  const payload = await readJson<RankingPanelWire>(
    `/sessions/${sessionId}/rankings${buildRangeQuery(range)}`,
  );

  return {
    sessionId: payload.session_id,
    bounds: mapBounds(payload.bounds),
    groups: payload.groups.map(mapRankingGroup),
  };
}

export function loadSessionExport(sessionId: string): Promise<RecorderSessionExport> {
  return readJson<RecorderSessionExport>(`/sessions/${sessionId}/export-session-json`);
}
