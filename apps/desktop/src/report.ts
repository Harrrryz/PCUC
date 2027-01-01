import type { EChartsCoreOption } from "echarts/core";

import { countTestedCores, describeBands, describeOffsets, showsOffsets, summarizeSwitches } from "./analysis";
import type { AppUsageReport, RecordingAnalysis, StabilityStatus } from "./api";
import { buildCurveChart, MIN_CURVE_POINTS, TEMPERATURE_CURVE, VOLTAGE_CURVE } from "./charts/curve";
import { heatStep, PALETTES, readableInk } from "./charts/palette";
import { escapeHtml } from "./charts/timeline";
import { assignUsageColors, buildLayers, buildUsageChart, mergeApps } from "./charts/usage";
import {
  describeGpuState,
  formatApp,
  formatChange,
  formatCoreGroup,
  formatDateTime,
  formatDuration,
  formatNumber,
  formatSeconds,
} from "./format";
import { describeResult } from "./stability";
import { LIMITS } from "./tuning";
import { CLAUSE_SEPARATOR, tr } from "./language";

/** 报告固定用浅色，方便打印。 */
const PALETTE = PALETTES.light;
const MAX_APPS = 8;

interface Cell {
  text: string;
  /** 停留时长（秒），用底色深浅表示。 */
  seconds?: number;
}

export interface Report {
  title: string;
  fileName: string;
  facts: Array<[string, string]>;
  tables: Array<{ title: string; headers: string[]; rows: Cell[][] }>;
  charts: Array<{ title: string; option: EChartsCoreOption; legend: Array<[string, string]> }>;
}

export interface ReportSource {
  cpuName: string;
  startMs: number;
  endMs: number;
  analysis: RecordingAnalysis;
  usage: AppUsageReport;
  stability: StabilityStatus | undefined;
}

const cells = (...texts: string[]): Cell[] => texts.map((text) => ({ text }));

