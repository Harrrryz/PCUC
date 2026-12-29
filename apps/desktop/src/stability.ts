import type { CoreTuningEntry, StabilityCoreResult, StabilityStatus, TestPlan } from "./api";
import type { Summary, Verdict } from "./tuning";
import { formatSeconds } from "./format";
import { LIST_SEPARATOR, tr } from "./language";

/** 和录制器一致：两个核心之间停顿 5 秒。 */
const DELAY_SECONDS = 5;

export const DURATIONS = {
  quick: { label: tr("Quick", "快速"), multiSeconds: 300, coreSeconds: 120 },
  full: { label: tr("Full", "完整"), multiSeconds: 600, coreSeconds: 360 },
} as const;
export type Duration = keyof typeof DURATIONS;
export type Content = "both" | "multi" | "single";

type Core = Pick<CoreTuningEntry, "core_index" | "bios_offset">;

/** 当前偏移下还没有通过这个时长的核心：改过偏移、没测过或出过错。 */
export function findPendingCores(cores: Core[], results: StabilityCoreResult[], coreSeconds: number): number[] {
  const byCore = new Map(results.map((result) => [result.core_index, result]));
  return cores
    .filter(({ core_index, bios_offset }) => {
      const result = byCore.get(core_index);
      return !(result?.outcome === "passed" && result.bios_offset === bios_offset && result.seconds >= coreSeconds);
    })
    .map((core) => core.core_index);
}

export function buildPlan(content: Content, duration: Duration, cores: number[]): TestPlan {
  const { multiSeconds, coreSeconds } = DURATIONS[duration];
  return {
    multi_seconds: content === "single" ? null : multiSeconds,
    core_seconds: coreSeconds,
    cores: content === "multi" ? [] : cores,
  };
}

export const estimateSeconds = (plan: TestPlan) =>
  (plan.multi_seconds ?? 0) + plan.cores.length * (plan.core_seconds + DELAY_SECONDS);

/** 只说测到了什么，不说“稳定”。 */
export function describeResult(
  core: Core,
  result: StabilityCoreResult | undefined,
): { verdict: Verdict; label: string } {
  if (!result) {
    return { verdict: "untested", label: tr("Not tested", "没测过") };
  }
  if (result.bios_offset !== core.bios_offset) {
    return {
      verdict: "untested",
      label:
        core.bios_offset === null || result.bios_offset === null
          ? tr("CO unknown, can't match", "没读到 CO，对不上")
          : tr("CO changed, not retested", "CO 改过，没重测"),
    };
  }
  switch (result.outcome) {
    case "passed":
      return {
        verdict: "ok",
        label: tr(`No errors in ${formatSeconds(result.seconds)}`, `${formatSeconds(result.seconds)}没出错`),
      };
    case "error":
      return { verdict: "error", label: tr("Error", "出错") };
    case "crashed":
      return { verdict: "error", label: tr("Crashed", "死机") };
    case "low_load":
      return { verdict: "untested", label: tr("Not fully loaded, doesn't count", "没跑满，不算数") };
  }
}

/** 当前偏移下有核心没通过时，它比“没有硬件错误”更重要。 */
export function summarizeFailures(cores: Core[], results: StabilityCoreResult[]): Summary | null {
  const failed = cores.filter(
    (core) =>
      describeResult(
        core,
        results.find((result) => result.core_index === core.core_index),
      ).verdict === "error",
  );
  const names = failed.map((core) => core.core_index).join(LIST_SEPARATOR);
  return failed.length > 0
    ? { verdict: "error", title: tr(`Core ${names} failed the single-core test`, `核心 ${names} 没通过单核测试`) }
    : null;
}

/** 测完或正在测时不需要说明。 */
export function describeLastTest({ last_test }: StabilityStatus): string | null {
  switch (last_test?.status) {
    case "crashed":
      return last_test.crashed_core === null
        ? tr("The PC crashed or restarted during the last multi-core test.", "上次跑多核时电脑死机或意外重启了。")
        : tr(
            `The PC crashed or restarted while testing core ${last_test.crashed_core}.`,
            `上次测到核心 ${last_test.crashed_core} 时电脑死机或意外重启了。`,
          );
    case "failed":
      return `${tr("The last test didn't finish: ", "上次测试没有跑完：")}${last_test.message ?? tr("unknown cause", "原因不明")}`;
    case "interrupted":
      return tr(
        "The last test was interrupted. Results for finished cores were kept.",
        "上次测试被中断，已测完的核心保留了结果。",
      );
    default:
      return null;
  }
}

export function describeProgress({
  core,
  remaining_seconds,
}: {
  core: number | null;
  remaining_seconds: number;
}): string {
  const time = formatSeconds(Math.ceil(remaining_seconds / 60) * 60);
  const remaining =
    remaining_seconds < 60
      ? tr("less than 1 minute left", "不到 1 分钟")
      : tr(`about ${time} left`, `大约还剩 ${time}`);
  const target = core === null ? tr("all cores", "多核") : tr(`core ${core}`, `核心 ${core}`);
  return tr(`Testing ${target}, ${remaining}`, `正在测${target}，${remaining}`);
}
