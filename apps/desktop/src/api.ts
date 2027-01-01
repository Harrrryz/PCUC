import { useQuery } from "@tanstack/react-query";
import { LANGUAGE, tr } from "./language";

const DEFAULT_BASE_URL = "http://127.0.0.1:18787";
/** 由录制器直接提供页面时，接口就在同一个地址。 */
const isServedByRecorder =
  import.meta.env.PROD && ["127.0.0.1", "localhost"].includes(globalThis.location?.hostname ?? "");
const BASE_URL: string =
  import.meta.env.VITE_RECORDER_BASE_URL ?? (isServedByRecorder ? globalThis.location.origin : DEFAULT_BASE_URL);

export interface Session {
  session_id: string;
  started_at_utc: string;
  ended_at_utc: string | null;
  probe_status: string;
  end_reason: string;
}

export type Device = "cpu" | "gpu";

export interface TimeRange {
  start_at_utc: string;
  end_at_utc: string;
}

export const toRange = (range: { startMs: number; endMs: number }): TimeRange => ({
  start_at_utc: new Date(range.startMs).toISOString(),
  end_at_utc: new Date(range.endMs).toISOString(),
});

export interface LiveStatus {
  is_running: boolean;
  is_paused: boolean;
  probe_status: string;
  recording_since_utc: string | null;
  start_at_utc: string | null;
  end_at_utc: string | null;
  used_bytes: number;
  max_bytes: number;
  retention_hours: number;
}

export interface SavedRecording {
  /** 时间段内没有数据时为空。 */
  session_id: string | null;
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
  device: "cpu" | "gpu";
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
  entries: Array<{ id: string; label: string; value_label: string; reason: string }>;
  note?: string;
}

/** 占整颗 CPU 的百分比；某个时间格没有数据时为空。 */
export interface AppUsageReport {
  start_ms: number;
  bucket_ms: number;
  apps: Array<{ app: string; average_percent: number; values: Array<number | null> }>;
  others: Array<number | null>;
}

/** 某个区间内的中间值，以及 10% 到 90% 的范围。 */
export interface CurvePoint {
  x: number;
  sample_count: number;
  low: number;
  median: number;
  high: number;
}

export interface CoreActivity {
  core_index: number;
  ccd_index: number | null;
  /** 只有 Intel 混合架构才有。 */
  core_type?: "performance" | "efficient" | null;
  bios_offset: number | null;
  hardware_error_count: number;
  busy_seconds: number;
  /** 忙碌时在每个频率段停留的秒数，比 band_edges_mhz 多一段。 */
  band_seconds: number[];
  max_clock_mhz: number | null;
  jump_count: number;
}

export interface LimitPeak {
  kind: LimitUsage["kind"];
  max: number;
  /** 旧录制没有记录上限。 */
  limit: number | null;
  reached_seconds: number;
}

/** 切换后 5 秒内的最高值，减去切换前 5 秒内的最高值。 */
export interface AppSwitch {
  at_utc: string;
  from_app: string;
  power_change_watts: number | null;
  temperature_change_c: number | null;
  clock_change_mhz: number | null;
  other_increases: Array<{ app: string; increase_percent: number }>;
}

export interface ForegroundApp {
  app: string;
  foreground_seconds: number;
  average_power_watts: number | null;
  average_temperature_c: number | null;
  switches: AppSwitch[];
}

/** 一次显卡驱动报错；读数是报错前一刻的。 */
export interface GpuError {
  at_utc: string;
  event_ids: number[];
  foreground_app: string | null;
  gpu_app: string | null;
  clock_mhz: number | null;
  voltage: number | null;
  temperature_c: number | null;
  power_watts: number | null;
}

export interface RecordingAnalysis {
  sampled_seconds: number;
  hardware_error_count: number;
  gpu_errors: GpuError[];
  all_core_seconds: number;
  max_clock_limit_mhz: number | null;
  band_edges_mhz: number[];
  cores: CoreActivity[];
  limits: LimitPeak[];
  voltage_by_clock: CurvePoint[];
  temperature_by_power: CurvePoint[];
  foreground_apps: ForegroundApp[];
}

/** 某个核心停在某个频率段时，电脑上在运行什么。 */
export interface BandSoftware {
  seconds: number;
  apps: Array<{ app: string; average_percent: number }>;
  foreground: Array<{ app: string; seconds: number }>;
}

export interface TuningProfile {
  note: string;
  core_offsets: Record<string, number>;
  /** 从 CPU 自动读到这组偏移的最早时间；手动填写时没有。 */
  offsets_since_utc?: string;
}

