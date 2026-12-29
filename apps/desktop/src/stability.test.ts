import { describe, expect, it } from "vitest";

import type { StabilityCoreResult } from "./api";
import { buildPlan, describeLastTest, describeProgress, describeResult, estimateSeconds, findPendingCores, summarizeFailures } from "./stability";
import { stability } from "./test/fixtures";

const core = { core_index: 6, bios_offset: -30 };
const passed: StabilityCoreResult = {
  core_index: 6,
  bios_offset: -30,
  seconds: 120,
  outcome: "passed",
  message: null,
  tested_at_utc: "",
};

describe("stability test", () => {
  it("retests cores whose offset changed, that failed, or were tested too briefly", () => {
    const pending = (result: StabilityCoreResult[], seconds = 120) => findPendingCores([core], result, seconds);
    expect(pending([passed])).toEqual([]);
    expect(pending([])).toEqual([6]);
    expect(pending([passed], 360)).toEqual([6]);
    expect(pending([{ ...passed, bios_offset: -25 }])).toEqual([6]);
    expect(pending([{ ...passed, outcome: "error" }])).toEqual([6]);
  });

  it("estimates the whole run", () => {
    const cores = Array.from({ length: 12 }, (_, index) => index);
    expect(estimateSeconds(buildPlan("both", "quick", cores)) / 60).toBe(30);
    expect(estimateSeconds(buildPlan("both", "full", cores)) / 60).toBe(83);
    expect(buildPlan("multi", "quick", cores)).toEqual({ multi_seconds: 300, core_seconds: 120, cores: [] });
    expect(buildPlan("single", "quick", cores).multi_seconds).toBeNull();
  });

  it("states what was measured without promising stability", () => {
    expect(describeResult(core, passed)).toEqual({ verdict: "ok", label: "2 分没出错" });
    expect(describeResult(core, undefined).label).toBe("没测过");
    expect(describeResult(core, { ...passed, outcome: "crashed" })).toEqual({ verdict: "error", label: "死机" });
    expect(describeResult({ ...core, bios_offset: -25 }, passed).label).toBe("CO 改过，没重测");
    expect(describeResult({ ...core, bios_offset: null }, passed).label).toBe("没读到 CO，对不上");
    expect(summarizeFailures([core], [passed])).toBeNull();
    expect(summarizeFailures([core], [{ ...passed, outcome: "error" }])?.title).toBe("核心 6 没通过单核测试");
  });

  it("explains progress and unfinished tests", () => {
    expect(describeProgress({ core: null, remaining_seconds: 1_790 })).toBe("正在测多核，大约还剩 30 分");
    expect(describeProgress({ core: 6, remaining_seconds: 20 })).toBe("正在测核心 6，不到 1 分钟");
    expect(describeLastTest(stability)).toBeNull();
    expect(
      describeLastTest({ ...stability, last_test: { status: "crashed", message: null, crashed_core: null } }),
    ).toBe("上次跑多核时电脑死机或意外重启了。");
  });
});