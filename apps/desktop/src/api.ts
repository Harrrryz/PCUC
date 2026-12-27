const BASE_URL: string = import.meta.env.VITE_RECORDER_BASE_URL ?? "http://127.0.0.1:18787";

export interface Session {
  session_id: string;
  started_at_utc: string;
  ended_at_utc: string | null;
  probe_status: string;
  end_reason: string;
}

export interface TimeRange {
  start_at_utc: string;
  end_at_utc: string;
}

export interface MetricSeries {
  key: string;
  unit: string;
  points: Array<{ timestamp_utc: string; value: number }>;
}

export interface MetricSummary {
  key: string;
  unit: string;
  display_label: string;
  category_label: string;
  latest_value: number;
  min_value: number;
  max_value: number;
}

export interface TemperatureRise {
  id: string;
  start_at_utc: string;
  end_at_utc: string;
  start_value: number;
  peak_value: number;
  peak_core_index: number | null;
  peak_core_clock_mhz: number | null;
  foreground_app: string | null;
  foreground_title: string | null;
  usage_increases: Array<{ app: string; increase_percent: number }> | null;
}

export interface ForegroundActivity {
  app: string;
  title: string;
  start_at_utc: string;
  end_at_utc: string;
}

export interface ReviewOverview {
  bounds: TimeRange;
  metric_summaries: MetricSummary[];
}

export interface ReviewWindow {
  bounds: TimeRange;
  metric_series: MetricSeries[];
  metric_summaries: MetricSummary[];
  foreground_activity: ForegroundActivity[];
  anomaly_spans: TemperatureRise[];
}

export interface RankingGroup {
  id: string;
  title: string;
  entries: Array<{ id: string; label: string; value_label: string }>;
}

export interface TuningProfile {
  note: string;
  core_offsets: Record<string, number>;
}

export interface CoreTuningEntry {
  core_index: number;
  ccd_index: number | null;
  apic_core_id: number | null;
  bios_offset: number | null;
  sample_count: number;
  loaded_sample_count: number;
  loaded_effective_clock_mhz: number | null;
  loaded_board_vcore_volts: number | null;
  loaded_power_watts: number | null;
  max_effective_clock_mhz: number | null;
  max_temperature_c: number | null;
  hardware_error_count: number;
  clock_below_peers: boolean | null;
}

export interface CoreTuningReport {
  loaded_threshold_percent: number;
  profile: TuningProfile;
  cores: CoreTuningEntry[];
  unassigned_hardware_error_count: number;
}

export interface CoreTuningComparison {
  cores: Array<{
    core_index: number;
    loaded_effective_clock_mhz: number | null;
    loaded_board_vcore_volts: number | null;
    loaded_power_watts: number | null;
    max_effective_clock_mhz: number | null;
    max_temperature_c: number | null;
  }>;
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`${BASE_URL}${path}`, init);
  if (!response.ok) {
    throw new Error(`录制器返回错误 ${response.status}`);
  }
  return response.status === 204 ? (undefined as T) : ((await response.json()) as T);
}

function query(params: Record<string, string | undefined>): string {
  const entries = Object.entries(params).filter((entry): entry is [string, string] => entry[1] !== undefined);
  return entries.length > 0 ? `?${new URLSearchParams(entries)}` : "";
}

const sessionPath = (sessionId: string) => `/sessions/${encodeURIComponent(sessionId)}`;

export const listSessions = () => request<Session[]>("/sessions");

export const deleteSession = (sessionId: string) =>
  request<void>(sessionPath(sessionId), { method: "DELETE" });

export const loadOverview = (sessionId: string) =>
  request<ReviewOverview>(`${sessionPath(sessionId)}/review-overview`);

export const loadWindow = (sessionId: string, range?: TimeRange) =>
  request<ReviewWindow>(`${sessionPath(sessionId)}/review-window${query({ ...range })}`);

export const loadRankings = (sessionId: string, range?: TimeRange) =>
  request<{ groups: RankingGroup[] }>(`${sessionPath(sessionId)}/rankings${query({ ...range })}`);

export const loadCoreTuning = (sessionId: string) =>
  request<CoreTuningReport>(`${sessionPath(sessionId)}/core-tuning`);

export const compareCoreTuning = (base: string, target: string) =>
  request<CoreTuningComparison>(`/core-tuning/compare${query({ base, target })}`);

export const saveTuningProfile = (sessionId: string, profile: TuningProfile) =>
  request<TuningProfile>(`${sessionPath(sessionId)}/tuning-profile`, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(profile),
  });
