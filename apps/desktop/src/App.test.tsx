import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";

import App from "./App";
import { at, liveStatus, reviewWindow } from "./test/fixtures";
import { ThemeProvider } from "./theme";

const session = {
  session_id: "s1",
  started_at_utc: at(0),
  ended_at_utc: at(125),
  probe_status: "healthy",
  end_reason: "completed",
};
const core = {
  core_index: 6,
  ccd_index: 1,
  apic_core_id: 8,
  bios_offset: -20,
  sample_count: 10,
  loaded_sample_count: 5,
  loaded_effective_clock_mhz: 5180,
  loaded_board_vcore_volts: 1.185,
  loaded_power_watts: 8.6,
  max_effective_clock_mhz: 5200,
  max_temperature_c: 54,
  hardware_error_count: 2,
  clock_below_peers: true,
};

function stubRecorder(overrides: Record<string, unknown> = {}) {
  const responses: Record<string, unknown> = {
    "/live": liveStatus,
    "/live/recording/stop": { session_id: "saved-1" },
    "/live/save-recent": { session_id: null },
    "/sessions/live/review-window": reviewWindow,
    "/sessions/live/rankings": { groups: [] },
    "/sessions/live/core-tuning": { cores: [] },
    "/sessions": [session],
    "/sessions/s1/review-overview": reviewWindow,
    "/sessions/s1/review-window": reviewWindow,
    "/sessions/s1/rankings": {
      groups: [{ id: "cpu", title: "", entries: [{ id: "a", label: "Google Chrome ×29", value_label: "3.0 %" }] }],
    },
    "/sessions/s1/core-tuning": {
      loaded_threshold_percent: 80,
      profile: { note: "PBO", core_offsets: { 6: -20 } },
      cores: [core],
      unassigned_hardware_error_count: 0,
    },
    ...overrides,
  };
  const fetchMock = vi.fn(async (url: string, init?: RequestInit) => {
    const { pathname } = new URL(url);
    if (init?.method === "DELETE") {
      return new Response(null, { status: 204 });
    }
    if (["/live/recording/start", "/live/pause", "/live/resume"].includes(pathname)) {
      return new Response(null, { status: 204 });
    }
    if (init?.method === "PUT") {
      return new Response(init.body as string);
    }
    return pathname in responses
      ? new Response(JSON.stringify(responses[pathname]))
      : new Response(null, { status: 404 });
  });
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

function renderApp(path = "/") {
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <ThemeProvider>
        <MemoryRouter initialEntries={[path]}>
          <App />
        </MemoryRouter>
      </ThemeProvider>
    </QueryClientProvider>,
  );
}

