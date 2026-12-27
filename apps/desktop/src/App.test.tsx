import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";

import App from "./App";
import { at, reviewWindow } from "./test/fixtures";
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
    renderApp();

    expect(await screen.findByText("62 °C")).toBeInTheDocument();
    expect(screen.getByText("2 分 5 秒")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "删除" }));
    expect(fetchMock.mock.calls.some(([, init]) => init?.method === "DELETE")).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "确认删除" }));
    await waitFor(() =>
      expect(fetchMock.mock.calls.some(([url, init]) => init?.method === "DELETE" && url.endsWith("/sessions/s1"))).toBe(true),
    );
  });

  it("explains how to start the recorder when it is offline", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("Failed to fetch")));
    renderApp();

    expect(await screen.findByText("连不上录制器")).toBeInTheDocument();
  });

  it("shows why each temperature rise may have happened", async () => {
    stubRecorder();
    renderApp("/sessions/s1");

    expect(await screen.findByText("▲ 51 → 62 °C")).toBeInTheDocument();
    expect(screen.getByText("正在使用 chrome：哔哩哔哩")).toBeInTheDocument();
    expect(screen.getByText("+120%")).toBeInTheDocument();
    expect(await screen.findByText("Google Chrome ×29")).toBeInTheDocument();

    const showAll = screen.getByRole("button", { name: "显示全程" });
    expect(showAll).toBeDisabled();
  });

  it("does not claim there was no temperature rise without CPU temperature", async () => {
    stubRecorder({
      "/sessions/s1/review-window": { ...reviewWindow, metric_series: [], metric_summaries: [], anomaly_spans: [] },
    });
    renderApp("/sessions/s1");

    expect(await screen.findByText("这次录制没有 CPU 温度，无法判断。")).toBeInTheDocument();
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
