import type { CoreTuningEntry, CoreTuningReport, LimitUsage, TemperatureRise, TimeRange } from "./api";
import { showsOffsets } from "./analysis";
import { formatApp, formatCoreGroup, formatDateTime, formatNumber } from "./format";
import { CLAUSE_SEPARATOR, LIST_SEPARATOR, plural, tr } from "./language";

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
    return {
      verdict: "error",
      label: tr(plural(core.hardware_error_count, "error"), `报错 ${core.hardware_error_count} 次`),
    };
  }
  if (core.clock_below_peers) {
    return { verdict: "slow", label: tr("Slower than its group", "比同组慢") };
  }
  if (core.loaded_sample_count < MIN_LOADED_SAMPLES && !hasPassedTest) {
    return { verdict: "untested", label: tr("Not enough full-load data", "满载数据不足") };
  }
  return { verdict: "ok", label: tr("No errors", "没有报错") };
}

export interface Summary {
  verdict: Verdict;
  title: string;
}

export function summarize(
  report: CoreTuningReport,
  hasPassedTest: (core: CoreTuningEntry) => boolean = () => false,
): Summary {
  const withVerdict = (verdict: Verdict) =>
    report.cores
      .filter((core) => describeCore(core, hasPassedTest(core)).verdict === verdict)
      .map((core) => core.core_index);
  const errors = withVerdict("error");
  const slow = withVerdict("slow");
  const unassigned = report.unassigned_hardware_error_count;
  const untested = withVerdict("untested");

  if (errors.length > 0) {
    return {
      verdict: "error",
      title: tr(`Hardware errors on core ${errors.join(", ")}`, `核心 ${errors.join("、")} 报过硬件错误`),
    };
  }
  if (unassigned > 0) {
    return {
      verdict: "error",
      title: tr(
        `${plural(unassigned, "hardware error")} not tied to a specific core`,
        `有 ${unassigned} 条硬件错误，对不上具体核心`,
      ),
    };
  }
  if (slow.length > 0) {
    return {
      verdict: "slow",
      title: tr(
        `Core ${slow.join(", ")} slower than its group under full load`,
        `核心 ${slow.join("、")} 满载时比同组慢`,
      ),
    };
  }
  if (untested.length > 0) {
    return {
      verdict: "untested",
      title: tr("No hardware errors, not enough full-load data", "没有硬件错误，满载数据不足"),
    };
  }
  return { verdict: "ok", title: tr("No hardware errors", "没有硬件错误") };
}

export const LIMITS: Record<LimitUsage["kind"], { name: string; unit: string }> = {
  ppt: { name: tr("Power limit (PPT)", "功耗上限（PPT）"), unit: "W" },
  tdc: { name: tr("Sustained current limit (TDC)", "持续电流上限（TDC）"), unit: "A" },
  edc: { name: tr("Peak current limit (EDC)", "瞬时电流上限（EDC）"), unit: "A" },
  pl1: { name: tr("Sustained power limit (PL1)", "持续功耗上限（PL1）"), unit: "W" },
  pl2: { name: tr("Short-term power limit (PL2)", "短时功耗上限（PL2）"), unit: "W" },
  temperature: { name: tr("Temperature limit", "温度上限"), unit: "°C" },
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
    return tr("Not enough all-core load data", "全核满载数据不足");
  }
  const reached = limits.filter((item) => item.reached_percent >= HELD_BACK_PERCENT);
  if (reached.length > 0) {
    const names = reached.map(
      (item) =>
        `${LIMITS[item.kind].name} ${formatNumber(item.limit)} ${LIMITS[item.kind].unit}${tr(` (${formatNumber(item.reached_percent)}% of the time)`, `（${formatNumber(item.reached_percent)}% 的时间）`)}`,
    );
    return tr("Full load is held back by: ", "满载受限于：") + names.join(LIST_SEPARATOR);
  }
  const closest = limits.reduce((left, right) =>
    left.loaded_average / left.limit >= right.loaded_average / right.limit ? left : right,
  );
  const { name, unit } = LIMITS[closest.kind];
  const reading = `${formatNumber(closest.loaded_average)} / ${formatNumber(closest.limit)} ${unit}`;
  return tr(
    `Full load stays below every limit. Closest: ${name}, average ${reading}`,
    `满载未达上限，最接近${name}：平均 ${reading}`,
  );
}