describe("App", () => {
  it("lists recordings and deletes only after confirmation", async () => {
    const fetchMock = stubRecorder();
    renderApp("/recordings");

    expect(await screen.findByText("62 °C")).toBeInTheDocument();
    expect(within(screen.getByRole("table")).getByText("2 分 5 秒")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "删除" }));
    expect(fetchMock.mock.calls.some(([, init]) => init?.method === "DELETE")).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "确认删除" }));
    await waitFor(() =>
      expect(fetchMock.mock.calls.some(([url, init]) => init?.method === "DELETE" && url.endsWith("/sessions/s1"))).toBe(true),
    );
  });

  it("records from the live page and links to the saved recording", async () => {
    const posted = (fetchMock: ReturnType<typeof stubRecorder>) =>
      fetchMock.mock.calls.filter(([, init]) => init?.method === "POST").map(([url]) => new URL(url).pathname);
    const idle = stubRecorder();
    renderApp();
    fireEvent.click(await screen.findByRole("button", { name: "● 开始录制" }));
    await waitFor(() => expect(posted(idle)).toEqual(["/live/recording/start"]));
    cleanup();

    const recording = stubRecorder({ "/live": { ...liveStatus, recording_since_utc: new Date().toISOString() } });
    renderApp();
    fireEvent.click(await screen.findByRole("button", { name: /停止录制/ }));
    expect(await screen.findByRole("link", { name: "查看" })).toHaveAttribute("href", "/sessions/saved-1");
    expect(posted(recording)).toEqual(["/live/recording/stop"]);

    fireEvent.click(screen.getByRole("button", { name: "保存刚才 5 分钟" }));
    expect(await screen.findByText("这段时间没有数据，没有保存。")).toBeInTheDocument();
  });

  it("warns when hardware data is unavailable", async () => {
    stubRecorder({ "/live": { ...liveStatus, probe_status: "degraded" } });
    renderApp();

    expect(await screen.findByText(/可能没有以管理员身份运行/)).toBeInTheDocument();
  });

  it("only requests charted metrics for live data", async () => {
    const fetchMock = stubRecorder();
    renderApp();

    await waitFor(() => {
      const call = fetchMock.mock.calls.find(([url]) => url.includes("/sessions/live/review-window"));
      const params = new URL(call![0]).searchParams;
      expect(params.get("metrics")).toContain("cpu.core.*.effective_clock");
      expect(Date.parse(params.get("end_at_utc")!) - Date.parse(params.get("start_at_utc")!)).toBe(300_000);
    });
  });

  it("explains how to start the recorder when it is offline", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("Failed to fetch")));
    renderApp();

    expect(await screen.findByText(/start-phase2-recorder/)).toBeInTheDocument();
  });

  it("shows one rise at a time and explains it in a dialog", async () => {
    const [latest] = reviewWindow.anomaly_spans;
    const earlier = {
      ...latest,
      id: "rise-0",
      start_at_utc: at(0),
      end_at_utc: at(1),
      start_value: 45,
      peak_value: 55,
      usage_increases: [{ app: "MsMpEng.exe", increase_percent: 89 }],
    };
    stubRecorder({
      "/sessions/s1/review-window": { ...reviewWindow, anomaly_spans: [earlier, latest] },
    });
    renderApp("/sessions/s1");

    const rise = await screen.findByRole("button", { name: /51 → 62°C/ });
    expect(rise).toHaveTextContent("可能是 chrome");
    expect(rise).not.toHaveTextContent("哔哩哔哩");
    expect(screen.queryByText("45 → 55°C")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "展开全部 2 次" }));
    expect(screen.getByText("可能是 Windows Defender 杀毒")).toBeInTheDocument();

    fireEvent.click(rise);
    const dialog = within(screen.getByRole("dialog", { name: "升温详情" }));
    expect(dialog.getByText("1 秒升了 11°C")).toBeInTheDocument();
    expect(dialog.getByText("多用了 1.2 个核心")).toBeInTheDocument();
    fireEvent.click(await dialog.findByRole("button", { name: /45 → 55°C/ }));
    expect(dialog.getByText("多用了 0.9 个核心")).toBeInTheDocument();
    fireEvent.click(dialog.getByRole("button", { name: "关闭" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("shows current values and switches charts", async () => {
    stubRecorder();
    renderApp("/sessions/s1");
    expect(await screen.findByText("Google Chrome ×29")).toBeInTheDocument();

    // 顶部数字是时间段末尾的值，不是最高值；点击后切换图表。
    const chartMetrics = within(screen.getByRole("radiogroup", { name: "图表指标" }));
    const temperature = chartMetrics.getByRole("radio", { name: "温度" });
    expect(temperature).toHaveTextContent("60°C");
    expect(temperature).toBeChecked();
    fireEvent.click(chartMetrics.getByRole("radio", { name: "CPU 频率" }));
    expect(screen.getByRole("img", { name: "CPU 频率和正在使用的软件" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "显示全程" })).not.toBeInTheDocument();
  });

  it("does not claim there was no temperature rise without CPU temperature", async () => {
    stubRecorder({
      "/sessions/s1/review-window": { ...reviewWindow, metric_series: [], metric_summaries: [], anomaly_spans: [] },
    });
    renderApp("/sessions/s1");

    expect(await screen.findByText("没有 CPU 温度数据，无法判断。")).toBeInTheDocument();
  });

  it("edits BIOS offsets in the core tuning view", async () => {
    const fetchMock = stubRecorder();
    renderApp("/sessions/s1");
    fireEvent.click(await screen.findByRole("radio", { name: "核心调校" }));

    const offset = await screen.findByLabelText("核心 6 BIOS 偏移");
    expect(offset).toHaveValue("-20");
    expect(screen.getByText("⚠ 2")).toBeInTheDocument();
    fireEvent.change(offset, { target: { value: "abc" } });
    expect(screen.getByRole("button", { name: "保存 BIOS 设置" })).toBeDisabled();
    fireEvent.change(offset, { target: { value: "-30" } });
    fireEvent.click(screen.getByRole("button", { name: "保存 BIOS 设置" }));

    await screen.findByText("已保存");
    const put = fetchMock.mock.calls.find(([, init]) => init?.method === "PUT");
    expect(JSON.parse(put![1]!.body as string)).toEqual({ note: "PBO", core_offsets: { 6: -30 } });
  });

  it("switches and remembers the theme", () => {
    stubRecorder();
    renderApp("/settings");
    expect(document.documentElement.dataset.theme).toBe("light");

    fireEvent.click(screen.getByRole("radio", { name: "深色" }));

    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(localStorage.getItem("pcuc-theme")).toBe("dark");
  });
});
