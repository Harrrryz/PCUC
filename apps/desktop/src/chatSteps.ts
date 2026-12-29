import type { ChatMessage } from "./api";
import { formatApp, formatNumber } from "./format";
import { CLAUSE_SEPARATOR, plural, tr } from "./language";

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
  busy_cores: tr("busy cores", "忙的核心数"),
  power: tr("power", "功耗"),
  fan_duty: tr("fan speed", "风扇"),
  highest_clock: tr("clock", "频率"),
  foreground_app: tr("app in use", "使用的软件"),
  gpu_power: tr("GPU power", "显卡功耗"),
};
const CONTENTS: Record<string, string> = {
  both: tr("multi-core and single-core", "多核和单核"),
  multi: tr("multi-core", "多核"),
  single: tr("single-core", "单核"),
};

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
  if (recording_id) {
    return tr(" (one recording)", "（一条录制）");
  }
  const span = hours && formatNumber(hours, hours < 1 ? 1 : 0);
  return span ? tr(` (last ${span} h)`, `（最近 ${span} 小时）`) : "";
}

function describeCall(name: string, input: Fields): string {
  switch (name) {
    case "get_overview":
      return tr("Looked at the PC overview", "查看电脑概况");
    case "get_cores":
      return tr("Looked at each core", "查看每个核心") + scope(input);
    case "get_analysis":
      return tr("Analyzed clocks, voltage and temperature", "统计频率、电压和温度") + scope(input);
    case "get_fans":
      return tr("Looked at fans versus temperature", "查看风扇和温度的关系") + scope(input);
    case "get_temperature_rises":
      return tr("Looked for sudden temperature rises", "找突然升温的时刻") + scope(input);
    case "get_usage_profile":
      return tr("Analyzed everyday use", "统计平时的使用情况") + scope(input);
    case "get_derived_signals":
      return tr("Combined clocks, power and heating", "综合分析频率、功耗和升温") + scope(input);
    case "compare_related": {
      const dimensions = Array.isArray(input.group_by) ? input.group_by : [];
      const names = dimensions.map((item) => DIMENSIONS[item] ?? item).join(tr(" and ", "和"));
      const range = input.situation === "tests" ? tr(" (during tests)", "（测试时）") : scope(input);
      return tr(`Compared temperature by ${names}`, `按${names}对比温度`) + range;
    }
    case "show_fan_curve":
      return `${tr("Drew the fan curve", "画出风扇曲线")}${input.name ? tr(` “${input.name}”`, `“${input.name}”`) : ""}`;
    case "simulate_fan_curve": {
      const points = Array.isArray(input.points) ? input.points : [];
      return `${tr("Simulated a fan curve:", "模拟风扇曲线")} ${points.map((point) => `${point.temperature_c}°C ${point.duty_percent}%`).join(CLAUSE_SEPARATOR)}`;
    }
    case "get_database_structure":
      return tr("Looked at the database structure", "查看数据库结构");
    case "query_database":
      return tr("Queried the database", "查询数据库");
    case "start_test": {
      const content = CONTENTS[input.content] ?? "";
      return tr(content ? `Started a ${content} test` : "Started a test", `开始${content}测试`);
    }
    case "stop_test":
      return tr("Stopped the test", "停止测试");
    default:
      return tr("Looked up data", "查询数据");
  }
}

function describeResult(name: string, output: Fields): string | undefined {
  switch (name) {
    case "get_overview": {
      const passed = (output.single_core_tests ?? []).filter((core: Fields) => core.outcome === "passed").length;
      return passed > 0
        ? tr(`${plural(passed, "core")} passed the single-core test`, `${passed} 个核心通过了单核测试`)
        : undefined;
    }
    case "get_temperature_rises":
      return output.count === undefined ? undefined : tr(plural(output.count, "time"), `${output.count} 次`);
    case "get_usage_profile": {
      const idle = output.load_bands?.find((band: Fields) => band.load === "idle");
      return [
        idle && `${formatNumber(idle.share_percent)}% ${tr("of the time idle", "的时间空闲")}`,
        output.temperature_spikes &&
          tr(
            `${formatNumber(output.temperature_spikes.per_hour)} sudden rises per hour`,
            `每小时突然升温 ${formatNumber(output.temperature_spikes.per_hour)} 次`,
          ),
      ]
        .filter(Boolean)
        .join(CLAUSE_SEPARATOR);
    }
    case "simulate_fan_curve": {
      if (!output.simulated) {
        return undefined;
      }
      const change = `${formatNumber(output.actual?.surges_per_hour, 1)} → ${formatNumber(output.simulated.surges_per_hour, 1)}`;
      return tr(`Sudden speed-ups per hour: ${change}`, `突然加速每小时 ${change} 次`);
    }
    case "compare_related":
      return output.groups && tr(plural(output.groups.length, "case"), `${output.groups.length} 种情况`);
    case "query_database":
      return output.rows && tr(plural(output.rows.length, "row"), `${output.rows.length} 行`);
    case "get_analysis": {
      const app = output.foreground_apps?.[0]?.app;
      return app && `${tr("Used most:", "用得最久的是")} ${formatApp(app)}`;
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
        plans.set(String(input!.name || tr("Recommended", "推荐")), output.curve);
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