/** 只放分析结果；窗口标题和文件路径都不包含。 */
export function buildReport({ cpuName, startMs, endMs, analysis, usage, stability }: ReportSource): Report {
  const apps = mergeApps(usage);
  const slots = new Map<string, number>();
  assignUsageColors(slots, apps, PALETTE.apps.length, usage.bucket_ms);
  const layers = buildLayers(usage, apps, slots, PALETTE);
  const switches = summarizeSwitches(analysis.foreground_apps);
  const hasCores = analysis.cores.length > 0;
  const hasOffsets = showsOffsets(cpuName, analysis.cores);
  // 只有这段时间里跑出来的分数才算这条录制的。
  const scoredAt = Date.parse(stability?.score?.tested_at_utc ?? "");
  const score = scoredAt >= startMs - 60_000 && scoredAt <= endMs ? stability!.score!.value : null;
  const tests = new Map((stability?.cores ?? []).map((result) => [result.core_index, result]));

  const facts: Report["facts"] = [
    ["CPU", cpuName || tr("Unknown", "未知")],
    [tr("Time", "时间"), `${formatDateTime(startMs)}${CLAUSE_SEPARATOR}${formatDuration(endMs - startMs)}`],
    ...(hasCores
      ? ([
          ...(hasOffsets ? [[tr("CO", "CO 降压"), describeOffsets(analysis)]] : []),
          [tr("Hardware errors", "硬件错误"), String(analysis.hardware_error_count)],
          [tr("Cores used", "活跃过的核心"), `${countTestedCores(analysis)} / ${analysis.cores.length}`],
          [tr("All cores loaded", "全核满载"), formatSeconds(analysis.all_core_seconds)],
        ] as Report["facts"])
      : []),
    ...(score === null
      ? []
      : ([
          [tr("R23 multi-core", "R23 多核"), tr(`${formatNumber(score)} points`, `${formatNumber(score)} 分`)],
        ] as Report["facts"])),
  ];

  const tables: Report["tables"] = [];
  if (analysis.limits.length > 0) {
    tables.push({
      title: tr("Power, current and temperature limits", "功耗、电流、温度上限"),
      headers: [tr("Item", "项目"), tr("Highest", "最高"), tr("Limit", "上限"), tr("At the limit", "达到上限")],
      rows: analysis.limits.map((item) => {
        const { name, unit } = LIMITS[item.kind];
        const limit = item.limit === null ? "–" : `${formatNumber(item.limit)} ${unit}`;
        const reached = item.reached_seconds > 0 ? formatSeconds(item.reached_seconds) : "–";
        return cells(name, `${formatNumber(item.max)} ${unit}`, limit, reached);
      }),
    });
  }
  if (hasCores) {
    tables.push({
      title: tr("Clock distribution by core", "核心频率分布"),
      headers: [
        tr("Core", "核心"),
        ...(hasOffsets ? [tr("CO", "CO 降压")] : []),
        ...describeBands(analysis.band_edges_mhz),
        tr("Max clock", "最高频率"),
        tr("Hardware errors", "硬件错误"),
        tr("Single-core test", "单核测试"),
      ],
      rows: analysis.cores.map((core) => [
        ...cells(
          `${core.core_index}${formatCoreGroup(core) && tr(` (${formatCoreGroup(core)})`, `（${formatCoreGroup(core)}）`)}`,
          ...(hasOffsets ? [core.bios_offset === null ? "–" : String(core.bios_offset)] : []),
        ),
        ...core.band_seconds.map((seconds) =>
          seconds === 0 ? { text: "–" } : { text: formatSeconds(seconds), seconds },
        ),
        ...cells(
          core.max_clock_mhz === null ? "–" : `${formatNumber(core.max_clock_mhz)} MHz`,
          String(core.hardware_error_count),
          describeResult(core, tests.get(core.core_index)).label,
        ),
      ]),
    });
  }
  if (analysis.gpu_errors.length > 0) {
    tables.push({
      title: tr("GPU driver errors", "显卡驱动报错"),
      headers: [tr("Time", "时间"), tr("App", "软件"), tr("GPU just before", "报错前的显卡")],
      rows: analysis.gpu_errors.map((error) =>
        cells(
          formatDateTime(Date.parse(error.at_utc)),
          formatApp(error.gpu_app ?? error.foreground_app ?? "–"),
          describeGpuState(error),
        ),
      ),
    });
  }
  if (apps.length > 0) {
    tables.push({
      title: tr("Average usage by app", "软件平均占用"),
      headers: [tr("App", "软件"), tr("Share of the whole CPU", "占整颗 CPU")],
      rows: apps.slice(0, MAX_APPS).map((app) => cells(app.app, `${formatNumber(app.averagePercent, 1)}%`)),
    });
  }
  if (switches.length > 0) {
    tables.push({
      title: tr("Effect of switching apps", "软件切换影响"),
      headers: [
        tr("App", "软件"),
        tr("Time used", "使用时长"),
        tr("Switches", "切换"),
        tr("Power change", "功耗变化"),
        tr("Temp change", "温度变化"),
        tr("Average power", "平均功耗"),
        tr("Average temperature", "平均温度"),
      ],
      rows: switches.map((item) =>
        cells(
          item.app,
          formatSeconds(item.foregroundSeconds),
          String(item.switches.length),
          `${formatChange(item.power)} W`,
          `${formatChange(item.temperature, 1)} °C`,
          `${formatNumber(item.averagePower)} W`,
          `${formatNumber(item.averageTemperature)} °C`,
        ),
      ),
    });
  }

  const charts: Report["charts"] = [];
  for (const [title, points, style] of [
    [tr("Clock–voltage curve", "频率–电压曲线"), analysis.voltage_by_clock, VOLTAGE_CURVE],
    [tr("Power–temperature curve", "功耗–温度曲线"), analysis.temperature_by_power, TEMPERATURE_CURVE],
  ] as const) {
    if (points.length >= MIN_CURVE_POINTS) {
      charts.push({ title, option: buildCurveChart(points, [], style, PALETTE), legend: [] });
    }
  }
  if (apps.length > 0) {
    const option = buildUsageChart(usage, apps, layers, { startMs, endMs }, PALETTE, true);
    charts.push({
      title: tr("CPU usage by app", "CPU 软件占用"),
      // 静态图片里用不到滚动条。
      option: { ...option, dataZoom: undefined, grid: { ...(option.grid as object), bottom: 24 } },
      legend: [...layers.slice(1), layers[0]].map((layer) => [layer.name, layer.color]),
    });
  }

  const stamp = formatDateTime(startMs).replace(/:/g, "").replace(" ", "-");
  return {
    title: `${tr("CPU analysis report", "CPU 分析报告")} ${formatDateTime(startMs)}`,
    fileName: `PCUC-${stamp}.html`,
    facts,
    tables,
    charts,
  };
}

