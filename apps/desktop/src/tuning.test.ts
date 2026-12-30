import { describe, expect, it } from "vitest";

import type { CoreTuningReport } from "./api";
import { at, coreEntry, cpuLimits, reviewWindow } from "./test/fixtures";
import { buildAiReport, describeChange, describeCore, describeLimits, summarize } from "./tuning";

const report = (cores: CoreTuningReport["cores"], unassigned = 0): CoreTuningReport => ({
  loaded_threshold_percent: 80,
  cpu_limits: cpuLimits,
  profile: { note: "PBO", core_offsets: { 0: -25 }, offsets_since_utc: at(0) },
  cores,
  unassigned_hardware_error_count: unassigned,
});

describe("tuning results", () => {
  it("states what was measured without telling the user what to change", () => {
    expect(describeCore({ ...coreEntry, hardware_error_count: 2 })).toEqual({ verdict: "error", label: "报错 2 次" });
    expect(describeCore({ ...coreEntry, clock_below_peers: true }).verdict).toBe("slow");
    expect(describeCore({ ...coreEntry, loaded_sample_count: 59 }).verdict).toBe("untested");
    expect(describeCore({ ...coreEntry, loaded_sample_count: 59 }, true).verdict).toBe("ok");
    expect(describeCore(coreEntry)).toEqual({ verdict: "ok", label: "没有报错" });
  });

  it("puts the most urgent problem first", () => {
    const failing = { ...coreEntry, core_index: 3, hardware_error_count: 1 };
    const slow = { ...coreEntry, core_index: 5, clock_below_peers: true };
    expect(summarize(report([coreEntry, slow, failing])).title).toBe("核心 3 报过硬件错误");
    expect(summarize(report([coreEntry], 2)).title).toContain("对不上具体核心");
    expect(summarize(report([coreEntry, slow])).title).toBe("核心 5 满载时比同组慢");
    expect(summarize(report([{ ...coreEntry, loaded_sample_count: 0 }])).title).toBe("没有硬件错误，满载数据不足");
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

  it("explains which limit holds back all-core load", () => {
    const withLimits = (cpu_limits: Partial<typeof cpuLimits>) =>
      describeLimits({ ...report([coreEntry]), cpu_limits: { ...cpuLimits, ...cpu_limits } });
    expect(withLimits({})).toBe("满载受限于：功耗上限（PPT） 162 W（90% 的时间）");
    expect(withLimits({ limits: cpuLimits.limits.slice(1) })).toContain("最接近温度上限：平均 80 / 95 °C");
    expect(withLimits({ loaded_sample_count: 3 })).toContain("全核满载数据不足");
    expect(withLimits({ loaded_sample_count: 0, limits: [], max_clock_mhz: null })).toBeNull();
  });

  it("writes a report for AI without window titles", () => {
    const text = buildAiReport({
      cpuName: "Ryzen",
      range: reviewWindow.bounds,
      report: report([coreEntry]),
      change: null,
      rises: [...reviewWindow.anomaly_spans, { ...reviewWindow.anomaly_spans[0], device: "gpu", start_value: 30 }],
    });
    expect(text).toContain("CPU：Ryzen");
    expect(text).toContain("| 0 | CCD0 | -25 | 600 |");
    expect(text).toContain("51 → 62 °C：chrome 多用 1.2 个核心");
    expect(text).not.toContain("30 → 62 °C");
    expect(text).toContain("功耗上限（PPT）：162 W；全核满载平均 161.0，最高 162.0，90% 的时间碰到");
    expect(text).not.toContain("哔哩哔哩");
  });
});
