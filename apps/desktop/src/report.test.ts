import { describe, expect, it } from "vitest";

import { renderSvg } from "./charts/renderSvg";
import { buildReport, renderHtml, renderText, type ReportSource } from "./report";
import { analysis, appUsage, at, gpuError, stability } from "./test/fixtures";

const source: ReportSource = {
  cpuName: "Ryzen",
  startMs: Date.parse(at(0)),
  endMs: Date.parse(at(4)),
  analysis,
  usage: appUsage,
  stability,
};

// jsdom 没有画布；图表量文字宽度时会退回到估算。
HTMLCanvasElement.prototype.getContext = () => null;

describe("report", () => {
  it("contains the results of the analysis page", () => {
    const report = buildReport(source);
    const text = renderText(report);

    expect(report.fileName).toMatch(/^PCUC-\d{4}-\d\d-\d\d-\d{6}\.html$/);
    expect(text).toContain("- CO 降压：CCD0 CO -25，CCD1 CO -30");
    expect(text).toContain("- R23 多核：27,813 分");
    expect(text).toContain("| 功耗上限（PPT） | 125 W | 125 W | 3 秒 |");
    expect(text).toContain("| 0（CCD0） | -25 | 5 秒 | 5 分 | 1.0 小时 | – | 5,425 MHz | 0 | 2 分没出错 |");
    // 只有一个点的曲线画不出来。
    expect(report.charts.map((chart) => chart.title)).toEqual(["频率–电压曲线", "CPU 软件占用"]);
  });

  it("lists GPU driver errors separately from CPU errors", () => {
    const text = renderText(buildReport({ ...source, analysis: { ...analysis, gpu_errors: [gpuError] } }));
    expect(text).toContain("| game | 2,910 MHz · 0.925 V · 63 °C · 242 W |");
    expect(text).toContain("- 硬件错误：0");
  });

  it("only shows a score measured during this recording", () => {
    const later = { ...source, startMs: Date.parse(at(600)), endMs: Date.parse(at(900)) };
    expect(renderText(buildReport(later))).not.toContain("R23");
  });

  it("renders one page that needs no other files and escapes names", () => {
    const usage = { ...appUsage, apps: [{ app: "<img src=x onerror=1>|", average_percent: 5, values: [5, 5, 5, null] }] };
    const report = buildReport({ ...source, usage });
    const html = renderHtml(report, renderSvg);

    expect(html.match(/<svg/g)).toHaveLength(2);
    expect(html).not.toContain("<img");
    expect(html).not.toMatch(/<(script|link)|(src|href)="http/);
    expect(renderText(report)).toContain("onerror=1>\\|");
  });

  it("leaves out hardware sections when there is no hardware data", () => {
    const empty = { ...analysis, cores: [], limits: [], voltage_by_clock: [], temperature_by_power: [], foreground_apps: [] };
    const report = buildReport({ ...source, analysis: empty, stability: undefined });
    expect(report.tables.map((table) => table.title)).toEqual(["软件平均占用"]);
  });
});
