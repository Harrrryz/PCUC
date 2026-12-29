import type { ThemeMode } from "../theme";

/** 已通过色觉障碍与对比度校验的配色；颜色固定对应同一对象，不随图表变化。 */
export const PALETTES = {
  light: {
    surface: "#ffffff",
    ink: "#1d1d1f",
    inkMuted: "#6e6e73",
    grid: "#ededf0",
    cpu: "#257de0",
    gpu: "#f47230",
    peakCore: "#00b894",
    rise: "rgba(220, 60, 61, 0.12)",
    raised: "#ffffff",
    track: "#ebebf0",
    trackActive: "#c7c7cc",
    // 软件互相之间、任意相邻都能区分的三种颜色；其余软件用中性色并直接标名字。
    apps: [
      { fill: "#6a4ce2", text: "#ffffff" },
      { fill: "#f2a600", text: "#0b0b0b" },
      { fill: "#00b894", text: "#0b0b0b" },
    ],
    otherApp: "#dcdce1",
    // 由浅到深，最浅的一端表示接近 0。
    ramp: ["#eef5fe", "#cce3fd", "#9dc8f7", "#6aabf1", "#338ced", "#2370cd", "#1757ac", "#0e3d7e"],
  },
  dark: {
    surface: "#1c1c1e",
    ink: "#f5f5f7",
    inkMuted: "#98989d",
    grid: "#2c2c2e",
    cpu: "#338ced",
    gpu: "#e76624",
    peakCore: "#00a888",
    rise: "rgba(220, 60, 61, 0.24)",
    raised: "#2c2c2e",
    track: "#2c2c2e",
    trackActive: "#636366",
    apps: [
      { fill: "#9887ef", text: "#0b0b0b" },
      { fill: "#d28e05", text: "#0b0b0b" },
      { fill: "#00a888", text: "#0b0b0b" },
    ],
    otherApp: "#3a3a3c",
    ramp: ["#1d2530", "#0e3d7e", "#1757ac", "#2370cd", "#338ced", "#6aabf1", "#9dc8f7", "#cce3fd"],
  },
} satisfies Record<ThemeMode, unknown>;

export type Palette = (typeof PALETTES)[ThemeMode];

const channels = (hex: string) => [1, 3, 5].map((start) => parseInt(hex.slice(start, start + 2), 16));

/** 颜色从浅到深对应的最短时长（秒），以及使用的色阶。 */
const HEAT_LEVELS: Array<[number, number]> = [
  [3_600, 6],
  [1_800, 4],
  [600, 3],
  [60, 2],
  [10, 1],
];

export const heatStep = (seconds: number): number => HEAT_LEVELS.find(([minimum]) => seconds >= minimum)?.[1] ?? 0;

/** 在底色上更容易看清的文字颜色。 */
export function readableInk(hex: string): string {
  const [red, green, blue] = channels(hex).map((value) => {
    const share = value / 255;
    return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue > 0.18 ? "#0b0b0b" : "#ffffff";
}

export function rampColor(ramp: string[], ratio: number): string {
  const position = Math.min(1, Math.max(0, ratio)) * (ramp.length - 1);
  const index = Math.min(ramp.length - 2, Math.floor(position));
  const [from, to] = [channels(ramp[index]), channels(ramp[index + 1])];
  const mixed = from.map((value, channel) => Math.round(value + (to[channel] - value) * (position - index)));
  return `rgb(${mixed.join(", ")})`;
}
