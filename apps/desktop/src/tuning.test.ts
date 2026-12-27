import { describe, expect, it } from "vitest";

import type { CoreTuningReport } from "./api";
import { at, coreEntry, reviewWindow } from "./test/fixtures";
import { assessCore, buildAiReport, describeChange, summarize } from "./tuning";

const report = (cores: CoreTuningReport["cores"], unassigned = 0): CoreTuningReport => ({
  loaded_threshold_percent: 80,
  profile: { note: "PBO", core_offsets: { 0: -25 }, offsets_since_utc: at(0) },
  cores,
  unassigned_hardware_error_count: unassigned,
});

describe("tuning advice", () => {
  it("moves failing cores back towards zero without going past it", () => {
    expect(assessCore({ ...coreEntry, hardware_error_count: 2 }).advice).toBe("往回调：-25 → -20");
    expect(assessCore({ ...coreEntry, hardware_error_count: 1, bios_offset: -3 }).advice).toBe("往回调：-3 → 0");
    expect(assessCore({ ...coreEntry, hardware_error_count: 1, bios_offset: null }).advice).toBe("先取消超频再测");
    expect(assessCore({ ...coreEntry, clock_below_peers: true }).verdict).toBe("slow");
  });

  it("does not call a core fine without enough load", () => {
    expect(assessCore({ ...coreEntry, loaded_sample_count: 59 }).verdict).toBe("untested");
    expect(assessCore(coreEntry).verdict).toBe("ok");
  });

  it("puts the most urgent problem first", () => {
    const failing = { ...coreEntry, core_index: 3, hardware_error_count: 1 };
    const slow = { ...coreEntry, core_index: 5, clock_below_peers: true };
    expect(summarize(report([coreEntry, slow, failing])).title).toBe("核心 3 报过硬件错误");
    expect(summarize(report([coreEntry], 2)).title).toContain("对不上具体核心");
    expect(summarize(report([coreEntry, slow])).title).toBe("核心 5 满载时比同组慢");
    expect(summarize(report([{ ...coreEntry, loaded_sample_count: 0 }])).title).toBe("还没有足够的满载数据");
    expect(summarize(report([coreEntry])).verdict).toBe("ok");
  });

  it("compares only cores measured on both sides", () => {
    const faster = { ...coreEntry, shared_load_clock_mhz: 5250, loaded_power_watts: 8 };
    const unmeasured = { ...coreEntry, core_index: 1, shared_load_clock_mhz: null };
    expect(describeChange(report([coreEntry, unmeasured]), report([faster, { ...unmeasured }]))).toBe(
      "全核满载频率平均 +50 MHz，每核功耗平均 −2.0 W",
    );
    expect(describeChange(report([unmeasured]), report([faster]))).toContain("无法对比");
  });

  it("writes a report for AI without window titles", () => {
    const text = buildAiReport({
      cpuName: "Ryzen",
      range: reviewWindow.bounds,
      report: report([coreEntry]),
      change: null,
      rises: reviewWindow.anomaly_spans,
    });
    expect(text).toContain("CPU：Ryzen");
    expect(text).toContain("| 0 | 0 | -25 | 600 |");
    expect(text).toContain("51 → 62 °C：chrome 多用 1.2 个核心");
    expect(text).not.toContain("哔哩哔哩");
  });
});
