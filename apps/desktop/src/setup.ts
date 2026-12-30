import type { ReviewWindow, SetupStatus } from "./api";
import { CPU_TEMPERATURE_KEYS } from "./charts/data";
import { formatNumber } from "./format";
import { plural, tr } from "./language";

const CPU_POWER_KEYS = ["cpu.ppt.power", "cpu.package.power", "raw.power.package"];

export const SETUP_METRICS = [
  ...CPU_TEMPERATURE_KEYS,
  ...CPU_POWER_KEYS,
  "cpu.core.*.clock",
  "raw.clock.*",
  "gpu.core.temp",
  "cpu.ppt.limit",
  "cpu.pl1.limit",
].join(",");

export type Fix = "driver" | "sdk";

export interface SetupItem {
  name: string;
  /** 读到的数值；为空表示没有读到。 */
  value: string | null;
  /** 没读到时能用的数据少了什么。 */
  missing: string;
  fix?: Fix;
}

/** 逐项列出能不能读到。只看最近的数据，驱动装好后马上能看出变化。 */
export function describeSetup(status: SetupStatus, window: ReviewWindow): SetupItem[] {
  const latest = (keys: string[]) => {
    for (const key of keys) {
      const value = window.metric_series.find((series) => series.key === key)?.points.slice(-1)[0]?.value;
      // 没有权限时读到的是 0。
      if (value) {
        return value;
      }
    }
    return null;
  };
  const read = (keys: string[], unit: string) => {
    const value = latest(keys);
    return value === null ? null : `${formatNumber(value)} ${unit}`;
  };
  // AMD 有统一编号；其他 CPU 的名称类似 raw.clock.p-core_#1。
  const coreCount = window.metric_series.filter(
    ({ key, points }) =>
      /^cpu\.core\.\d+\.clock$|^raw\.clock\..*core_#\d+$/.test(key) && points.some(({ value }) => value > 0),
  ).length;
  const driver = status.can_install_pawnio && !status.has_pawnio ? "driver" : undefined;

  const items: SetupItem[] = [
    {
      name: tr("CPU temperature", "CPU 温度"),
      value: read(CPU_TEMPERATURE_KEYS, "°C"),
      missing: tr("Not available", "没有读到"),
      fix: driver,
    },
    {
      name: tr("CPU power", "CPU 功耗"),
      value: read(CPU_POWER_KEYS, "W"),
      missing: tr("Not available", "没有读到"),
      fix: driver,
    },
    {
      name: tr("Each core", "每个核心"),
      value: coreCount > 0 ? tr(plural(coreCount, "core"), `${coreCount} 个`) : null,
      missing: tr("Not available", "没有读到"),
      fix: driver,
    },
    {
      name: tr("GPU temperature", "显卡温度"),
      value: read(["gpu.core.temp"], "°C"),
      missing: tr("Not available", "没有读到"),
    },
  ];
  if (status.is_amd) {
    items.push({
      name: tr("Power limits and per-core temperatures", "功耗上限和每个核心的温度"),
      value: read(["cpu.ppt.limit"], "W"),
      missing: tr("Optional, needs AMD's official component", "可选，要装 AMD 官方组件"),
      fix: "sdk",
    });
  } else if (/intel/i.test(status.cpu_name)) {
    items.push({
      name: tr("Power limits", "功耗上限"),
      value: read(["cpu.pl1.limit"], "W"),
      missing: tr("Not available", "没有读到"),
    });
  }
  return items;
}
