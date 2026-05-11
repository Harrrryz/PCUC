import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import App from "./App";

type MockResponse = {
  ok: boolean;
  status: number;
  json: () => Promise<unknown>;
};

function mockJsonResponse(payload: unknown, status = 200): MockResponse {
  return {
    ok: status >= 200 && status < 300,
    status,
    json: async () => payload,
  };
}

describe("App review API", () => {
  afterEach(() => {
    window.history.pushState({}, "", "/");
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("会优先读取正式 review 接口，并在 non-Windows runtime 下显示诚实降级提示", async () => {
    window.history.pushState({}, "", "/sessions/session-review");

    const fetchMock = vi.fn().mockImplementation((input: string) => {
      if (input.endsWith("/status")) {
        return Promise.resolve(
          mockJsonResponse({
            sampling: {
              poll_interval_ms: 750,
              probe_enabled: true,
              probe_interval_ms: 1250,
            },
            data_sources: {
              process_events: "healthy",
              foreground_window: "degraded",
              hardware_probe: "unknown",
            },
            runtime: {
              host_os: "linux",
              host_is_windows: false,
              capture_mode: "non-windows-preview",
              foreground_window_support: "degraded",
            },
          }),
        );
      }

      if (input.endsWith("/sessions")) {
        return Promise.resolve(
          mockJsonResponse([
            {
              session_id: "session-review",
              started_at_utc: "2026-04-16T20:00:00Z",
              ended_at_utc: "2026-04-16T20:05:00Z",
              probe_status: "healthy",
              end_reason: "completed",
            },
          ]),
        );
      }

      if (input.endsWith("/sessions/session-review/review-overview")) {
        return Promise.resolve(
          mockJsonResponse({
            session_id: "session-review",
            probe_status: "healthy",
            end_reason: "completed",
            started_at_utc: "2026-04-16T20:00:00Z",
            ended_at_utc: "2026-04-16T20:05:00Z",
            bounds: {
              start_at_utc: "2026-04-16T20:00:00Z",
              end_at_utc: "2026-04-16T20:05:00Z",
            },
            minimap_metric: {
              key: "cpu.package.temp",
              unit: "C",
              points: [
                { timestamp_utc: "2026-04-16T20:00:02Z", value: 65.2 },
                { timestamp_utc: "2026-04-16T20:00:03Z", value: 68.4 },
              ],
            },
            metric_summaries: [
              {
                key: "cpu.package.temp",
                unit: "C",
                display_label: "CPU 温度",
                category_label: "温度",
                latest_value: 68.4,
                min_value: 65.2,
                max_value: 68.4,
              },
            ],
          }),
        );
      }

      if (input.includes("/sessions/session-review/review-window")) {
        return Promise.resolve(
          mockJsonResponse({
            session_id: "session-review",
            bounds: {
              start_at_utc: "2026-04-16T20:00:00Z",
              end_at_utc: "2026-04-16T20:05:00Z",
            },
            metric_series: [
              {
                key: "cpu.package.temp",
                unit: "C",
                points: [
                  { timestamp_utc: "2026-04-16T20:00:02Z", value: 65.2 },
                  { timestamp_utc: "2026-04-16T20:00:03Z", value: 68.4 },
                ],
              },
            ],
            metric_summaries: [
              {
                key: "cpu.package.temp",
                unit: "C",
                display_label: "CPU 温度",
                category_label: "温度",
                latest_value: 68.4,
                min_value: 65.2,
                max_value: 68.4,
              },
            ],
            markers: [
              {
                id: "2026-04-16T20:00:01Z-R23.exe-1001",
                kind: "start",
                label: "R23.exe 启动",
                details: "manual launch",
                process_name: "R23.exe",
                pid: 1001,
                timestamp_utc: "2026-04-16T20:00:01Z",
                severity: "info",
              },
            ],
            anomaly_spans: [],
          }),
        );
      }

      if (input.includes("/sessions/session-review/app-lanes")) {
        return Promise.resolve(
          mockJsonResponse({
            session_id: "session-review",
            bounds: {
              start_at_utc: "2026-04-16T20:00:00Z",
              end_at_utc: "2026-04-16T20:05:00Z",
            },
            lanes: [
              {
                id: "process:R23.exe:1001",
                label: "R23.exe",
                kind: "process",
                segments: [
                  {
                    id: "segment-1",
                    start_at_utc: "2026-04-16T20:00:01Z",
                    end_at_utc: "2026-04-16T20:04:01Z",
                    state: "background",
                  },
                ],
              },
            ],
          }),
        );
      }

      if (input.includes("/sessions/session-review/rankings")) {
        return Promise.resolve(
          mockJsonResponse({
            session_id: "session-review",
            bounds: {
              start_at_utc: "2026-04-16T20:00:00Z",
              end_at_utc: "2026-04-16T20:05:00Z",
            },
            groups: [
              {
                id: "cpu",
                title: "CPU 当前占用 Top（整机口径）",
                status: "insufficient_data",
                empty_state: "当前后端还没有提供进程级 CPU 连续样本。",
                entries: [],
              },
              {
                id: "memory",
                title: "内存（工作集） Top",
                status: "insufficient_data",
                empty_state: "当前后端还没有提供进程级内存连续样本。",
                entries: [],
              },
              {
                id: "thermal",
                title: "温度关联候选",
                status: "insufficient_data",
                empty_state: "当前窗口内没有足够的温度异常证据。",
                entries: [],
              },
              {
                id: "frequency",
                title: "频率下滑候选",
                status: "insufficient_data",
                empty_state: "当前窗口内没有频率下滑关联样本。",
                entries: [],
              },
            ],
          }),
        );
      }

      return Promise.resolve(mockJsonResponse({ message: "not found" }, 404));
    });

    vi.stubGlobal("fetch", fetchMock);

    render(<App />);

    expect(await screen.findByText("全局时间缩略图")).toBeInTheDocument();
    expect(
      await screen.findByText("当前 recorder 不是 Windows host，当前视图按 non-Windows capture 诚实降级。"),
    ).toBeInTheDocument();
    expect(await screen.findByText("当前 host runtime：linux（非 Windows）")).toBeInTheDocument();
    expect(
      await screen.findByText("non-Windows capture 不等于 Windows .exe evidence；这里的应用/进程证据不能按 Windows app 语义解读。"),
    ).toBeInTheDocument();
    expect(
      await screen.findByText("foreground identity 可能退化，前台窗口目前可能只显示 unsupported-non-windows 或其它占位值。"),
    ).toBeInTheDocument();
    expect(fetchMock).toHaveBeenCalledWith(expect.stringContaining("/status"));
    expect(fetchMock).toHaveBeenCalledWith(expect.stringContaining("/sessions/session-review/review-overview"));
    expect(fetchMock).toHaveBeenCalledWith(expect.stringContaining("/sessions/session-review/review-window"));
    expect(fetchMock).toHaveBeenCalledWith(expect.stringContaining("/sessions/session-review/app-lanes"));
    expect(fetchMock).toHaveBeenCalledWith(expect.stringContaining("/sessions/session-review/rankings"));
  });
});
