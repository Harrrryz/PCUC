import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";

// 其他测试用中文；这里要赶在界面代码载入之前换成默认的英文。
vi.hoisted(() => localStorage.removeItem("pcuc-language"));

import App from "./App";
import type { CoreTuningReport, StabilityStatus } from "./api";
import { PALETTES } from "./charts/palette";
import { buildPanels, buildTimeline, describeRise } from "./charts/timeline";
import { listSteps } from "./chatSteps";
import { formatApp, formatDuration, formatSeconds } from "./format";
import { buildReport, renderHtml, renderText } from "./report";
import { describeLastTest, describeProgress, describeResult } from "./stability";
import { analysis, appUsage, at, coreEntry, cpuLimits, gpuError, liveStatus, reviewWindow, stability } from "./test/fixtures";
import { ThemeProvider } from "./theme";
import { buildAiReport, describeChange, describeLimits, summarize } from "./tuning";

const CHINESE = /\p{Script=Han}|[，。、；：（）]/u;
const expectEnglish = (text: string) =>
  expect(text.match(new RegExp(`.{0,30}(?:${CHINESE.source}).{0,30}`, "u"))?.[0]).toBeUndefined();

const window_ = {
  ...reviewWindow,
  metric_summaries: [
    { ...reviewWindow.metric_summaries[0], display_label: "CPU temperature", category_label: "Temperature" },
  ],
  foreground_activity: reviewWindow.foreground_activity.map((item) => ({ ...item, title: "title" })),
  anomaly_spans: reviewWindow.anomaly_spans.map((item) => ({ ...item, foreground_title: "title" })),
};
const report: CoreTuningReport = {
  loaded_threshold_percent: 80,
  cpu_limits: cpuLimits,
  profile: { note: "PBO", core_offsets: { 0: -25 } },
  cores: [coreEntry, { ...coreEntry, core_index: 1, hardware_error_count: 1 }],
  unassigned_hardware_error_count: 1,
};
const session = {
  session_id: "s1",
  started_at_utc: at(0),
  ended_at_utc: at(125),
  probe_status: "healthy",
  end_reason: "completed",
};
const responses: Record<string, unknown> = {
  "/live": liveStatus,
  "/status": { runtime: { cpu_name: "Ryzen 9" } },
  "/sessions": [session],
  "/autostart": { enabled: true },
  "/taskbar": { items: ["cpu_temperature"] },
  "/ai/settings": { base_url: "https://api.deepseek.com", model: "m", about: "", has_key: true },
  "/stability": stability,
  "/stability/tools": { cinebench: null, corecycler: null },
  "/setup": { cpu_name: "Ryzen 9", is_amd: true, is_elevated: false, has_pawnio: false, can_install_pawnio: true },
};
const sessionResponses: Record<string, unknown> = {
  "review-window": window_,
  "review-overview": window_,
  rankings: { groups: [] },
  "app-usage": appUsage,
  analysis: { ...analysis, gpu_errors: [gpuError] },
  "gpu-errors": [gpuError],
  "tuning-profile": report.profile,
  "core-tuning": report,
};

function openPage(path: string) {
  const fetchMock = vi.fn(async (url: string, _init?: RequestInit) => {
    const { pathname } = new URL(url);
    const body = responses[pathname] ?? sessionResponses[pathname.split("/")[3]];
    return new Response(JSON.stringify(body));
  });
  vi.stubGlobal("fetch", fetchMock);
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <ThemeProvider>
        <MemoryRouter initialEntries={[path]}>
          <App />
        </MemoryRouter>
      </ThemeProvider>
    </QueryClientProvider>,
  );
  return fetchMock;
}

/** 除了显示的文字，也检查提示、占位文字和读屏标签。 */
function visibleText(): string {
  const attributes = ["title", "placeholder", "aria-label"];
  return [
    document.body.textContent,
    ...[...document.querySelectorAll("*")].flatMap((node) => attributes.map((name) => node.getAttribute(name) ?? "")),
  ]
    .join("\n")
    .replace(/简体中文/g, "");
}