export interface CoreTuningEntry {
  core_index: number;
  ccd_index: number | null;
  /** 只有 Intel 混合架构才有。 */
  core_type?: "performance" | "efficient" | null;
  apic_core_id: number | null;
  bios_offset: number | null;
  sample_count: number;
  loaded_sample_count: number;
  loaded_effective_clock_mhz: number | null;
  /** 同一 CCD 的核心同时满载时的频率，适合互相比较。 */
  shared_load_clock_mhz: number | null;
  loaded_board_vcore_volts: number | null;
  loaded_power_watts: number | null;
  max_effective_clock_mhz: number | null;
  max_temperature_c: number | null;
  hardware_error_count: number;
  clock_below_peers: boolean | null;
}

/** 全核满载期间某项上限的使用情况。 */
export interface LimitUsage {
  kind: "ppt" | "tdc" | "edc" | "pl1" | "pl2" | "temperature";
  limit: number;
  loaded_average: number;
  loaded_max: number;
  /** 碰到上限的时间占全核满载时间的百分比。 */
  reached_percent: number;
}

export interface CpuLimitReport {
  loaded_sample_count: number;
  limits: LimitUsage[];
  max_clock_mhz: number | null;
}

export interface CoreTuningReport {
  loaded_threshold_percent: number;
  cpu_limits: CpuLimitReport;
  profile: TuningProfile;
  cores: CoreTuningEntry[];
  unassigned_hardware_error_count: number;
}

/** 稳定性测试里某个核心的结果，只适用于当时的 BIOS 偏移。 */
export interface StabilityCoreResult {
  core_index: number;
  bios_offset: number | null;
  seconds: number;
  outcome: "passed" | "error" | "low_load" | "crashed";
  message: string | null;
  tested_at_utc: string;
}

export interface ActiveTest {
  kind: "test";
  /** 多核测试时为空。 */
  core: number | null;
  remaining_seconds: number;
}

export interface StabilityStatus {
  active: ActiveTest | { kind: "download"; tool: TestTool; percent: number } | null;
  download_error: string | null;
  last_test: {
    status: "running" | "completed" | "stopped" | "interrupted" | "failed" | "crashed";
    message: string | null;
    /** 多核测试时死机则为空。 */
    crashed_core: number | null;
  } | null;
  score: { value: number; tested_at_utc: string } | null;
  cores: StabilityCoreResult[];
  /** 测试时保存的录制。 */
  session_ids: string[];
}

export type TestTool = "cinebench" | "corecycler";

export interface TestPlan {
  /** 为空时不跑多核。 */
  multi_seconds: number | null;
  core_seconds: number;
  cores: number[];
}

export interface AiSettings {
  base_url: string;
  model: string;
  /** 用户自己填写的情况，例如散热器型号。 */
  about: string;
  has_key: boolean;
}

/** 接口的原始消息，除了显示文字以外都不解读。 */
export interface ChatMessage {
  role: "user" | "assistant" | "tool";
  content: string | null;
  [field: string]: unknown;
}

export type ChatEvent =
  | { type: "text"; text: string }
  | { type: "thinking" }
  /** AI 要查什么，或者查到的结果。 */
  | { type: "message"; message: ChatMessage }
  | { type: "done"; messages: ChatMessage[] }
  | { type: "error"; message: string };

export interface SetupStatus {
  cpu_name: string;
  is_amd: boolean;
  is_elevated: boolean;
  has_pawnio: boolean;
  can_install_pawnio: boolean;
}

export interface RecorderStatus {
  runtime: { cpu_name: string };
}

async function fetchChecked(path: string, init?: RequestInit): Promise<Response> {
  const response = await fetch(`${BASE_URL}${path}`, {
    ...init,
    headers: { ...init?.headers, "Accept-Language": LANGUAGE },
  });
  if (!response.ok) {
    // 录制器能说明原因时直接显示。
    throw new Error(
      (await response.text()) ||
        tr(`The recorder returned error ${response.status}`, `录制器返回错误 ${response.status}`),
    );
  }
  return response;
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetchChecked(path, init);
  return response.status === 204 ? (undefined as T) : ((await response.json()) as T);
}

function query(params: Record<string, string | undefined>): string {
  const entries = Object.entries(params).filter((entry): entry is [string, string] => entry[1] !== undefined);
  return entries.length > 0 ? `?${new URLSearchParams(entries)}` : "";
}

const sessionPath = (sessionId: string) => `/sessions/${encodeURIComponent(sessionId)}`;

const post = <T>(path: string) => request<T>(path, { method: "POST" });

const withBody = (method: "POST" | "PUT", body: unknown): RequestInit => ({
  method,
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify(body),
});
const send = (path: string, method: "POST" | "PUT", body: unknown) => request<void>(path, withBody(method, body));

export type TaskbarItem = "cpu_temperature" | "cpu_power" | "gpu_temperature" | "gpu_power";

export const loadTaskbarItems = async () => (await request<{ items: TaskbarItem[] }>("/taskbar")).items;
export const saveTaskbarItems = (items: TaskbarItem[]) => send("/taskbar", "PUT", { items });

