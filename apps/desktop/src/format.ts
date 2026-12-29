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
    return `${hours} 小时 ${minutes} 分`;
  }
  return minutes > 0 ? `${minutes} 分 ${seconds % 60} 秒` : `${seconds} 秒`;
}

/** 表格里用的简短时长。 */
export function formatSeconds(seconds: number): string {
  if (seconds < 59.5) {
    return `${Math.round(seconds)} 秒`;
  }
  return seconds < 3_570 ? `${Math.round(seconds / 60)} 分` : `${formatNumber(seconds / 3_600, 1)} 小时`;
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

export function formatUnit(unit: string): string {
  return unit === "C" ? "°C" : unit === "Unknown" ? "" : unit;
}

/** 常见的系统程序只看进程名很难认出来。 */
const FRIENDLY_NAMES: Record<string, string> = {
  msmpeng: "Windows Defender 杀毒",
  mt64agnt: "MacType",
  svchost: "Windows 系统服务",
  system: "Windows 内核",
  dwm: "Windows 桌面显示",
  explorer: "文件资源管理器",
  taskmgr: "任务管理器",
  searchhost: "Windows 搜索",
  searchindexer: "Windows 搜索索引",
  wmiprvse: "Windows 管理服务",
  tiworker: "Windows 更新",
  trustedinstaller: "Windows 更新",
  vmmemwsl: "WSL（Linux 子系统）",
  "microsoft edge webview2": "WebView2 网页组件",
  "memory compression": "Windows 内存压缩",
  "power shell": "PowerShell",
  windowsterminal: "Windows 终端",
  steam: "Steam",
  steamwebhelper: "Steam",
  "steam client webhelper": "Steam",
  "nvidia container": "NVIDIA 后台服务",
  "recorder-agent": "PCUC 录制器",
  pcuchardwareprobe: "PCUC 硬件探针",
};

export function formatApp(name: string): string {
  const [, base, count = ""] = /^(.*?)(?:\.exe)?( ×\d+)?$/i.exec(name) ?? [, name];
  return (FRIENDLY_NAMES[base.toLowerCase()] ?? base) + count;
}
