import type { CoreTuningEntry, CpuLimitReport, ReviewWindow } from "../api";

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

export const reviewWindow: ReviewWindow = {
  bounds: { start_at_utc: at(0), end_at_utc: at(4) },
  metric_series: [
    series("cpu.package.temp", [50, 51, 62, 60]),
    series("gpu.core.temp", [40, 41, 41, 42]),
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
