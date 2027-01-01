import type {
  AppUsageReport,
  CoreTuningEntry,
  CpuLimitReport,
  GpuError,
  RecordingAnalysis,
  ReviewWindow,
  StabilityStatus,
} from "../api";

export const at = (second: number) => new Date(Date.UTC(2026, 0, 1, 0, 0, second)).toISOString();

const series = (key: string, values: number[]) => ({
  key,
  unit: "",
  points: values.map((value, second) => ({ timestamp_utc: at(second), value })),
});

export const liveStatus = {
  is_running: true,
  is_paused: false,
  probe_status: "healthy",
  recording_since_utc: null as string | null,
  start_at_utc: at(0),
  end_at_utc: at(4),
  used_bytes: 300 * 1024 * 1024,
  max_bytes: 2 * 1024 * 1024 * 1024,
  retention_hours: 24,
};

export const coreEntry: CoreTuningEntry = {
  core_index: 0,
  ccd_index: 0,
  apic_core_id: 0,
  bios_offset: -25,
  sample_count: 700,
  loaded_sample_count: 600,
  loaded_effective_clock_mhz: 5300,
  shared_load_clock_mhz: 5200,
  loaded_board_vcore_volts: 1.185,
  loaded_power_watts: 10,
  max_effective_clock_mhz: 5600,
  max_temperature_c: 80,
  hardware_error_count: 0,
  clock_below_peers: false,
};

export const cpuLimits: CpuLimitReport = {
  loaded_sample_count: 600,
  limits: [
    { kind: "ppt", limit: 162, loaded_average: 161, loaded_max: 162, reached_percent: 90 },
    { kind: "temperature", limit: 95, loaded_average: 80, loaded_max: 84, reached_percent: 0 },
  ],
  max_clock_mhz: 5650,
};

export const stability: StabilityStatus = {
  active: null,
  download_error: null,
  last_test: { status: "completed", message: null, crashed_core: null },
  score: { value: 27813.23, tested_at_utc: at(0) },
  cores: [
    { core_index: 0, bios_offset: -25, seconds: 120, outcome: "passed", message: null, tested_at_utc: at(0) },
  ],
  session_ids: ["s1"],
};

export const appUsage: AppUsageReport = {
  start_ms: Date.parse(at(0)),
  bucket_ms: 1_000,
  apps: [
    { app: "svchost.exe", average_percent: 10, values: [10, 10, 10, null] },
    { app: "MsMpEng.exe", average_percent: 8, values: [0, 0, 190, null] },
    { app: "Steam Client WebHelper", average_percent: 6, values: [0, 0, 50, null] },
    { app: "steam.exe", average_percent: 5, values: [0, 5, 20, null] },
    { app: "idle.exe", average_percent: 1, values: [1, 1, 1, null] },
  ],
  others: [2, 2, 2, null],
};

const steamSwitch = {
  at_utc: at(2),
  from_app: "chrome.exe",
  power_change_watts: 42.4,
  temperature_change_c: 9.9,
  clock_change_mhz: 656,
  other_increases: [
    { app: "MsMpEng.exe", increase_percent: 89 },
    { app: "Steam Client WebHelper", increase_percent: 56 },
  ],
};

export const gpuError: GpuError = {
  at_utc: at(2),
  event_ids: [153, 14],
  foreground_app: "explorer.exe",
  gpu_app: "game.exe",
  clock_mhz: 2910,
  voltage: 0.925,
  temperature_c: 63.4,
  power_watts: 241.6,
};

export const analysis: RecordingAnalysis = {
  sampled_seconds: 7_200,
  hardware_error_count: 0,
  gpu_errors: [],
  all_core_seconds: 5,
  max_clock_limit_mhz: 5450,
  band_edges_mhz: [5000, 5200, 5400],
  cores: [
    { core_index: 0, ccd_index: 0, bios_offset: -25, hardware_error_count: 0, busy_seconds: 4_000, band_seconds: [5, 300, 3_695, 0], max_clock_mhz: 5425, jump_count: 18 },
    { core_index: 6, ccd_index: 1, bios_offset: -30, hardware_error_count: 0, busy_seconds: 10, band_seconds: [0, 10, 0, 0], max_clock_mhz: 5150, jump_count: 1 },
  ],
  limits: [
    { kind: "ppt", max: 125, limit: 125, reached_seconds: 3 },
    { kind: "temperature", max: 67, limit: null, reached_seconds: 0 },
  ],
  voltage_by_clock: [
    { x: 5250, sample_count: 90, low: 1.15, median: 1.17, high: 1.19 },
    { x: 5350, sample_count: 90, low: 1.17, median: 1.19, high: 1.2 },
  ],
  temperature_by_power: [{ x: 42.5, sample_count: 90, low: 50, median: 52, high: 53 }],
  foreground_apps: [
    { app: "chrome.exe", foreground_seconds: 7_000, average_power_watts: 42, average_temperature_c: 51, switches: [] },
    { app: "steam.exe", foreground_seconds: 2, average_power_watts: 70, average_temperature_c: 57, switches: [steamSwitch] },
    {
      app: "steamwebhelper.exe",
      foreground_seconds: 38,
      average_power_watts: 49,
      average_temperature_c: 53,
      switches: [{ ...steamSwitch, from_app: "steam.exe", power_change_watts: -20 }],
    },
  ],
};

export const reviewWindow: ReviewWindow = {
  bounds: { start_at_utc: at(0), end_at_utc: at(4) },
  metric_series: [
    series("cpu.package.temp", [50, 51, 62, 60]),
    series("gpu.core.temp", [40, 41, 41, 42]),
    series("raw.temperature.gpu_memory_junction", [50, 52, 54, 56]),
    series("gpu.core.clock", [400, 2900, 2910, 500]),
    series("gpu.load", [0, 97, 99, 3]),
    series("raw.load.gpu_memory", [16, 40, 41, 41]),
    series("raw.control.gpu_fan_1", [0, 35, 60, 60]),
    series("cpu.effective_clock", [100, 200, 900, 300]),
    series("cpu.core.0.effective_clock", [0, 0, 5200, 100]),
    series("cpu.core.10.effective_clock", [10, 900, 0, 0]),
    series("cpu.core.2.effective_clock", [20, 30, 40, 50]),
  ],
  metric_summaries: [
    {
      key: "cpu.package.temp",
      unit: "C",
      display_label: "CPU 温度",
      category_label: "温度",
      latest_value: 60,
      min_value: 50,
      max_value: 62,
    },
  ],
  foreground_activity: [
    { app: "chrome.exe", title: "<b>哔哩哔哩</b>", start_at_utc: at(0), end_at_utc: at(3) },
    { app: "Code.exe", title: "PCUC", start_at_utc: at(3), end_at_utc: at(4) },
  ],
  anomaly_spans: [
    {
      id: "rise-1",
      start_at_utc: at(1),
      end_at_utc: at(2),
      device: "cpu",
      start_value: 51,
      peak_value: 62,
      peak_core_index: 0,
      peak_core_clock_mhz: 5200,
      foreground_app: "chrome.exe",
      foreground_title: "哔哩哔哩",
      usage_increases: [{ app: "chrome.exe", increase_percent: 120 }],
    },
  ],
};
