import type { CoreTuningEntry, CoreTuningReport, LimitUsage, TemperatureRise, TimeRange } from "./api";
import { formatApp, formatDateTime, formatNumber } from "./format";

/** 探针每秒采样一次；满载不到一分钟不算测过。 */
const MIN_LOADED_SAMPLES = 60;
const MAX_REPORTED_RISES = 5;

export type Verdict = "error" | "slow" | "untested" | "ok";

export interface CoreResult {
  verdict: Verdict;
  label: string;
}

/** 只陈述测到的结果；怎么调由用户决定。 */
export function describeCore(core: CoreTuningEntry, hasPassedTest = false): CoreResult {
  if (core.hardware_error_count > 0) {
    return { verdict: "error", label: `报错 ${core.hardware_error_count} 次` };
  }
  if (core.clock_below_peers) {
    return { verdict: "slow", label: "比同组慢" };
  }
  if (core.loaded_sample_count < MIN_LOADED_SAMPLES && !hasPassedTest) {
    return { verdict: "untested", label: "满载数据不足" };
  }
  return { verdict: "ok", label: "没有报错" };
}

export interface Summary {
  verdict: Verdict;
  title: string;
}

export function summarize(report: CoreTuningReport, hasPassedTest: (core: CoreTuningEntry) => boolean = () => false): Summary {
  const withVerdict = (verdict: Verdict) =>
    report.cores.filter((core) => describeCore(core, hasPassedTest(core)).verdict === verdict).map((core) => core.core_index);
  const errors = withVerdict("error");
  const slow = withVerdict("slow");
  const untested = withVerdict("untested");

  if (errors.length > 0) {
    return { verdict: "error", title: `核心 ${errors.join("、")} 报过硬件错误` };
  }
  if (report.unassigned_hardware_error_count > 0) {
    return {
      verdict: "error",
      title: `有 ${report.unassigned_hardware_error_count} 条硬件错误，对不上具体核心`,
    };
  }
  if (slow.length > 0) {
    return { verdict: "slow", title: `核心 ${slow.join("、")} 满载时比同组慢` };
  }
  if (untested.length > 0) {
    return { verdict: "untested", title: "没有硬件错误，满载数据不足" };
  }
  return { verdict: "ok", title: "没有硬件错误" };
}

export const LIMITS: Record<LimitUsage["kind"], { name: string; unit: string }> = {
  ppt: { name: "功耗上限（PPT）", unit: "W" },
  tdc: { name: "持续电流上限（TDC）", unit: "A" },
  edc: { name: "瞬时电流上限（EDC）", unit: "A" },
  temperature: { name: "温度上限", unit: "°C" },
};
const MIN_LIMIT_SAMPLES = 20;
/** 碰到上限的时间超过这个比例，才算被它限制。 */
const HELD_BACK_PERCENT = 50;

/** 没有读到上限时为空，例如旧录制。 */
export function describeLimits({ cpu_limits }: CoreTuningReport): string | null {
  const { limits, loaded_sample_count, max_clock_mhz } = cpu_limits;
  if (limits.length === 0 && max_clock_mhz === null) {
    return null;
  }
  if (loaded_sample_count < MIN_LIMIT_SAMPLES) {
    return "全核满载数据不足";
  }
  const reached = limits.filter((item) => item.reached_percent >= HELD_BACK_PERCENT);
  if (reached.length > 0) {
    const names = reached.map(
      (item) =>
        `${LIMITS[item.kind].name} ${formatNumber(item.limit)} ${LIMITS[item.kind].unit}（${formatNumber(item.reached_percent)}% 的时间）`,
    );
    return `满载受限于：${names.join("、")}`;
  }
  const closest = limits.reduce((left, right) =>
    left.loaded_average / left.limit >= right.loaded_average / right.limit ? left : right,
  );
  const { name, unit } = LIMITS[closest.kind];
  return `满载未达上限，最接近${name}：平均 ${formatNumber(closest.loaded_average)} / ${formatNumber(closest.limit)} ${unit}`;
}

function listLimits({ cpu_limits }: CoreTuningReport): string[] {
  const { limits, loaded_sample_count, max_clock_mhz } = cpu_limits;
  return [
    ...(max_clock_mhz === null ? [] : [`- CPU 允许的最高频率：${formatNumber(max_clock_mhz)} MHz`]),
    ...limits.map((item) => {
      const { name, unit } = LIMITS[item.kind];
      return `- ${name}：${formatNumber(item.limit)} ${unit}；全核满载平均 ${formatNumber(item.loaded_average, 1)}，最高 ${formatNumber(item.loaded_max, 1)}，${formatNumber(item.reached_percent)}% 的时间碰到`;
    }),
    limits.length > 0 ? `- 以上统计了 ${loaded_sample_count} 秒全核满载` : "- 没有全核满载时的上限数据",
  ];
}

const average = (values: number[]) => values.reduce((sum, value) => sum + value, 0) / values.length;

