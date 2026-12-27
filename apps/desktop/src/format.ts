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

export function formatApp(name: string): string {
  return name.replace(/\.exe(?= ×|$)/i, "");
}
