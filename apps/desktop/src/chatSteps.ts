import type { ChatMessage } from "./api";
import { formatApp, formatNumber } from "./format";

/** AI 查询数据的一步。 */
export interface ChatStep {
  id: string;
  title: string;
  /** 查到了什么；没有特别要说的就为空。 */
  result?: string;
  /** 完整的查询语句，鼠标停留时显示。 */
  detail?: string;
  state: "running" | "done" | "failed";
}

interface ToolCall {
  id: string;
  function: { name: string; arguments: string };
}

type Fields = Record<string, any>;

const DIMENSIONS: Record<string, string> = {
  busy_cores: "忙的核心数",
  power: "功耗",
  fan_duty: "风扇",
  highest_clock: "频率",
  foreground_app: "使用的软件",
  gpu_power: "显卡功耗",
};
const CONTENTS: Record<string, string> = { both: "多核和单核", multi: "多核", single: "单核" };

/** 内容由 AI 或旧版本产生，格式不对时当作没有。 */
function parse(text: string | null): Fields {
  try {
    const value: unknown = JSON.parse(text || "{}");
    return typeof value === "object" && value !== null ? value : {};
  } catch {
    return {};
  }
}

function scope({ recording_id, hours }: Fields): string {
  return recording_id ? "（一条录制）" : hours ? `（最近 ${formatNumber(hours, hours < 1 ? 1 : 0)} 小时）` : "";
}

function describeCall(name: string, input: Fields): string {
  switch (name) {
    case "get_overview":
      return "查看电脑概况";
    case "get_cores":
      return `查看每个核心${scope(input)}`;
    case "get_analysis":
      return `统计频率、电压和温度${scope(input)}`;
    case "get_fans":
      return `查看风扇和温度的关系${scope(input)}`;
    case "get_temperature_rises":
      return `找突然升温的时刻${scope(input)}`;
    case "get_usage_profile":
      return `统计平时的使用情况${scope(input)}`;
    case "get_derived_signals":
      return `综合分析频率、功耗和升温${scope(input)}`;
    case "compare_related": {
      const dimensions = Array.isArray(input.group_by) ? input.group_by : [];
      const names = dimensions.map((item) => DIMENSIONS[item] ?? item).join("和");
      return `按${names}对比温度${input.situation === "tests" ? "（测试时）" : scope(input)}`;
    }
    case "show_fan_curve":
      return `画出风扇曲线${input.name ? `“${input.name}”` : ""}`;
    case "simulate_fan_curve": {
      const points = Array.isArray(input.points) ? input.points : [];
      return `模拟风扇曲线 ${points.map((point) => `${point.temperature_c}°C ${point.duty_percent}%`).join("，")}`;
    }
    case "get_database_structure":
      return "查看数据库结构";
    case "query_database":
      return "查询数据库";
    case "start_test":
      return `开始${CONTENTS[input.content] ?? ""}测试`;
    case "stop_test":
      return "停止测试";
    default:
      return "查询数据";
  }
}

function describeResult(name: string, output: Fields): string | undefined {
  switch (name) {
    case "get_overview": {
      const passed = (output.single_core_tests ?? []).filter((core: Fields) => core.outcome === "passed").length;
      return passed > 0 ? `${passed} 个核心通过了单核测试` : undefined;
    }
    case "get_temperature_rises":
      return output.count === undefined ? undefined : `${output.count} 次`;
    case "get_usage_profile": {
      const idle = output.load_bands?.find((band: Fields) => band.load === "idle");
      return [
        idle && `${formatNumber(idle.share_percent)}% 的时间空闲`,
        output.temperature_spikes && `每小时突然升温 ${formatNumber(output.temperature_spikes.per_hour)} 次`,
      ]
        .filter(Boolean)
        .join("，");
    }
    case "simulate_fan_curve":
      return output.simulated
        ? `突然加速每小时 ${formatNumber(output.actual?.surges_per_hour, 1)} → ${formatNumber(output.simulated.surges_per_hour, 1)} 次`
        : undefined;
    case "compare_related":
      return output.groups && `${output.groups.length} 种情况`;
    case "query_database":
      return output.rows && `${output.rows.length} 行`;
    case "get_analysis": {
      const app = output.foreground_apps?.[0]?.app;
      return app && `用得最久的是 ${formatApp(app)}`;
    }
    default:
      return undefined;
  }
}

/** 从原始消息里整理出步骤；还没有结果的就是正在进行。 */
export function listSteps(messages: ChatMessage[]): ChatStep[] {
  const steps: ChatStep[] = [];
  const names = new Map<string, string>();
  for (const message of messages) {
    if (message.role === "assistant" && Array.isArray(message.tool_calls)) {
      for (const call of message.tool_calls as ToolCall[]) {
        const input = parse(call.function?.arguments ?? null);
        names.set(call.id, call.function?.name ?? "");
        steps.push({
          id: call.id,
          title: describeCall(call.function?.name ?? "", input),
          ...(typeof input.sql === "string" ? { detail: input.sql } : {}),
          state: "running",
        });
      }
    } else if (message.role === "tool") {
      // 有的服务会重复使用编号，取最近一个还没有结果的。
      const step = steps.filter((item) => item.id === message.tool_call_id && item.state === "running").pop();
      if (step) {
        const output = parse(message.content);
        const isFailed = typeof output.error === "string";
        step.state = isFailed ? "failed" : "done";
        step.result = isFailed ? output.error : describeResult(names.get(step.id) ?? "", output) || undefined;
      }
    }
  }
  return steps;
}

export interface CurvePoint {
  temperature_c: number;
  duty_percent: number;
}

/** AI 最终推荐的风扇曲线，以及现在的情况。 */
export interface FanPlan {
  plans: Array<{ name: string; points: CurvePoint[] }>;
  current: CurvePoint[];
  usual: [number, number];
}

const MAX_PLANS = 2;

/** 没有推荐曲线时返回 null。同名的方案以最后一次为准。 */
export function findFanPlan(messages: ChatMessage[]): FanPlan | null {
  const inputs = new Map<string, Fields>();
  const plans = new Map<string, CurvePoint[]>();
  let latest: Fields | null = null;
  for (const message of messages) {
    if (message.role === "assistant" && Array.isArray(message.tool_calls)) {
      for (const call of message.tool_calls as ToolCall[]) {
        if (call.function?.name === "show_fan_curve") {
          inputs.set(call.id, parse(call.function.arguments));
        }
      }
    } else if (message.role === "tool") {
      const input = inputs.get(String(message.tool_call_id));
      const output = input && parse(message.content);
      if (Array.isArray(output?.curve) && Array.isArray(output.current_curve)) {
        plans.set(String(input!.name || "推荐"), output.curve);
        latest = output;
      }
    }
  }
  return (
    latest && {
      plans: [...plans].slice(-MAX_PLANS).map(([name, points]) => ({ name, points })),
      current: latest.current_curve,
      usual: latest.usual_temperature_c,
    }
  );
}