describe("English interface", () => {
  it.each([
    ["/", "CPU usage by app"],
    ["/setup", "Get started"],
    ["/recordings", "62 °C"],
    ["/sessions/s1", "Clock distribution by core"],
    ["/tuning", "All-core clock"],
    ["/ai", "What would you like to tune?"],
    ["/settings", "Language"],
  ])("shows no Chinese on %s", async (path, expected) => {
    const fetchMock = openPage(path);
    expect((await screen.findAllByText(expected)).length).toBeGreaterThan(0);
    await new Promise((resolve) => setTimeout(resolve, 50));
    expectEnglish(visibleText());
    // 录制器按界面的语言返回文字。
    expect(new Headers(fetchMock.mock.calls[0][1]?.headers).get("Accept-Language")).toBe("en");
  });

  it("shows no Chinese in dialogs and other tabs", async () => {
    openPage("/sessions/s1");
    fireEvent.click((await screen.findAllByRole("button", { name: /^Core 0, / }))[0]);
    expectEnglish(visibleText());
    fireEvent.click(screen.getByRole("radio", { name: "Timeline" }));
    fireEvent.click(await screen.findByRole("button", { name: /Probably chrome/ }));
    expect(screen.getByText("Possible causes")).toBeInTheDocument();
    expectEnglish(visibleText());
    fireEvent.click(screen.getByRole("radiogroup", { name: "Show CPU or GPU" }).querySelector('[role="radio"]:last-child')!);
    expect(screen.getByText("GPU parts")).toBeInTheDocument();
    expectEnglish(visibleText());
    fireEvent.click(screen.getByRole("radio", { name: "All metrics" }));
    expectEnglish(visibleText());
  });

  it("shows core types and PL1 instead of CO values on Intel", async () => {
    const cpu_name = "Intel(R) Core(TM) i7-14700K";
    const types = ["performance", "efficient"] as const;
    const cores = types.map((core_type, core_index) => ({
      ...coreEntry,
      core_index,
      core_type,
      ccd_index: null,
      bios_offset: null,
    }));
    const limit = { kind: "pl1" as const, limit: 125, loaded_average: 124, loaded_max: 125, reached_percent: 90 };
    const intel: CoreTuningReport = {
      ...report,
      profile: { note: "", core_offsets: {} },
      cores,
      cpu_limits: { loaded_sample_count: 600, limits: [limit], max_clock_mhz: null },
    };
    vi.stubGlobal("fetch", vi.fn());
    responses["/status"] = { runtime: { cpu_name } };
    sessionResponses["core-tuning"] = intel;
    try {
      openPage("/tuning");
      expect(await screen.findByText("P-core")).toBeInTheDocument();
      expect(screen.getByText("E-core")).toBeInTheDocument();
      expect(screen.getByText(/Sustained power limit \(PL1\) 125 W/)).toBeInTheDocument();
      expect(screen.queryByRole("columnheader", { name: "CO" })).not.toBeInTheDocument();
      expect(screen.queryByText(/CO values/)).not.toBeInTheDocument();
    } finally {
      responses["/status"] = { runtime: { cpu_name: "Ryzen 9" } };
      sessionResponses["core-tuning"] = report;
    }
    const range = { start_at_utc: at(0), end_at_utc: at(4) };
    const text = buildAiReport({ cpuName: cpu_name, range, report: intel, change: null, rises: [] });
    expect(text).toContain("| 1 | E-core | 600 |");
    expect(text).not.toMatch(/Curve Optimizer|PPT/);
  });

  it("writes reports, charts and AI steps in English", () => {
    const source = {
      cpuName: "",
      startMs: Date.parse(at(0)),
      endMs: Date.parse(at(4)),
      analysis: { ...analysis, gpu_errors: [gpuError] },
      usage: appUsage,
      stability,
    };
    const exported = buildReport(source);
    expectEnglish(renderText(exported));
    expectEnglish(renderHtml(exported, JSON.stringify));
    const range = { start_at_utc: at(0), end_at_utc: at(4) };
    const change = describeChange(report, report);
    expectEnglish(buildAiReport({ cpuName: "", range, report, change, rises: window_.anomaly_spans }));
    expectEnglish(summarize(report).title + describeLimits(report));
    expectEnglish(describeRise(window_.anomaly_spans[0]));
    expectEnglish(JSON.stringify(buildPanels(window_, PALETTES.light, "gpu")));
    const panels = buildPanels(window_, PALETTES.light);
    expectEnglish(
      JSON.stringify(buildTimeline(window_, panels, "clock", [], { startMs: 0, endMs: 1 }, PALETTES.light)),
    );

    const names = [
      "get_overview",
      "get_cores",
      "get_analysis",
      "get_fans",
      "get_temperature_rises",
      "get_usage_profile",
      "get_derived_signals",
      "compare_related",
      "show_fan_curve",
      "simulate_fan_curve",
      "get_database_structure",
      "query_database",
      "start_test",
      "stop_test",
      "other",
    ];
    const input = JSON.stringify({ hours: 2, group_by: ["power", "gpu_power"], name: "Quiet", content: "both" });
    const tool_calls = names.map((name) => ({ id: name, function: { name, arguments: input } }));
    const output = {
      count: 1,
      rows: [1],
      groups: [1, 2],
      single_core_tests: [{ outcome: "passed" }],
      load_bands: [{ load: "idle", share_percent: 80 }],
      temperature_spikes: { per_hour: 3 },
      actual: { surges_per_hour: 9 },
      simulated: { surges_per_hour: 1 },
      foreground_apps: [{ app: "explorer.exe" }],
    };
    const steps = listSteps([
      { role: "assistant", content: null, tool_calls },
      ...names.map((name) => ({ role: "tool" as const, content: JSON.stringify(output), tool_call_id: name })),
    ]);
    expect(steps).toHaveLength(names.length);
    expectEnglish(steps.map((step) => `${step.title} ${step.result ?? ""}`).join("\n"));
  });

  it("formats times, app names and test results in English", () => {
    expect(formatDuration(3_900_000)).toBe("1 h 5 min");
    expect(formatSeconds(300)).toBe("5 min");
    expect(formatApp("explorer.exe ×2")).toBe("File Explorer ×2");
    // 旧录制里保存的是中文名称。
    expect(formatApp("C++ 编译工具")).toBe("C++ build tools");
    expect(describeProgress({ core: 3, remaining_seconds: 100 })).toBe("Testing core 3, about 2 min left");
    for (const outcome of ["passed", "error", "low_load", "crashed"] as const) {
      expectEnglish(describeResult(coreEntry, { ...stability.cores[0], outcome }).label);
    }
    for (const status of ["crashed", "failed", "interrupted"] as const) {
      const last_test: StabilityStatus["last_test"] = { status, message: null, crashed_core: 2 };
      expectEnglish(describeLastTest({ ...stability, last_test })!);
    }
  });
});
