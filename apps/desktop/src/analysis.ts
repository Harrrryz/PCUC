import type { AppSwitch, ForegroundApp, RecordingAnalysis } from "./api";
import { formatApp, formatCoreGroup } from "./format";
import { CLAUSE_SEPARATOR, tr } from "./language";

/** 切换次数太少时，中间值容易被一次偶然的后台活动带偏。 */
export const MIN_SWITCHES = 5;
const TESTED_SECONDS = 60;

export interface SwitchSummary {
  app: string;
  foregroundSeconds: number;
  averagePower: number | null;
  averageTemperature: number | null;
  switches: AppSwitch[];
  /** 各次切换的中间值。 */
  power: number | null;
  temperature: number | null;
  clock: number | null;
}

function median(values: Array<number | null>): number | null {
  const sorted = values.filter((value) => value !== null).sort((left, right) => left - right);
  const middle = sorted.length >> 1;
  if (sorted.length === 0) {
    return null;
  }
  return sorted.length % 2 === 1 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

/** 按使用时长加权。 */
function weightedAverage(items: ForegroundApp[], read: (item: ForegroundApp) => number | null): number | null {
  const known = items.filter((item) => read(item) !== null && item.foreground_seconds > 0);
  const seconds = known.reduce((total, item) => total + item.foreground_seconds, 0);
  return seconds > 0 ? known.reduce((total, item) => total + read(item)! * item.foreground_seconds, 0) / seconds : null;
}

/** 显示名称相同的进程算一个软件，它们之间来回切换不算切换。 */
export function summarizeSwitches(apps: ForegroundApp[]): SwitchSummary[] {
  const groups = new Map<string, ForegroundApp[]>();
  for (const item of apps) {
    const name = formatApp(item.app);
    groups.set(name, [...(groups.get(name) ?? []), item]);
  }
  return [...groups]
    .map(([app, items]) => {
      const switches = items
        .flatMap((item) => item.switches)
        .filter((item) => formatApp(item.from_app) !== app)
        .map((item) => ({
          ...item,
          other_increases: item.other_increases.filter((increase) => formatApp(increase.app) !== app),
        }))
        .sort((left, right) => Date.parse(left.at_utc) - Date.parse(right.at_utc));
      return {
        app,
        foregroundSeconds: items.reduce((total, item) => total + item.foreground_seconds, 0),
        averagePower: weightedAverage(items, (item) => item.average_power_watts),
        averageTemperature: weightedAverage(items, (item) => item.average_temperature_c),
        switches,
        power: median(switches.map((item) => item.power_change_watts)),
        temperature: median(switches.map((item) => item.temperature_change_c)),
        clock: median(switches.map((item) => item.clock_change_mhz)),
      };
    })
    .filter((item) => item.switches.some((change) => change.power_change_watts !== null))
    .sort((left, right) => right.foregroundSeconds - left.foregroundSeconds);
}

export const countTestedCores = ({ cores }: RecordingAnalysis) =>
  cores.filter((core) => core.busy_seconds >= TESTED_SECONDS).length;

/** Intel 没有 CO；手动填写过的仍然显示。 */
export const showsOffsets = (cpuName: string, cores: Array<{ bios_offset: number | null }>) =>
  !/intel/i.test(cpuName) || cores.some((core) => core.bios_offset !== null);

/** 同一个 CCD 的偏移都一样时合并说明，否则看表格。 */
export function describeOffsets({ cores }: RecordingAnalysis): string {
  const groups = new Map<string, Set<number>>();
  for (const core of cores) {
    if (core.bios_offset !== null) {
      const group = formatCoreGroup(core);
      groups.set(group, (groups.get(group) ?? new Set()).add(core.bios_offset));
    }
  }
  if (groups.size === 0) {
    return tr("No CO values recorded", "没有记录 CO 值");
  }
  return [...groups.values()].every((offsets) => offsets.size === 1)
    ? [...groups].map(([group, offsets]) => `${group && `${group} `}CO ${[...offsets][0]}`).join(CLAUSE_SEPARATOR)
    : tr("CO values are in the table below", "各核心 CO 值见下表");
}

/** 例如 4600、4800 变成“4.6G 以下”“4.6–4.8”“4.8G 以上”。 */
export function describeBands(edges: number[]): string[] {
  const text = (mhz: number) => (mhz / 1_000).toFixed(1);
  return edges.length === 0
    ? []
    : [
        tr(`Below ${text(edges[0])}G`, `${text(edges[0])}G 以下`),
        ...edges.slice(1).map((edge, index) => `${text(edges[index])}–${text(edge)}`),
        tr(`Above ${text(edges[edges.length - 1])}G`, `${text(edges[edges.length - 1])}G 以上`),
      ];
}
