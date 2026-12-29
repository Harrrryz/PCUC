import { describe, expect, it } from "vitest";

import type { ChatMessage } from "./api";
import { buildFanCurveChart } from "./charts/fanCurve";
import { PALETTES } from "./charts/palette";
import { findFanPlan, listSteps } from "./chatSteps";

const call = (id: string, name: string, input: unknown): ChatMessage => ({
  role: "assistant",
  content: "",
  tool_calls: [{ id, function: { name, arguments: typeof input === "string" ? input : JSON.stringify(input) } }],
});
const result = (id: string, output: unknown): ChatMessage => ({
  role: "tool",
  tool_call_id: id,
  content: typeof output === "string" ? output : JSON.stringify(output),
});

describe("chat steps", () => {
  it("describes what the AI looked up and what it found", () => {
    const steps = listSteps([
      { role: "user", content: "?" },
      call("1", "simulate_fan_curve", { points: [{ temperature_c: 50, duty_percent: 40 }, { temperature_c: 75, duty_percent: 100 }] }),
      result("1", { actual: { surges_per_hour: 4.96 }, simulated: { surges_per_hour: 0 } }),
      call("2", "compare_related", { group_by: ["power", "busy_cores"], situation: "tests" }),
      result("2", { groups: [{}, {}] }),
      call("3", "query_database", { sql: "SELECT 1" }),
      result("3", { error: "no such column" }),
      call("4", "get_usage_profile", { hours: 3 }),
    ]);
    expect(steps).toEqual([
      { id: "1", title: "模拟风扇曲线 50°C 40%，75°C 100%", result: "突然加速每小时 5.0 → 0.0 次", state: "done" },
      { id: "2", title: "按功耗和忙的核心数对比温度（测试时）", result: "2 种情况", state: "done" },
      { id: "3", title: "查询数据库", detail: "SELECT 1", result: "no such column", state: "failed" },
      { id: "4", title: "统计平时的使用情况（最近 3 小时）", state: "running" },
    ]);
  });

  it("tolerates broken arguments, unknown tools and reused ids", () => {
    const steps = listSteps([
      call("1", "compare_related", "{broken"),
      result("1", "not json"),
      call("1", "something_new", {}),
      result("1", {}),
    ]);
    expect(steps.map((step) => [step.title, step.state])).toEqual([
      ["按对比温度", "done"],
      ["查询数据", "done"],
    ]);
  });

  it("draws only the curves the AI settled on, next to the current one", () => {
    const points = [{ temperature_c: 55, duty_percent: 40 }, { temperature_c: 75, duty_percent: 100 }];
    const output = { curve: points, current_curve: [{ temperature_c: 52, duty_percent: 40 }], usual_temperature_c: [51, 53] };
    const tried = [call("1", "simulate_fan_curve", { points }), result("1", output)];
    expect(findFanPlan(tried)).toBeNull();
    expect(findFanPlan([call("1", "show_fan_curve", { name: "安静" }), result("1", { error: "x" })])).toBeNull();

    const plan = findFanPlan([
      ...tried,
      call("2", "show_fan_curve", { name: "安静" }),
      result("2", output),
      call("3", "show_fan_curve", { name: "均衡" }),
      result("3", output),
    ])!;
    expect(plan.plans.map((item) => item.name)).toEqual(["安静", "均衡"]);
    const { series, xAxis } = buildFanCurveChart(plan, PALETTES.light) as any;
    expect(series.map((item: any) => item.name)).toEqual(["现在", "安静", "均衡"]);
    // 曲线两端以外保持不变，画到坐标轴边上。
    expect([xAxis.min, xAxis.max]).toEqual([45, 80]);
    expect(series[1].data).toEqual([[45, 40], [55, 40], [75, 100], [80, 100]]);
  });
});