const signed = (value: number, digits = 0) => `${value >= 0 ? "+" : "−"}${formatNumber(Math.abs(value), digits)}`;

/** 两边都有数据的核心才参与对比。 */
export function describeChange(base: CoreTuningReport, target: CoreTuningReport): string {
  const before = new Map(base.cores.map((core) => [core.core_index, core]));
  const change = (read: (core: CoreTuningEntry) => number | null) => {
    const deltas = target.cores.flatMap((core) => {
      const other = before.get(core.core_index);
      const from = other ? read(other) : null;
      const to = read(core);
      return from === null || to === null ? [] : [to - from];
    });
    return deltas.length > 0 ? average(deltas) : null;
  };
  const clock = change((core) => core.shared_load_clock_mhz);
  const power = change((core) => (core.shared_load_clock_mhz === null ? null : core.loaded_power_watts));
  if (clock === null) {
    return "两边没有都跑过全核满载，无法对比。";
  }
  return [
    `全核满载频率平均 ${signed(clock)} MHz`,
    ...(power === null ? [] : [`每核功耗平均 ${signed(power, 1)} W`]),
  ].join("，");
}

export function describeOffsetSource(report: CoreTuningReport): string {
  if (Object.keys(report.profile.core_offsets).length === 0) {
    return "没有读到 CO 值";
  }
  return report.profile.offsets_since_utc ? "自动读取 CO 值" : "手动填写 CO 值";
}

/** 供 AI 分析的文字报告；不包含窗口标题。 */
export function buildAiReport({
  cpuName,
  range,
  report,
  change,
  rises,
}: {
  cpuName: string;
  range: TimeRange;
  report: CoreTuningReport;
  change: string | null;
  rises: TemperatureRise[];
}): string {
  const rows = report.cores.map((core) =>
    [
      core.core_index,
      core.ccd_index ?? "–",
      core.bios_offset ?? "未知",
      core.loaded_sample_count,
      formatNumber(core.shared_load_clock_mhz),
      formatNumber(core.max_effective_clock_mhz),
      formatNumber(core.max_temperature_c, 1),
      formatNumber(core.loaded_power_watts, 1),
      formatNumber(core.loaded_board_vcore_volts, 3),
      core.hardware_error_count,
      describeCore(core).label,
    ].join(" | "),
  );
  const biggestRises = rises
    .filter((rise) => rise.device === "cpu")
    .sort((a, b) => b.peak_value - b.start_value - (a.peak_value - a.start_value))
    .slice(0, MAX_REPORTED_RISES)
    .map((rise) => {
      const causes = (rise.usage_increases ?? [])
        .slice(0, 3)
        .map((item) => `${formatApp(item.app)} 多用 ${formatNumber(item.increase_percent / 100, 1)} 个核心`);
      return `- ${formatNumber(rise.start_value)} → ${formatNumber(rise.peak_value)} °C：${causes.join("，") || "原因不明"}`;
    });

  return [
    "请根据下面的数据，帮我调整 CPU 的逐核心降压（Curve Optimizer）和 PBO 功耗限制。",
    "",
    `- CPU：${cpuName || "未知"}`,
    `- 数据时间：${formatDateTime(Date.parse(range.start_at_utc))} 到 ${formatDateTime(Date.parse(range.end_at_utc))}`,
    `- CO 值来源：${describeOffsetSource(report)}`,
    ...(report.profile.note ? [`- BIOS 备注：${report.profile.note}`] : []),
    `- 对不上具体核心的硬件错误：${report.unassigned_hardware_error_count} 条`,
    ...(change ? [`- 和之前的录制相比：${change}`] : []),
    "",
    "| 核心 | CCD | CO 降压 | 满载采样数 | 同组一起满载频率 MHz | 最高频率 MHz | 最高温度 °C | 满载功耗 W | 满载 Vcore V | 硬件错误 | 程序判断 |",
    "|---|---|---|---|---|---|---|---|---|---|---|",
    ...rows.map((row) => `| ${row} |`),
    "",
    "功耗、电流和温度上限：",
    ...listLimits(report),
    "",
    "升温最多的几次：",
    ...(biggestRises.length > 0 ? biggestRises : ["- 没有快速升温"]),
    "",
    "说明：",
    `- 每秒采样一次，“满载”指核心活跃占比在 ${report.loaded_threshold_percent}% 以上。频率是有效频率。`,
    "- Vcore 由所有核心共用，不能用来比较单个核心。",
    "- 核心编号从 0 开始连续排列，BIOS 里的编号可能会跳号，改之前要先核对。",
    "- 没有硬件错误不代表稳定，数据里可能没有覆盖单核和待机的情况。",
    "",
    "请告诉我：哪些核心该往回调，哪些可以继续降，每个核心建议的下一个值，PPT、TDC、EDC 要不要改，以及下一步该跑什么测试。数据不够就直接说。",
  ].join("\n");
}
