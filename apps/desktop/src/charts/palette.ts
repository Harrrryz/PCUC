import type { ThemeMode } from "../theme";

/** 已通过色觉障碍与对比度校验的配色；颜色固定对应同一对象，不随图表变化。 */
export const PALETTES = {
  light: {
    surface: "#ffffff",
    ink: "#191919",
    inkMuted: "#666666",
    grid: "#e7e7e7",
    axis: "#c2c2c2",
    cpu: "#257de0",
    gpu: "#f47230",
    peakCore: "#00b894",
    rise: "rgba(220, 60, 61, 0.12)",
    // 由浅到深，最浅的一端表示接近 0。
    ramp: ["#eef5fe", "#cce3fd", "#9dc8f7", "#6aabf1", "#338ced", "#2370cd", "#1757ac", "#0e3d7e"],
  },
  dark: {
    surface: "#191919",
    ink: "#efefef",
    inkMuted: "#9c9c9c",
    grid: "#303030",
    axis: "#474747",
    cpu: "#338ced",
    gpu: "#e76624",
    peakCore: "#00a888",
    rise: "rgba(220, 60, 61, 0.24)",
    ramp: ["#1d2530", "#0e3d7e", "#1757ac", "#2370cd", "#338ced", "#6aabf1", "#9dc8f7", "#cce3fd"],
  },
} satisfies Record<ThemeMode, unknown>;

export type Palette = (typeof PALETTES)[ThemeMode];

const channels = (hex: string) => [1, 3, 5].map((start) => parseInt(hex.slice(start, start + 2), 16));

export function rampColor(ramp: string[], ratio: number): string {
  const position = Math.min(1, Math.max(0, ratio)) * (ramp.length - 1);
  const index = Math.min(ramp.length - 2, Math.floor(position));
  const [from, to] = [channels(ramp[index]), channels(ramp[index + 1])];
  const mixed = from.map((value, channel) => Math.round(value + (to[channel] - value) * (position - index)));
  return `rgb(${mixed.join(", ")})`;
}
