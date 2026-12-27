import type { CoreTuningEntry, CoreTuningReport, TemperatureRise, TimeRange } from "./api";
import { formatApp, formatDateTime, formatNumber } from "./format";

/** 探针每秒采样一次；满载不到一分钟不下结论。 */
const MIN_LOADED_SAMPLES = 60;
const OFFSET_STEP = 5;
const MAX_REPORTED_RISES = 5;

export type Verdict = "error" | "slow" | "untested" | "ok";

export interface CoreAssessment {
  verdict: Verdict;
  label: string;
  advice: string;
}

export function assessCore(core: CoreTuningEntry): CoreAssessment {
  const relaxed =
    core.bios_offset !== null && core.bios_offset < 0
      ? `${core.bios_offset} → ${Math.min(0, core.bios_offset + OFFSET_STEP)}`
      : null;
  if (core.hardware_error_count > 0) {
    return {
      verdict: "error",
      label: `报错 ${core.hardware_error_count} 次`,
      advice: relaxed ? `往回调：${relaxed}` : "先取消超频再测",
    };
  }
  if (core.clock_below_peers) {
    return {
      verdict: "slow",
      label: "频率偏低",
      advice: relaxed ? `可能降多了，试试 ${relaxed}` : "检查散热和功耗上限",
    };
  }
  if (core.loaded_sample_count < MIN_LOADED_SAMPLES) {
    return { verdict: "untested", label: "没测够", advice: "跑一次满载测试" };
  }
  return { verdict: "ok", label: "没发现问题", advice: "先不动" };
}

export interface Summary {
  verdict: Verdict;
  title: string;
  next: string;
}

export function summarize(report: CoreTuningReport): Summary {
  const withVerdict = (verdict: Verdict) =>
    report.cores.filter((core) => assessCore(core).verdict === verdict).map((core) => core.core_index);
  const errors = withVerdict("error");
  const slow = withVerdict("slow");
  const untested = withVerdict("untested");

  if (errors.length > 0) {
    return {
      verdict: "error",
      title: `核心 ${errors.join("、")} 报过硬件错误`,
      next: "先按下面的建议往回调，再重新测一次。",
    };
  }
  if (report.unassigned_hardware_error_count > 0) {
    return {
      verdict: "error",
      title: `有 ${report.unassigned_hardware_error_count} 条硬件错误，对不上具体核心`,
      next: "可能是内存或主板设备的问题，先检查内存超频，暂时不要继续降压。",
    };
  }
  if (slow.length > 0) {
    return {
      verdict: "slow",
      title: `核心 ${slow.join("、")} 满载时比同组慢`,
      next: "没有报错，但可能降压太多，频率反而上不去。",
    };
  }
  if (untested.length > 0) {
    return {
      verdict: "untested",
      title: untested.length === report.cores.length ? "还没有足够的满载数据" : `核心 ${untested.join("、")} 还没测够`,
      next: "跑一次 Cinebench R23 多核测试（10 分钟），再点“重新分析”。",
    };
  }
  return {
    verdict: "ok",
    title: `${report.cores.length} 个核心都没发现问题`,
    next: "没报错不等于稳定，单核和待机也可能出错。想再往下调，一次只降 3 到 5，然后重新测。",
  };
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
    return "没有读到 BIOS 偏移";
  }
  return report.profile.offsets_since_utc ? "偏移由程序自动读取" : "偏移为手动填写";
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
      assessCore(core).label,
    ].join(" | "),
  );
  const biggestRises = [...rises]
    .sort((a, b) => b.peak_value - b.start_value - (a.peak_value - a.start_value))
    .slice(0, MAX_REPORTED_RISES)
    .map((rise) => {
      const causes = (rise.usage_increases ?? [])
        .slice(0, 3)
        .map((item) => `${formatApp(item.app)} 多用 ${formatNumber(item.increase_percent / 100, 1)} 个核心`);
      return `- ${formatNumber(rise.start_value)} → ${formatNumber(rise.peak_value)} °C：${causes.join("，") || "原因不明"}`;
    });

  return [
    "请根据下面的数据，帮我调整 CPU 的逐核心降压（Curve Optimizer）。",
    "",
    `- CPU：${cpuName || "未知"}`,
    `- 数据时间：${formatDateTime(Date.parse(range.start_at_utc))} 到 ${formatDateTime(Date.parse(range.end_at_utc))}`,
    `- 偏移来源：${describeOffsetSource(report)}`,
    ...(report.profile.note ? [`- BIOS 备注：${report.profile.note}`] : []),
    `- 对不上具体核心的硬件错误：${report.unassigned_hardware_error_count} 条`,
    ...(change ? [`- 和之前的录制相比：${change}`] : []),
    "",
    "| 核心 | CCD | 偏移 | 满载采样数 | 同组一起满载频率 MHz | 最高频率 MHz | 最高温度 °C | 满载功耗 W | 满载 Vcore V | 硬件错误 | 程序判断 |",
    "|---|---|---|---|---|---|---|---|---|---|---|",
    ...rows.map((row) => `| ${row} |`),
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
    "请告诉我：哪些核心该往回调，哪些可以继续降，每个核心建议的下一个值，以及下一步该跑什么测试。数据不够就直接说。",
  ].join("\n");
}
