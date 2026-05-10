export interface SessionSummary {
  session_id: string;
  started_at_utc: string;
  ended_at_utc: string | null;
  probe_status: string;
  end_reason: string;
}

export interface EventRecord {
  timestamp_utc: string;
  event_type: string;
  process_name: string;
  pid: number;
  details: string;
}

export interface PersistedTelemetrySample {
  timestamp_utc: string;
  key: string;
  value: number;
  unit: string;
  quality_flag: string;
}

export interface PersistedProcessSample {
  timestamp_utc: string;
  process_name: string;
  pid: number;
  exe_path: string | null;
  parent_pid: number | null;
  has_window: boolean | null;
  cpu_percent: number;
  rss_bytes: number;
  sample_reason: string;
}

export interface SessionTimeline {
  session_id: string;
  probe_status: string;
  end_reason: string;
  events: EventRecord[];
  telemetry: PersistedTelemetrySample[];
  process_samples?: PersistedProcessSample[];
}

export interface ReviewMetricSeries {
  key: string;
  unit: string;
  points: Array<[string, number]>;
}

export interface ReviewMetricSummary {
  key: string;
  unit: string;
  displayLabel: string;
  categoryLabel: string;
  latestValue: number;
  minValue: number;
  maxValue: number;
}

export interface ReviewOverview {
  sessionId: string;
  probeStatus: string;
  endReason: string;
  startedAtUtc: string | null;
  endedAtUtc: string | null;
  bounds: {
    startMs: number;
    endMs: number;
  };
  minimapMetric: ReviewMetricSeries | null;
  metricSummaries: ReviewMetricSummary[];
}

export interface ReviewMarker {
  id: string;
  kind: "start" | "stop" | "focus" | "anomaly";
  label: string;
  details: string;
  processName: string;
  pid: number | null;
  timestampUtc: string;
  timestampMs: number;
  severity: "info" | "warning" | "critical";
}

export interface ReviewAnomalySpan {
  id: string;
  label: string;
  startAtUtc: string;
  endAtUtc: string;
  startMs: number;
  endMs: number;
  severity: "info" | "warning" | "critical";
}

export interface ReviewWindow {
  sessionId: string;
  bounds: {
    startMs: number;
    endMs: number;
  };
  metricSeries: ReviewMetricSeries[];
  metricSummaries: ReviewMetricSummary[];
  markers: ReviewMarker[];
  anomalySpans: ReviewAnomalySpan[];
}

export interface AppLaneSegment {
  id: string;
  startAtUtc: string;
  endAtUtc: string;
  startMs: number;
  endMs: number;
  state: "background" | "in_focus";
}

export interface AppLane {
  id: string;
  label: string;
  kind: "process" | "focus";
  instanceCount?: number | null;
  isAppLike?: boolean | null;
  segments: AppLaneSegment[];
}

export interface AppLaneCollection {
  sessionId: string;
  bounds: {
    startMs: number;
    endMs: number;
  };
  lanes: AppLane[];
}

export interface RankingEntry {
  id: string;
  label: string;
  valueLabel: string;
  reason: string;
}

export interface RankingGroup {
  id: "cpu" | "memory" | "thermal" | "frequency";
  title: string;
  status: "available" | "insufficient_data";
  emptyState: string;
  entries: RankingEntry[];
}

export interface RankingPanel {
  sessionId: string;
  bounds: {
    startMs: number;
    endMs: number;
  };
  groups: RankingGroup[];
}

export interface ReviewWorkspaceData {
  overview: ReviewOverview;
  window: ReviewWindow;
  appLanes: AppLaneCollection;
  rankings: RankingPanel;
}

export interface RecorderAnalysisMetricSummary {
  bounds: {
    start_at_utc: string;
    end_at_utc: string;
  };
  items: Array<{
    key: string;
    unit: string;
    display_label: string;
    category_label: string;
    latest_value: number;
    min_value: number;
    max_value: number;
  }>;
}

export interface RecorderAnalysisEvidenceRef {
  id: string;
  kind: string;
  source: string;
  label: string;
  start_at_utc: string | null;
  end_at_utc: string | null;
  metric_key: string | null;
  process_name: string | null;
  pid: number | null;
}

export interface RecorderAnalysisAnomalyCandidate {
  id: string;
  label: string;
  severity: string;
  start_at_utc: string;
  end_at_utc: string;
  evidence_ref_ids: string[];
}

export interface RecorderAnalysisBundle {
  session_summary: SessionSummary;
  metric_summary: RecorderAnalysisMetricSummary;
  anomaly_candidates: RecorderAnalysisAnomalyCandidate[];
  evidence_refs: RecorderAnalysisEvidenceRef[];
}

export interface RecorderSessionExport {
  session: SessionSummary;
  events: EventRecord[];
  telemetry: PersistedTelemetrySample[];
  process_samples: PersistedProcessSample[];
  analysis_bundle: RecorderAnalysisBundle;
}

export interface RecorderSamplingStatus {
  pollIntervalMs: number;
  probeEnabled: boolean;
  probeIntervalMs: number | null;
}

export interface RecorderDataSourceStatus {
  processEvents: string;
  foregroundWindow: string;
  hardwareProbe: string;
}

export interface RecorderRuntimeTruth {
  hostOs: string;
  hostIsWindows: boolean;
  captureMode: "windows-host" | "non-windows-preview";
  foregroundWindowSupport: "native" | "degraded";
}

export interface RecorderRuntimeStatus {
  sampling: RecorderSamplingStatus;
  dataSources: RecorderDataSourceStatus;
  runtime: RecorderRuntimeTruth;
}