function listLimits({ cpu_limits }: CoreTuningReport): string[] {
  const { limits, loaded_sample_count, max_clock_mhz } = cpu_limits;
  return [
    ...(max_clock_mhz === null
      ? []
      : [`- ${tr("Highest clock the CPU allows: ", "CPU 允许的最高频率：")}${formatNumber(max_clock_mhz)} MHz`]),
    ...limits.map((item) => {
      const { name, unit } = LIMITS[item.kind];
      const [limit, mean, highest, reached] = [
        formatNumber(item.limit),
        formatNumber(item.loaded_average, 1),
        formatNumber(item.loaded_max, 1),
        formatNumber(item.reached_percent),
      ];
      return tr(
        `- ${name}: ${limit} ${unit}; under all-core load average ${mean}, highest ${highest}, at the limit ${reached}% of the time`,
        `- ${name}：${limit} ${unit}；全核满载平均 ${mean}，最高 ${highest}，${reached}% 的时间碰到`,
      );
    }),
    limits.length > 0
      ? tr(
          `- Based on ${loaded_sample_count} seconds of all-core load`,
          `- 以上统计了 ${loaded_sample_count} 秒全核满载`,
        )
      : tr("- No limit data under all-core load", "- 没有全核满载时的上限数据"),
  ];
}

/** 占满一个线程算 100%，换算成多用了几个核心。 */
export function describeExtraCores(percent: number): string {
  const cores = formatNumber(percent / 100, 1);
  return tr(`used ${cores} more cores`, `多用 ${cores} 个核心`);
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
    return tr("Can't compare: both need all-core load data.", "两边没有都跑过全核满载，无法对比。");
  }
  return [
    `${tr("All-core clock, average", "全核满载频率平均")} ${signed(clock)} MHz`,
    ...(power === null ? [] : [`${tr("power per core, average", "每核功耗平均")} ${signed(power, 1)} W`]),
  ].join(CLAUSE_SEPARATOR);
}

