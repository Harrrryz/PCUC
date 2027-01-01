import type { GpuError } from "./api";
import { tr } from "./language";

const pad = (value: number) => String(value).padStart(2, "0");

export function formatClock(ms: number): string {
  const date = new Date(ms);
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

export function formatDateTime(ms: number): string {
  const date = new Date(ms);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${formatClock(ms)}`;
}

/** 跨度较长时带上日期，避免分不清是哪一天。 */
export function formatRange(startMs: number, endMs: number): string {
  const format = endMs - startMs >= 12 * 3_600_000 ? formatShortDate : formatClock;
  return `${format(startMs)} – ${format(endMs)}`;
}

export function formatShortDate(ms: number): string {
  const date = new Date(ms);
  return `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function formatDuration(ms: number): string {
  const seconds = Math.max(0, Math.round(ms / 1000));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  if (hours > 0) {
    return tr(`${hours} h ${minutes} min`, `${hours} 小时 ${minutes} 分`);
  }
  return minutes > 0
    ? tr(`${minutes} min ${seconds % 60} s`, `${minutes} 分 ${seconds % 60} 秒`)
    : tr(`${seconds} s`, `${seconds} 秒`);
}

/** 表格里用的简短时长。 */
export function formatSeconds(seconds: number): string {
  if (seconds < 59.5) {
    return tr(`${Math.round(seconds)} s`, `${Math.round(seconds)} 秒`);
  }
  if (seconds < 3_570) {
    const minutes = Math.round(seconds / 60);
    return tr(`${minutes} min`, `${minutes} 分`);
  }
  const hours = formatNumber(seconds / 3_600, 1);
  return tr(`${hours} h`, `${hours} 小时`);
}

export const formatChange = (value: number | null, digits = 0): string => {
  const text = formatNumber(value === null ? null : Math.abs(value), digits);
  return value === null || Number(value.toFixed(digits)) === 0 ? text : `${value > 0 ? "+" : "−"}${text}`;
};

export function formatNumber(value: number | null | undefined, digits = 0): string {
  return value === null || value === undefined
    ? "–"
    : value.toLocaleString("zh-CN", { minimumFractionDigits: digits, maximumFractionDigits: digits });
}

export function formatBytes(bytes: number): string {
  const megabytes = bytes / 1024 / 1024;
  return megabytes >= 1024 ? `${formatNumber(megabytes / 1024, 1)} GB` : `${formatNumber(megabytes)} MB`;
}

export function describeGpuState(error: GpuError): string {
  const readings = [
    [error.clock_mhz, 0, "MHz"],
    [error.voltage, 3, "V"],
    [error.temperature_c, 0, "°C"],
    [error.power_watts, 0, "W"],
  ] as const;
  const known = readings.filter(([value]) => value !== null);
  return known.length === 0
    ? tr("No GPU readings", "没有显卡读数")
    : known.map(([value, digits, unit]) => `${formatNumber(value, digits)} ${unit}`).join(" · ");
}

/** 频率可以互相比较的一组核心：同一个 CCD，或同一种核心；不分组时为空。 */
export function formatCoreGroup(core: {
  ccd_index: number | null;
  core_type?: "performance" | "efficient" | null;
}): string {
  if (core.core_type) {
    return core.core_type === "performance" ? tr("P-core", "P 核") : tr("E-core", "E 核");
  }
  return core.ccd_index === null ? "" : `CCD${core.ccd_index}`;
}

export function formatUnit(unit: string): string {
  return unit === "C" ? "°C" : unit === "Unknown" ? "" : unit;
}

/** 常见的系统程序只看进程名很难认出来。 */
const FRIENDLY_NAMES: Record<string, string> = {
  msmpeng: tr("Windows Defender", "Windows Defender 杀毒"),
  mt64agnt: "MacType",
  svchost: tr("Windows services", "Windows 系统服务"),
  system: tr("Windows kernel", "Windows 内核"),
  dwm: tr("Windows desktop display", "Windows 桌面显示"),
  explorer: tr("File Explorer", "文件资源管理器"),
  taskmgr: tr("Task Manager", "任务管理器"),
  searchhost: tr("Windows Search", "Windows 搜索"),
  searchindexer: tr("Windows Search indexer", "Windows 搜索索引"),
  wmiprvse: tr("Windows management service", "Windows 管理服务"),
  tiworker: tr("Windows Update", "Windows 更新"),
  trustedinstaller: tr("Windows Update", "Windows 更新"),
  vmmemwsl: tr("WSL (Linux)", "WSL（Linux 子系统）"),
  "microsoft edge webview2": tr("WebView2", "WebView2 网页组件"),
  "memory compression": tr("Windows memory compression", "Windows 内存压缩"),
  "power shell": "PowerShell",
  windowsterminal: tr("Windows Terminal", "Windows 终端"),
  steam: "Steam",
  steamwebhelper: "Steam",
  "steam client webhelper": "Steam",
  "nvidia container": tr("NVIDIA background service", "NVIDIA 后台服务"),
  // 旧录制里存的是中文名称。
  "c++ build tools": tr("C++ build tools", "C++ 编译工具"),
  "c++ 编译工具": tr("C++ build tools", "C++ 编译工具"),
  "visual studio updates": tr("Visual Studio updates", "Visual Studio 更新"),
  "visual studio 更新": tr("Visual Studio updates", "Visual Studio 更新"),
  "recorder-agent": tr("PCUC recorder", "PCUC 录制器"),
  pcuchardwareprobe: tr("PCUC hardware probe", "PCUC 硬件探针"),
};

export function formatApp(name: string): string {
  const [, base, count = ""] = /^(.*?)(?:\.exe)?( ×\d+)?$/i.exec(name) ?? [, name];
  return (FRIENDLY_NAMES[base.toLowerCase()] ?? base) + count;
}
