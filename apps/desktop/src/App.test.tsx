import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import App from "./App";
import { formatLocalDateTime } from "./features/sessions/timeline";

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

describe("App 会话列表", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("加载完成后渲染 recorder 的 session 列表", async () => {
    let resolveResponse: ((value: MockResponse) => void) | undefined;

    vi.stubGlobal(
      "fetch",
      vi.fn().mockReturnValue(
        new Promise<MockResponse>((resolve) => {
          resolveResponse = resolve;
        }),
      ),
    );

    render(<App />);

    expect(screen.getByText("正在读取会话列表...")).toBeInTheDocument();

    resolveResponse?.(
      mockJsonResponse([
        {
          session_id: "session-1",
          started_at_utc: "2026-04-16T20:00:00Z",
          ended_at_utc: "2026-04-16T20:05:00Z",
          probe_status: "healthy",
          end_reason: "completed",
        },
      ]),
    );

    const expectedStartedAt = formatLocalDateTime("2026-04-16T20:00:00Z");

    expect(await screen.findByText("session-1")).toBeInTheDocument();
    expect(screen.getByText(expectedStartedAt)).toBeInTheDocument();
    expect(screen.getByText("healthy")).toBeInTheDocument();
    expect(screen.getByText("completed")).toBeInTheDocument();
  });

  it("无 session 时渲染空状态", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(mockJsonResponse([])));

    render(<App />);

    expect(await screen.findByText("当前还没有已录制会话。")).toBeInTheDocument();
  });

  it("请求失败时渲染错误状态", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(mockJsonResponse({ message: "boom" }, 500)));

    render(<App />);

    expect(await screen.findByText("会话列表加载失败，请检查 recorder-agent 是否正在运行。")).toBeInTheDocument();
  });
});