export function describeOffsetSource(report: CoreTuningReport): string {
  if (Object.keys(report.profile.core_offsets).length === 0) {
    return tr("No CO values available", "没有读到 CO 值");
  }
  return report.profile.offsets_since_utc
    ? tr("CO values read automatically", "自动读取 CO 值")
    : tr("CO values entered manually", "手动填写 CO 值");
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
  const hasOffsets = showsOffsets(cpuName, report.cores);
  const columns: Array<[string, (core: CoreTuningEntry) => string | number]> = [
    [tr("Core", "核心"), (core) => core.core_index],
    [tr("Group", "分组"), (core) => formatCoreGroup(core) || "–"],
    ...(hasOffsets
      ? ([[tr("CO", "CO 降压"), (core) => core.bios_offset ?? tr("Unknown", "未知")]] as Array<
          [string, (core: CoreTuningEntry) => string | number]
        >)
      : []),
    [tr("Full-load samples", "满载采样数"), (core) => core.loaded_sample_count],
    [tr("Clock with its group loaded MHz", "同组一起满载频率 MHz"), (core) => formatNumber(core.shared_load_clock_mhz)],
    [tr("Max clock MHz", "最高频率 MHz"), (core) => formatNumber(core.max_effective_clock_mhz)],
    [tr("Max temperature °C", "最高温度 °C"), (core) => formatNumber(core.max_temperature_c, 1)],
    [tr("Full-load power W", "满载功耗 W"), (core) => formatNumber(core.loaded_power_watts, 1)],
    [tr("Full-load Vcore V", "满载 Vcore V"), (core) => formatNumber(core.loaded_board_vcore_volts, 3)],
    [tr("Hardware errors", "硬件错误"), (core) => core.hardware_error_count],
    [tr("App's verdict", "程序判断"), (core) => describeCore(core).label],
  ];
  const row = (values: Array<string | number>) => `| ${values.join(" | ")} |`;
  const biggestRises = rises
    .filter((rise) => rise.device === "cpu")
    .sort((a, b) => b.peak_value - b.start_value - (a.peak_value - a.start_value))
    .slice(0, MAX_REPORTED_RISES)
    .map((rise) => {
      const causes = (rise.usage_increases ?? [])
        .slice(0, 3)
        .map((item) => `${formatApp(item.app)} ${describeExtraCores(item.increase_percent)}`);
      return `- ${formatNumber(rise.start_value)} → ${formatNumber(rise.peak_value)} °C${tr(": ", "：")}${causes.join(CLAUSE_SEPARATOR) || tr("unknown cause", "原因不明")}`;
    });

  return [
    hasOffsets
      ? tr(
          "Using the data below, help me tune my CPU's per-core undervolt (Curve Optimizer) and PBO power limits.",
          "请根据下面的数据，帮我调整 CPU 的逐核心降压（Curve Optimizer）和 PBO 功耗限制。",
        )
      : tr(
          "Using the data below, help me tune my CPU's power limits (PL1, PL2) and voltage.",
          "请根据下面的数据，帮我调整 CPU 的功耗上限（PL1、PL2）和电压。",
        ),
    "",
    `- CPU${tr(": ", "：")}${cpuName || tr("Unknown", "未知")}`,
    `- ${tr("Data from: ", "数据时间：")}${formatDateTime(Date.parse(range.start_at_utc))} ${tr("to", "到")} ${formatDateTime(Date.parse(range.end_at_utc))}`,
    ...(hasOffsets ? [`- ${tr("CO values: ", "CO 值来源：")}${describeOffsetSource(report)}`] : []),
    ...(report.profile.note ? [`- ${tr("BIOS notes: ", "BIOS 备注：")}${report.profile.note}`] : []),
    `- ${tr("Hardware errors not tied to a core: ", "对不上具体核心的硬件错误：")}${report.unassigned_hardware_error_count}${tr("", " 条")}`,
    ...(change ? [`- ${tr("Compared with the earlier recording: ", "和之前的录制相比：")}${change}`] : []),
    "",
    row(columns.map(([name]) => name)),
    row(columns.map(() => "---")),
    ...report.cores.map((core) => row(columns.map(([, read]) => read(core)))),
    "",
    tr("Power, current and temperature limits:", "功耗、电流和温度上限："),
    ...listLimits(report),
    "",
    tr("Largest temperature rises:", "升温最多的几次："),
    ...(biggestRises.length > 0 ? biggestRises : [tr("- No rapid rises", "- 没有快速升温")]),
    "",
    tr("Notes:", "说明："),
    tr(
      `- Sampled once a second. “Full load” means a core was active at least ${report.loaded_threshold_percent}% of the time. Clocks are effective clocks.`,
      `- 每秒采样一次，“满载”指核心活跃占比在 ${report.loaded_threshold_percent}% 以上。频率是有效频率。`,
    ),
    tr(
      "- Vcore is shared by all cores, so it can't be used to compare single cores.",
      "- Vcore 由所有核心共用，不能用来比较单个核心。",
    ),
    tr(
      "- Cores are numbered from 0 without gaps. BIOS numbering may skip some, so check before changing anything.",
      "- 核心编号从 0 开始连续排列，BIOS 里的编号可能会跳号，改之前要先核对。",
    ),
    tr(
      "- No hardware errors doesn't mean it is stable. The data may not cover single-core load and idle.",
      "- 没有硬件错误不代表稳定，数据里可能没有覆盖单核和待机的情况。",
    ),
    "",
    ...(hasOffsets
      ? []
      : [
          tr(
            "- On this CPU, effective clocks are estimated from the clock and the usage.",
            "- 这颗 CPU 的有效频率是用当前频率和占用估算的。",
          ),
        ]),
    hasOffsets
      ? tr(
          "Please tell me which cores to back off, which can go lower, the next value to try for each core, whether to change PPT, TDC or EDC, and which test to run next. If there isn't enough data, say so.",
          "请告诉我：哪些核心该往回调，哪些可以继续降，每个核心建议的下一个值，PPT、TDC、EDC 要不要改，以及下一步该跑什么测试。数据不够就直接说。",
        )
      : tr(
          "Please tell me whether to change PL1, PL2 or the voltage, by how much, and which test to run next. If there isn't enough data, say so.",
          "请告诉我：PL1、PL2 和电压要不要改、改多少，以及下一步该跑什么测试。数据不够就直接说。",
        ),
  ].join("\n");
}