const STYLE = `
body{max-width:980px;margin:32px auto;padding:0 20px;color:#1d1d1f;font:14px/1.6 "Segoe UI","Microsoft YaHei UI",system-ui,sans-serif}
h1{font-size:22px}h2{margin:28px 0 8px;font-size:16px}
dl{display:grid;grid-template-columns:max-content 1fr;gap:4px 20px}dt{color:#6b6b70}dd{margin:0}
table{border-collapse:collapse;width:100%;font-size:13px}th,td{padding:5px 8px;border-bottom:1px solid #e6e6ea;text-align:left}
th{color:#6b6b70;font-weight:400}section{break-inside:avoid}svg{max-width:100%;height:auto}
.legend{display:flex;flex-wrap:wrap;gap:4px 14px;font-size:12px}.legend i{display:inline-block;width:9px;height:9px;margin-right:5px;border-radius:50%}
footer{margin:32px 0;color:#6b6b70;font-size:12px}`;

/** 一个不依赖网络和其他文件的网页。 */
export function renderHtml(report: Report, renderChart: (option: EChartsCoreOption) => string): string {
  const renderCell = ({ text, seconds }: Cell) => {
    if (seconds === undefined) {
      return `<td>${escapeHtml(text)}</td>`;
    }
    const background = PALETTE.ramp[heatStep(seconds)];
    return `<td style="background:${background};color:${readableInk(background)}">${escapeHtml(text)}</td>`;
  };
  const facts = report.facts
    .map(([name, value]) => `<dt>${escapeHtml(name)}</dt><dd>${escapeHtml(value)}</dd>`)
    .join("");
  const charts = report.charts
    .map(({ title, option, legend }) => {
      const items = legend
        .map(([name, color]) => `<span><i style="background:${color}"></i>${escapeHtml(name)}</span>`)
        .join("");
      return `<section><h2>${escapeHtml(title)}</h2>${items && `<div class="legend">${items}</div>`}${renderChart(option)}</section>`;
    })
    .join("");
  const tables = report.tables
    .map(({ title, headers, rows }) => {
      const head = headers.map((header) => `<th>${escapeHtml(header)}</th>`).join("");
      const body = rows.map((row) => `<tr>${row.map(renderCell).join("")}</tr>`).join("");
      return `<section><h2>${escapeHtml(title)}</h2><table><thead><tr>${head}</tr></thead><tbody>${body}</tbody></table></section>`;
    })
    .join("");
  const title = escapeHtml(report.title);
  return `<!doctype html><html lang="${tr("en", "zh-CN")}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>${title}</title><style>${STYLE}</style></head><body><h1>${title}</h1><dl>${facts}</dl>${tables}${charts}<footer>${tr("Generated by PCUC", "由 PCUC 生成")}</footer></body></html>`;
}

/** Markdown 格式，可以贴给别的 AI 或发到论坛。 */
export function renderText(report: Report): string {
  const escape = (text: string) => text.replace(/\|/g, "\\|");
  const row = (texts: string[]) => `| ${texts.map(escape).join(" | ")} |`;
  return [
    `# ${report.title}`,
    "",
    ...report.facts.map(([name, value]) => `- ${name}${tr(": ", "：")}${value}`),
    ...report.tables.flatMap(({ title, headers, rows }) => [
      "",
      `## ${title}`,
      "",
      row(headers),
      row(headers.map(() => "---")),
      ...rows.map((items) => row(items.map((item) => item.text))),
    ]),
  ].join("\n");
}