/** 不是用安装包装的时候为空。 */
export const loadAutostart = async () => (await request<{ enabled: boolean | null }>("/autostart")).enabled;
export const saveAutostart = (enabled: boolean) => send("/autostart", "PUT", { enabled });

export const loadAiSettings = () => request<AiSettings>("/ai/settings");
export const saveAiSettings = (settings: Omit<AiSettings, "has_key"> & { api_key?: string }) =>
  send("/ai/settings", "PUT", settings);

/** 每行一条 JSON，收到一条处理一条。 */
export async function streamChat(messages: ChatMessage[], signal: AbortSignal, onEvent: (event: ChatEvent) => void) {
  const response = await fetchChecked("/ai/chat", { ...withBody("POST", { messages }), signal });
  const reader = response.body!.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  for (;;) {
    const { done, value } = await reader.read();
    buffer += decoder.decode(value, { stream: !done });
    const lines = buffer.split("\n");
    // 最后一段可能还没收完，留到下次；结束时一并处理。
    buffer = done ? "" : lines.pop()!;
    lines.filter(Boolean).forEach((line) => onEvent(JSON.parse(line) as ChatEvent));
    if (done) {
      return;
    }
  }
}

export const loadSetup = () => request<SetupStatus>("/setup");
export const installDriver = () => post<void>("/setup/driver");
export const openSdkPage = () => post<void>("/setup/sdk-page");
export const recheckHardware = () => post<void>("/setup/recheck");
export const loadLiveStatus = () => request<LiveStatus>("/live");
export const useLiveStatus = () => useQuery({ queryKey: ["live"], queryFn: loadLiveStatus, refetchInterval: 2_000 });
export const loadStability = () => request<StabilityStatus>("/stability");
export const useStability = () =>
  useQuery({
    queryKey: ["stability"],
    queryFn: loadStability,
    refetchInterval: (current) => (current.state.data?.active ? 2_000 : false),
  });
export const startStabilityTest = (plan: TestPlan) => send("/stability/start", "POST", plan);
export const stopStabilityTest = () => post<void>("/stability/stop");
export const loadTestTools = () => request<Record<TestTool, string | null>>("/stability/tools");
export const saveTestTool = (tool: TestTool, path: string) => send(`/stability/tools/${tool}`, "PUT", { path });
export const downloadTestTool = (tool: TestTool) => post<void>(`/stability/tools/${tool}/download`);

export const loadRecorderStatus = () => request<RecorderStatus>("/status");
/** CPU 型号；还没读到时为空。 */
export const useCpuName = () =>
  useQuery({ queryKey: ["recorder-status"], queryFn: loadRecorderStatus, staleTime: Infinity }).data?.runtime
    .cpu_name ?? "";
export const startRecording = () => post<void>("/live/recording/start");
export const stopRecording = () => post<SavedRecording>("/live/recording/stop");
export const saveRecent = (minutes: number) =>
  post<SavedRecording>(`/live/save-recent${query({ minutes: String(minutes) })}`);
export const pauseLive = () => post<void>("/live/pause");
export const resumeLive = () => post<void>("/live/resume");

export const listSessions = () => request<Session[]>("/sessions");

export const deleteSession = (sessionId: string) => request<void>(sessionPath(sessionId), { method: "DELETE" });

export const loadOverview = (sessionId: string) => request<ReviewOverview>(`${sessionPath(sessionId)}/review-overview`);

export const loadWindow = (sessionId: string, range?: TimeRange, metrics?: string) =>
  request<ReviewWindow>(`${sessionPath(sessionId)}/review-window${query({ ...range, metrics })}`);

export const loadRankings = (sessionId: string, range?: TimeRange) =>
  request<{ groups: RankingGroup[] }>(`${sessionPath(sessionId)}/rankings${query({ ...range })}`);

export const loadAppUsage = (sessionId: string, range?: TimeRange, device: Device = "cpu") =>
  request<AppUsageReport>(`${sessionPath(sessionId)}/app-usage${query({ ...range, device })}`);

export const loadBandSoftware = (sessionId: string, core: number, band: number) =>
  request<BandSoftware>(`${sessionPath(sessionId)}/band-software${query({ core: String(core), band: String(band) })}`);

export const loadAnalysis = (sessionId: string) => request<RecordingAnalysis>(`${sessionPath(sessionId)}/analysis`);

export const loadGpuErrors = (sessionId: string) => request<GpuError[]>(`${sessionPath(sessionId)}/gpu-errors`);

export const loadCoreTuning = (sessionId: string, range?: TimeRange) =>
  request<CoreTuningReport>(`${sessionPath(sessionId)}/core-tuning${query({ ...range })}`);

export const loadTuningProfile = (sessionId: string) =>
  request<TuningProfile>(`${sessionPath(sessionId)}/tuning-profile`);

export const saveTuningProfile = (sessionId: string, profile: TuningProfile) =>
  request<TuningProfile>(`${sessionPath(sessionId)}/tuning-profile`, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(profile),
  });
