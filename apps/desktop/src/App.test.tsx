import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";

import App from "./App";
import { clearChat } from "./chat";
import { analysis, appUsage, at, coreEntry, cpuLimits, gpuError, liveStatus, reviewWindow, stability } from "./test/fixtures";
import { ThemeProvider } from "./theme";

const session = {
  session_id: "s1",
  started_at_utc: at(0),
  ended_at_utc: at(125),
  probe_status: "healthy",
  end_reason: "completed",
};
const core = {
  ...coreEntry,
  core_index: 6,
  ccd_index: 1,
  bios_offset: -20,
  hardware_error_count: 2,
};

function stubRecorder(overrides: Record<string, unknown> = {}) {
  const responses: Record<string, unknown> = {
    "/live": liveStatus,
    "/live/recording/stop": { session_id: "saved-1" },
    "/live/save-recent": { session_id: null },
    "/sessions/live/review-window": reviewWindow,
    "/sessions/live/rankings": { groups: [] },
    "/sessions/live/app-usage": appUsage,
    "/sessions/s1/app-usage": appUsage,
    "/sessions/s1/analysis": analysis,
    "/status": { runtime: { cpu_name: "Ryzen 9" } },
    "/sessions/live/tuning-profile": { note: "", core_offsets: { 0: -25 }, offsets_since_utc: at(1) },
    "/sessions/live/core-tuning": {
      loaded_threshold_percent: 80,
      cpu_limits: cpuLimits,
      profile: { note: "", core_offsets: { 0: -25 }, offsets_since_utc: at(1) },
      cores: [coreEntry],
      unassigned_hardware_error_count: 0,
    },
    "/ai/settings": { base_url: "https://api.deepseek.com", model: "deepseek-v4-pro", about: "", has_key: true },
    "/autostart": { enabled: true },
    "/taskbar": { items: ["cpu_temperature"] },
    "/stability": stability,
    "/stability/tools": { cinebench: "C:/R23/Cinebench.exe", corecycler: "C:/cc/script-corecycler.ps1" },
    "/sessions": [session],
    "/sessions/s1/review-overview": reviewWindow,
    "/sessions/s1/review-window": reviewWindow,
    "/sessions/s1/rankings": {
      groups: [
        { id: "cpu", title: "", entries: [{ id: "a", label: "Google Chrome ×29", value_label: "3.0 %", reason: "" }] },
        { id: "gpu", title: "", entries: [{ id: "b", label: "game.exe", value_label: "70.0 %", reason: "3D 渲染" }] },
      ],
    },
    "/sessions/s1/core-tuning": {
      loaded_threshold_percent: 80,
      cpu_limits: cpuLimits,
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
    if (
      ["/live/recording/start", "/live/pause", "/live/resume"].includes(pathname) ||
      (/^\/(stability|setup)\//.test(pathname) && init?.method)
    ) {
      return new Response(null, { status: 204 });
    }
    if (pathname === "/ai/chat") {
      return new Response((responses[pathname] as object[]).map((event) => JSON.stringify(event)).join("\n"));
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

async function openTimeline() {
  renderApp("/sessions/s1");
  fireEvent.click(await screen.findByRole("radio", { name: "时间轴" }));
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
      expect(
        fetchMock.mock.calls.some(([url, init]) => init?.method === "DELETE" && url.endsWith("/sessions/s1")),
      ).toBe(true),
    );
  });

  it("deletes the selected recordings together but never a running one", async () => {
    const others = [
      { ...session, session_id: "s2", started_at_utc: at(200), ended_at_utc: at(300) },
      { ...session, session_id: "s3", started_at_utc: at(400), ended_at_utc: null },
    ];
    const fetchMock = stubRecorder({ "/sessions": [session, ...others] });
    renderApp("/recordings");

    fireEvent.click(await screen.findByRole("checkbox", { name: "全选" }));
    expect(screen.getAllByRole("checkbox")).toHaveLength(3);
    fireEvent.click(screen.getByRole("button", { name: "删除 2 个" }));
    const deleted = () =>
      fetchMock.mock.calls.filter(([, init]) => init?.method === "DELETE").map(([url]) => new URL(url).pathname);
    expect(deleted()).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "确认删除 2 个" }));
    await waitFor(() => expect(deleted()).toEqual(["/sessions/s1", "/sessions/s2"]));
  });

  it("checks the hardware first and offers the missing driver", async () => {
    localStorage.clear();
    const setup = { cpu_name: "Ryzen 9", is_amd: true, is_elevated: true, has_pawnio: false, can_install_pawnio: true };
    const fetchMock = stubRecorder({
      "/setup": setup,
      "/sessions/live/review-window": { ...reviewWindow, metric_series: [] },
    });
    renderApp();

    fireEvent.click((await screen.findAllByRole("button", { name: "安装驱动" }))[0]);
    await waitFor(() => expect(fetchMock.mock.calls.some(([url]) => url.endsWith("/setup/driver"))).toBe(true));
    expect(screen.getByRole("button", { name: "去 AMD 官网下载" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "开始使用" }));
    expect(await screen.findByRole("heading", { name: "实时" })).toBeInTheDocument();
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

  it("shows GPU driver errors only when there are any", async () => {
    stubRecorder({ "/sessions/live/gpu-errors": [{ ...gpuError, gpu_app: null, clock_mhz: null }] });
    renderApp();
    expect(await screen.findByText("显卡驱动报错")).toBeInTheDocument();
    // 不知道谁在用显卡时，显示当时在用的软件；没有的读数不显示。
    expect(screen.getByText("0.925 V · 63 °C · 242 W")).toBeInTheDocument();
    cleanup();

    stubRecorder({ "/sessions/s1/analysis": { ...analysis, gpu_errors: [gpuError] } });
    renderApp("/sessions/s1");
    expect(await screen.findByText("2,910 MHz · 0.925 V · 63 °C · 242 W")).toBeInTheDocument();
    cleanup();

    stubRecorder({ "/sessions/s1/gpu-errors": [] });
    renderApp("/sessions/s1");
    expect(await screen.findByText("核心频率分布")).toBeInTheDocument();
    expect(screen.queryByText("显卡驱动报错")).not.toBeInTheDocument();
  });

  it("switches the live page between CPU and GPU", async () => {
    const [cpuRise] = reviewWindow.anomaly_spans;
    const gpuRise = { ...cpuRise, id: "gpu-1", device: "gpu", usage_increases: [{ app: "game.exe", increase_percent: 93 }] };
    const usage = { ...appUsage, apps: [{ app: "game.exe", average_percent: 90, values: [90, 90, 90, null] }] };
    const fetchMock = stubRecorder({
      "/sessions/live/review-window": { ...reviewWindow, anomaly_spans: [cpuRise, gpuRise] },
      "/sessions/live/app-usage": usage,
    });
    renderApp();

    expect(await screen.findByRole("button", { name: /可能是 chrome/ })).toBeInTheDocument();
    const device = screen.getByRole("radiogroup", { name: "看 CPU 还是显卡" });
    expect(within(device).getByRole("radio", { name: "CPU" })).toBeChecked();
    expect(screen.queryByText("可能是 game")).not.toBeInTheDocument();

    fireEvent.click(within(device).getByRole("radio", { name: "显卡" }));
    expect(screen.getByRole("radio", { name: "显卡温度" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /可能是 game/ })).toBeInTheDocument();
    expect(screen.queryByText("可能是 chrome")).not.toBeInTheDocument();
    expect(screen.getByText("显卡各部分")).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "核心" })).not.toBeInTheDocument();
    expect(await screen.findByRole("heading", { name: "显卡软件占用" })).toBeInTheDocument();
    expect(fetchMock.mock.calls.some(([url]) => /app-usage.*device=gpu/.test(url))).toBe(true);
  });

  it("explains how to start the recorder when it is offline", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("Failed to fetch")));
    renderApp();

    expect(await screen.findByText(/录制器没有在运行/)).toBeInTheDocument();
  });

  it("shows one rise at a time and explains it in a dialog", async () => {
    const [latest] = reviewWindow.anomaly_spans;
    const earlier = {
      ...latest,
      id: "rise-0",
      start_at_utc: at(0),
      end_at_utc: at(1),
      device: "cpu",
      start_value: 45,
      peak_value: 55,
      usage_increases: [{ app: "MsMpEng.exe", increase_percent: 89 }],
    };
    stubRecorder({
      "/sessions/s1/review-window": { ...reviewWindow, anomaly_spans: [earlier, latest] },
    });
    await openTimeline();

    const rise = await screen.findByRole("button", { name: /51 → 62°C/ });
    expect(rise).toHaveTextContent("可能是 chrome");
    expect(rise).not.toHaveTextContent("哔哩哔哩");
    expect(screen.queryByText("45 → 55°C")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "展开全部 2 次" }));
    expect(screen.getByText("可能是 Windows Defender 杀毒")).toBeInTheDocument();

    fireEvent.click(rise);
    const dialog = within(screen.getByRole("dialog", { name: "升温详情" }));
    expect(dialog.getByText("CPU 1 秒升了 11°C")).toBeInTheDocument();
    expect(dialog.getByText("多用了 1.2 个核心")).toBeInTheDocument();
    fireEvent.click(await dialog.findByRole("button", { name: /45 → 55°C/ }));
    expect(dialog.getByText("多用了 0.9 个核心")).toBeInTheDocument();
    fireEvent.click(dialog.getByRole("button", { name: "关闭" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("analyses a whole recording and compares it with another", async () => {
    const other = { ...session, session_id: "s2", started_at_utc: at(30) };
    const fetchMock = stubRecorder({ "/sessions": [session, other], "/sessions/s2/analysis": analysis });
    renderApp("/sessions/s1");

    expect(await screen.findByText("CCD0 CO -25，CCD1 CO -30")).toBeInTheDocument();
    expect(screen.getByText("1 / 2")).toBeInTheDocument();
    expect(screen.getByText(/碰到约 3 秒/)).toBeInTheDocument();
    expect(screen.getByText(/没有记录上限/)).toBeInTheDocument();
    // 只有一个点时看不出关系。
    expect(screen.getByRole("img", { name: "频率和电压的关系" })).toBeInTheDocument();
    expect(screen.queryByRole("img", { name: "功耗和温度的关系" })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Steam" }));
    expect(screen.getByText("同时变忙：Windows Defender 杀毒 多用 0.9 个核心")).toBeInTheDocument();
    const defender = await screen.findByRole("button", { name: "Windows Defender 杀毒" });
    fireEvent.click(defender);
    expect(defender).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(screen.getByRole("radio", { name: "平均占用" }));
    expect(screen.getByRole("heading", { name: "平均占用" })).toBeInTheDocument();

    expect(screen.queryByText("对比（虚线）")).not.toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("对比"), { target: { value: "s2" } });
    expect(await screen.findAllByText("对比（虚线）")).toHaveLength(2);
    expect(fetchMock.mock.calls.some(([url]) => url.endsWith("/sessions/s2/analysis"))).toBe(true);
  });

  it("lists the software running while a core was in a clock band", async () => {
    const fetchMock = stubRecorder({
      "/sessions/s1/band-software": {
        seconds: 3_695,
        apps: [
          { app: "steam.exe", average_percent: 2 },
          { app: "MsMpEng.exe", average_percent: 3 },
          { app: "steamwebhelper.exe", average_percent: 1.5 },
        ],
        foreground: [{ app: "chrome.exe", seconds: 120 }],
      },
    });
    renderApp("/sessions/s1");

    fireEvent.click(await screen.findByRole("button", { name: "核心 0，5.2–5.4，1.0 小时" }));
    const dialog = within(screen.getByRole("dialog", { name: "当时的软件" }));
    expect((await dialog.findAllByRole("listitem")).map((item) => item.textContent)).toEqual([
      "Steam3.5%",
      "Windows Defender 杀毒3.0%",
      "chrome2 分",
    ]);
    const [url] = fetchMock.mock.calls.find(([url]) => url.includes("/band-software"))!;
    expect(new URL(url).search).toBe("?core=0&band=2");
    fireEvent.click(dialog.getByRole("button", { name: "关闭" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("only shows software for recordings without hardware data", async () => {
    stubRecorder({ "/sessions/s1/analysis": { ...analysis, cores: [], limits: [], foreground_apps: [] } });
    renderApp("/sessions/s1");

    expect(await screen.findByText(/没有硬件数据/)).toBeInTheDocument();
    expect(screen.queryByText("全核满载")).not.toBeInTheDocument();
    expect(await screen.findByRole("img", { name: "CPU 软件占用" })).toBeInTheDocument();
  });

  it("shows app usage on the live page and slows down when nobody is there", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const fetchMock = stubRecorder();
      renderApp();
      expect(await screen.findByRole("img", { name: "CPU 软件占用" })).toBeInTheDocument();
      const refreshes = async (ms: number) => {
        const count = () => fetchMock.mock.calls.filter(([url]) => url.includes("/sessions/live/review-window")).length;
        const before = count();
        await vi.advanceTimersByTimeAsync(ms);
        return count() - before;
      };

      expect(await refreshes(30_000)).toBeGreaterThan(10);
      await refreshes(120_000);
      expect(await refreshes(30_000)).toBeLessThanOrEqual(2);
      fireEvent.pointerMove(window);
      expect(await refreshes(30_000)).toBeGreaterThan(10);

      // 切到别的软件后放慢，切回来恢复。
      fireEvent.blur(window);
      await refreshes(6_000);
      const inBackground = await refreshes(30_000);
      expect(inBackground).toBeGreaterThanOrEqual(5);
      expect(inBackground).toBeLessThanOrEqual(7);
      fireEvent.focus(window);
      expect(await refreshes(30_000)).toBeGreaterThan(10);
    } finally {
      vi.useRealTimers();
    }
  });

  it("ranks apps by GPU usage", async () => {
    stubRecorder();
    await openTimeline();
    await screen.findByText("Google Chrome ×29");

    const usage = screen.getByRole("radiogroup", { name: "占用类型" });
    fireEvent.click(within(usage).getByRole("radio", { name: "显卡" }));
    expect(screen.getByText("70.0 %")).toBeInTheDocument();
    expect(screen.getByTitle(/3D 渲染/)).toHaveTextContent("game");
    expect(screen.queryByText("Google Chrome ×29")).not.toBeInTheDocument();
  });

  it("shows current values and switches charts", async () => {
    stubRecorder();
    await openTimeline();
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
    await openTimeline();

    expect(await screen.findByText("没有 CPU 温度数据，无法判断。")).toBeInTheDocument();
  });

  it("shows live results and copies a report for AI", async () => {
    const fetchMock = stubRecorder();
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { clipboard: { writeText } }));
    renderApp("/tuning");

    expect(await screen.findByRole("heading", { name: "没有硬件错误" })).toBeInTheDocument();
    expect(screen.getByText("自动读取 CO 值")).toBeInTheDocument();
    expect(screen.getByText(/满载受限于：功耗上限/)).toBeInTheDocument();
    // 不分析 BIOS 偏移变化之前的数据。
    const [url] = fetchMock.mock.calls.find(([url]) => url.includes("/sessions/live/core-tuning"))!;
    expect(new URL(url).searchParams.get("start_at_utc")).toBe(at(1));

    fireEvent.click(screen.getByRole("button", { name: "复制给 AI" }));
    expect(await screen.findByRole("button", { name: "已复制" })).toBeInTheDocument();
    expect(writeText.mock.calls[0][0]).toContain("CPU：Ryzen 9");
  });

  it("opens a recording in the tuning page and corrects its offsets", async () => {
    const fetchMock = stubRecorder();
    renderApp("/sessions/s1");
    fireEvent.click(await screen.findByRole("link", { name: "分析核心" }));

    expect(await screen.findByText("核心 6 报过硬件错误")).toBeInTheDocument();
    expect(screen.getByLabelText("分析的数据")).toHaveValue("s1");
    expect(screen.queryByText(/往回调|建议/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "修改" }));
    const offset = screen.getByLabelText("核心 6 CO 降压");
    fireEvent.change(offset, { target: { value: "abc" } });
    expect(screen.getByRole("button", { name: "保存" })).toBeDisabled();
    fireEvent.change(offset, { target: { value: "-30" } });
    fireEvent.click(screen.getByRole("button", { name: "保存" }));

    await waitFor(() => expect(screen.queryByLabelText("核心 6 CO 降压")).not.toBeInTheDocument());
    const put = fetchMock.mock.calls.find(([, init]) => init?.method === "PUT");
    expect(JSON.parse(put![1]!.body as string)).toEqual({ note: "PBO", core_offsets: { 6: -30 } });
  });

  it("explains recordings without core data and reminds to resume a paused recorder", async () => {
    stubRecorder({
      "/live": { ...liveStatus, is_paused: true },
      "/sessions": [{ ...session, probe_status: "disabled" }],
      "/sessions/s1/core-tuning": { cores: [] },
    });
    renderApp("/tuning?session=s1");
    expect(await screen.findByText(/请选别的录制/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "复制给 AI" })).not.toBeInTheDocument();

    const source = screen.getByLabelText("分析的数据");
    await waitFor(() => expect(source).toHaveValue("s1"));
    fireEvent.change(source, { target: { value: "live" } });
    expect(await screen.findByText(/先点左下角的“继续记录”/)).toBeInTheDocument();
  });

  const twoCores = {
    loaded_threshold_percent: 80,
    cpu_limits: cpuLimits,
    profile: { note: "", core_offsets: { 0: -25, 6: -20 } },
    cores: [coreEntry, core],
    unassigned_hardware_error_count: 0,
  };

  it("starts a stability test for the cores that need it", async () => {
    const fetchMock = stubRecorder({ "/sessions/live/core-tuning": twoCores });
    renderApp("/tuning");

    expect(await screen.findByText("2 分没出错")).toBeInTheDocument();
    expect(screen.getByText("没测过")).toBeInTheDocument();
    expect(screen.getByText(/R23 多核 27,?813 分/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "测试…" }));
    const dialog = within(screen.getByRole("dialog", { name: "稳定性测试" }));
    expect(dialog.getByText("大约 7 分")).toBeInTheDocument();
    expect(dialog.getByRole("radio", { name: "改过或没通过的 1 个" })).toBeChecked();
    const start = dialog.getByRole("button", { name: "开始测试" });
    await waitFor(() => expect(start).toBeEnabled());
    fireEvent.click(start);

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const [, init] = fetchMock.mock.calls.find(([url]) => url.endsWith("/stability/start"))!;
    expect(JSON.parse(init!.body as string)).toEqual({ multi_seconds: 300, core_seconds: 120, cores: [6] });
  });

  it("shows the progress of a running test and stops it", async () => {
    const fetchMock = stubRecorder({
      "/stability": { ...stability, active: { kind: "test", core: 6, remaining_seconds: 2_350 } },
    });
    renderApp("/tuning");

    const progress = within(await screen.findByText(/正在测核心 6，大约还剩 40 分/));
    expect(screen.getByRole("button", { name: "测试…" })).toBeDisabled();
    fireEvent.click(progress.getByRole("button", { name: "停止" }));
    await waitFor(() => expect(fetchMock.mock.calls.some(([url]) => url.endsWith("/stability/stop"))).toBe(true));
  });

  it("turns off starting with Windows", async () => {
    const fetchMock = stubRecorder();
    renderApp("/settings");
    fireEvent.click(await screen.findByRole("radio", { name: "关" }));
    await waitFor(() =>
      expect(
        fetchMock.mock.calls.some(
          ([url, init]) => init?.method === "PUT" && url.endsWith("/autostart") && init.body === '{"enabled":false}',
        ),
      ).toBe(true),
    );
  });

  it("chooses which numbers the taskbar shows", async () => {
    const fetchMock = stubRecorder();
    renderApp("/settings");
    const saved = () =>
      fetchMock.mock.calls
        .filter(([url, init]) => init?.method === "PUT" && url.endsWith("/taskbar"))
        .map(([, init]) => JSON.parse(init!.body as string));

    expect(await screen.findByRole("checkbox", { name: "CPU 温度" })).toBeChecked();
    fireEvent.click(screen.getByRole("checkbox", { name: "显卡温度" }));
    await waitFor(() => expect(saved()).toEqual([{ items: ["cpu_temperature", "gpu_temperature"] }]));
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "CPU 温度" })).toBeEnabled());
    fireEvent.click(screen.getByRole("checkbox", { name: "CPU 温度" }));
    await waitFor(() => expect(saved()[1]).toEqual({ items: [] }));
  });

  it("sends people without the test tools to the settings", async () => {
    const fetchMock = stubRecorder({
      "/stability": { ...stability, last_test: { status: "crashed", message: null, crashed_core: 6 } },
      "/stability/tools": { cinebench: null, corecycler: "C:/cc/script-corecycler.ps1" },
    });
    renderApp("/tuning");

    expect(await screen.findByText("上次测到核心 6 时电脑死机或意外重启了。")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "测试…" }));
    fireEvent.click(await screen.findByRole("link", { name: "去设置里下载" }));

    expect(await screen.findByText("已找到")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "下载（250 MB）" }));
    await waitFor(() =>
      expect(fetchMock.mock.calls.some(([url]) => url.endsWith("/stability/tools/cinebench/download"))).toBe(true),
    );
    fireEvent.click(screen.getByRole("button", { name: "我已经有了" }));
    fireEvent.change(screen.getByLabelText("Cinebench R23 的位置"), { target: { value: '"C:\\R23"' } });
    fireEvent.click(screen.getByRole("button", { name: "确定" }));
    await waitFor(() => {
      const [, init] = fetchMock.mock.calls.find(([, options]) => options?.method === "PUT")!;
      expect(init!.body).toBe(JSON.stringify({ path: "C:\\R23" }));
    });
  });

  it("chats with the AI and sends the whole history back unchanged", async () => {
    clearChat();
    const lookup = [
      {
        role: "assistant",
        content: "",
        reasoning_content: "想",
        tool_calls: [{ id: "c1", function: { name: "get_fans", arguments: "{}" } }],
      },
      { role: "tool", tool_call_id: "c1", content: "{}" },
    ];
    const reply = {
      role: "assistant",
      content: "**65°C**，平时 55~65，偶尔 50~60，[正常](https://evil.example) ![图](https://evil.example/x.png)",
    };
    const fetchMock = stubRecorder({
      "/ai/chat": [
        { type: "thinking" },
        ...lookup.map((message) => ({ type: "message", message })),
        { type: "text", text: reply.content },
        { type: "done", messages: [...lookup, reply] },
      ],
    });
    renderApp("/ai");

    fireEvent.click(await screen.findByRole("button", { name: "平时风扇忽快忽慢，怎么调？" }));
    // 回答完成后，停止按钮才会变回发送。
    await screen.findByRole("button", { name: "发送" });
    expect(screen.getByText("65°C")).toBeInTheDocument();
    expect(document.querySelector(".answer")).toHaveTextContent("平时 55~65，偶尔 50~60");
    // AI 写的链接和图片不能打开网页或发出请求。
    expect(document.querySelector(".answer a, .answer img")).toBeNull();
    expect(screen.queryByText("想")).not.toBeInTheDocument();
    expect(screen.getByText("查了 1 项数据")).toBeInTheDocument();
    expect(screen.getByText("查看风扇和温度的关系")).toBeInTheDocument();

    const input = screen.getByLabelText("问题");
    fireEvent.change(input, { target: { value: "再说说" } });
    fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
    const chats = () => fetchMock.mock.calls.filter(([url]) => url.endsWith("/ai/chat"));
    expect(chats()).toHaveLength(1);
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(chats()).toHaveLength(2));
    const { messages } = JSON.parse(chats()[1][1]!.body as string);
    expect(messages.slice(1)).toEqual([...lookup, reply, { role: "user", content: "再说说" }]);

    fireEvent.click(await screen.findByRole("button", { name: "新对话" }));
    expect(screen.getByText("想调什么？")).toBeInTheDocument();
  });

  it("shows a test started from the chat and lets the user stop it", async () => {
    clearChat();
    const fetchMock = stubRecorder({
      "/stability": { ...stability, active: { kind: "test", core: 6, remaining_seconds: 700 } },
    });
    renderApp("/ai");

    const progress = within(await screen.findByText(/正在测核心 6/));
    fireEvent.click(progress.getByRole("button", { name: "停止" }));
    await waitFor(() => expect(fetchMock.mock.calls.some(([url]) => url.endsWith("/stability/stop"))).toBe(true));
  });

  it("keeps a failed question so that it can be asked again", async () => {
    clearChat();
    const fetchMock = stubRecorder({
      "/ai/chat": [
        { type: "text", text: "说到一半" },
        { type: "error", message: "AI 账户余额不足，请先充值" },
      ],
    });
    renderApp("/ai");

    fireEvent.click(await screen.findByRole("button", { name: "对比最近两次录制" }));
    expect(await screen.findByText("AI 账户余额不足，请先充值")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "重新回答" }));
    const chats = () => fetchMock.mock.calls.filter(([url]) => url.endsWith("/ai/chat"));
    await waitFor(() => expect(chats()).toHaveLength(2));
    const { messages } = JSON.parse(chats()[1][1]!.body as string);
    expect(messages).toEqual([{ role: "user", content: "对比最近两次录制" }]);
    clearChat();
  });

  it("asks for an API key first and never shows a saved one", async () => {
    const settings = { base_url: "https://api.deepseek.com", model: "deepseek-v4-pro", about: "", has_key: false };
    const fetchMock = stubRecorder({ "/ai/settings": settings });
    renderApp("/ai");

    fireEvent.click(await screen.findByRole("link", { name: "去设置" }));
    const key = await screen.findByLabelText("API key");
    expect(key).toHaveAttribute("type", "password");
    fireEvent.change(key, { target: { value: "sk-1" } });
    fireEvent.change(screen.getByLabelText("我的情况"), { target: { value: "风冷" } });
    fireEvent.click(screen.getByRole("button", { name: "保存" }));
    await waitFor(() => {
      const [, init] = fetchMock.mock.calls.find(([, options]) => options?.method === "PUT")!;
      expect(JSON.parse(init!.body as string)).toEqual({
        base_url: "https://api.deepseek.com",
        model: "deepseek-v4-pro",
        about: "风冷",
        api_key: "sk-1",
      });
    });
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
