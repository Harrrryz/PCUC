import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import App from "./App";
import {
  buildDetailTimelineBounds,
  formatLocalClock,
  formatLocalDateTime,
} from "./features/sessions/timeline";
import { buildReviewWorkspaceData } from "./features/sessions/workspace";
import type { SessionSummary, SessionTimeline } from "./shared/contracts";

type MockResponse = {
  ok: boolean;
  status: number;
  json: () => Promise<unknown>;
};

type ReviewRouteFailure = "overview" | "window" | "app-lanes" | "rankings";

function mockJsonResponse(payload: unknown, status = 200): MockResponse {
  return {
    ok: status >= 200 && status < 300,
    status,
    json: async () => payload,
  };
}

function toWireMetricSeries(
  series: NonNullable<ReturnType<typeof buildReviewWorkspaceData>["overview"]["minimapMetric"]>,
) {
  return {
    key: series.key,
    unit: series.unit,
    points: series.points.map(([timestampUtc, value]) => ({
      timestamp_utc: timestampUtc,
      value,
    })),
  };
}

function toWireBounds(bounds: { startMs: number; endMs: number }) {
  return {
    start_at_utc: new Date(bounds.startMs).toISOString(),
    end_at_utc: new Date(bounds.endMs).toISOString(),
  };
}

function toWireMetricSummaries(
  summaries: ReturnType<typeof buildReviewWorkspaceData>["overview"]["metricSummaries"],
) {
  return summaries.map((summary) => ({
    key: summary.key,
    unit: summary.unit,
    display_label: summary.displayLabel,
    category_label: summary.categoryLabel,
    latest_value: summary.latestValue,
    min_value: summary.minValue,
    max_value: summary.maxValue,
  }));
}

function toWireMarkers(markers: ReturnType<typeof buildReviewWorkspaceData>["window"]["markers"]) {
  return markers.map((marker) => ({
    id: marker.id,
    kind: marker.kind,
    label: marker.label,
    details: marker.details,
    process_name: marker.processName,
    pid: marker.pid,
    timestamp_utc: marker.timestampUtc,
    severity: marker.severity,
  }));
}

function toWireAnomalySpans(
  spans: ReturnType<typeof buildReviewWorkspaceData>["window"]["anomalySpans"],
) {
  return spans.map((span) => ({
    id: span.id,
    label: span.label,
    start_at_utc: span.startAtUtc,
    end_at_utc: span.endAtUtc,
    severity: span.severity,
  }));
}

function toWireAppLanes(
  sessionId: string,
  bounds: { startMs: number; endMs: number },
  appLanes: ReturnType<typeof buildReviewWorkspaceData>["appLanes"],
) {
  return {
    session_id: sessionId,
    bounds: toWireBounds(bounds),
    lanes: appLanes.lanes.map((lane) => ({
      id: lane.id,
      label: lane.label,
      kind: lane.kind,
      segments: lane.segments.map((segment) => ({
        id: segment.id,
        start_at_utc: segment.startAtUtc,
        end_at_utc: segment.endAtUtc,
        state: segment.state,
      })),
    })),
  };
}

function toWireRankings(
  sessionId: string,
  bounds: { startMs: number; endMs: number },
  rankings: ReturnType<typeof buildReviewWorkspaceData>["rankings"],
) {
  return {
    session_id: sessionId,
    bounds: toWireBounds(bounds),
    groups: rankings.groups.map((group) => ({
      id: group.id,
      title: group.title,
      status: group.status,
      empty_state: group.emptyState,
      entries: group.entries.map((entry) => ({
        id: entry.id,
        label: entry.label,
        value_label: entry.valueLabel,
        reason: entry.reason,
      })),
    })),
  };
}

function buildReviewPayload(
  session: SessionSummary,
  timeline: SessionTimeline,
  startAtUtc?: string | null,
  endAtUtc?: string | null,
) {
  const fullBounds = buildDetailTimelineBounds(session, timeline);
  const visibleBounds =
    startAtUtc && endAtUtc
      ? {
          startMs: Date.parse(startAtUtc),
          endMs: Date.parse(endAtUtc),
        }
      : fullBounds;
  const workspace = buildReviewWorkspaceData({
    session,
    timeline,
    visibleBounds,
  });

  return {
    overview: {
      session_id: workspace.overview.sessionId,
      probe_status: timeline.probe_status,
      end_reason: timeline.end_reason,
      started_at_utc: session.started_at_utc,
      ended_at_utc: session.ended_at_utc,
      bounds: toWireBounds(fullBounds),
      minimap_metric: workspace.overview.minimapMetric
        ? toWireMetricSeries(workspace.overview.minimapMetric)
        : null,
      metric_summaries: toWireMetricSummaries(workspace.overview.metricSummaries),
    },
    window: {
      session_id: workspace.overview.sessionId,
      bounds: toWireBounds(visibleBounds),
      metric_series: workspace.window.metricSeries.map((series) => toWireMetricSeries(series)),
      metric_summaries: toWireMetricSummaries(workspace.window.metricSummaries),
      markers: toWireMarkers(workspace.window.markers),
      anomaly_spans: toWireAnomalySpans(workspace.window.anomalySpans),
    },
    appLanes: toWireAppLanes(workspace.overview.sessionId, visibleBounds, workspace.appLanes),
    rankings: toWireRankings(workspace.overview.sessionId, visibleBounds, workspace.rankings),
  };
}

function buildCurrentWindowLabel(startAtUtc: string, endAtUtc: string): string {
  return `当前窗口：${formatLocalDateTime(startAtUtc)} - ${formatLocalDateTime(endAtUtc)}`;
}

function buildExportPayload(session: SessionSummary, timeline: SessionTimeline) {
  const payload = buildReviewPayload(session, timeline);

  return {
    session,
    events: timeline.events,
    telemetry: timeline.telemetry.map((sample) => ({
      timestamp_utc: sample.timestamp_utc,
      key: sample.key,
      value: sample.value,
      unit: sample.unit,
      quality_flag: sample.quality_flag,
    })),
    process_samples: [],
    analysis_bundle: {
      session_summary: session,
      metric_summary: {
        bounds: payload.window.bounds,
        items: payload.window.metric_summaries,
      },
      anomaly_candidates: payload.window.anomaly_spans.map((span) => ({
        id: span.id,
        label: span.label,
        severity: span.severity,
        start_at_utc: span.start_at_utc,
        end_at_utc: span.end_at_utc,
        evidence_ref_ids: payload.window.metric_summaries
          .filter((summary) => span.label.startsWith(summary.display_label))
          .map((summary) => `metric-summary:${summary.key}`),
      })),
      evidence_refs: payload.window.metric_summaries.map((summary) => ({
        id: `metric-summary:${summary.key}`,
        kind: "metric_summary",
        source: "review_window.metric_summaries",
        label: summary.display_label,
        start_at_utc: payload.window.bounds.start_at_utc,
        end_at_utc: payload.window.bounds.end_at_utc,
        metric_key: summary.key,
        process_name: null,
        pid: null,
      })),
    },
  };
}

function stubReviewFetch(
  session: SessionSummary,
  timeline: SessionTimeline,
  failure?: ReviewRouteFailure,
) {
  const fetchMock = vi.fn().mockImplementation((input: string) => {
      const url = new URL(input, "http://127.0.0.1:18787");
      const payload = buildReviewPayload(
        session,
        timeline,
        url.searchParams.get("start_at_utc"),
        url.searchParams.get("end_at_utc"),
      );

      if (url.pathname === "/status") {
        return Promise.resolve(
          mockJsonResponse({
            sampling: {
              poll_interval_ms: 750,
              probe_enabled: true,
              probe_interval_ms: 1250,
            },
            data_sources: {
              process_events: "healthy",
              foreground_window: "healthy",
              hardware_probe: "unknown",
            },
            runtime: {
              host_os: "windows",
              host_is_windows: true,
              capture_mode: "windows-host",
              foreground_window_support: "native",
            },
          }),
        );
      }

      if (url.pathname === `/sessions/${session.session_id}/review-overview`) {
        if (failure === "overview") {
          return Promise.resolve(mockJsonResponse({ message: "not found" }, 404));
        }
        return Promise.resolve(mockJsonResponse(payload.overview));
      }

      if (url.pathname === `/sessions/${session.session_id}/review-window`) {
        if (failure === "window") {
          return Promise.resolve(mockJsonResponse({ message: "not found" }, 404));
        }
        return Promise.resolve(mockJsonResponse(payload.window));
      }

      if (url.pathname === `/sessions/${session.session_id}/app-lanes`) {
        if (failure === "app-lanes") {
          return Promise.resolve(mockJsonResponse({ message: "not found" }, 404));
        }
        return Promise.resolve(mockJsonResponse(payload.appLanes));
      }

      if (url.pathname === `/sessions/${session.session_id}/rankings`) {
        if (failure === "rankings") {
          return Promise.resolve(mockJsonResponse({ message: "not found" }, 404));
        }
        return Promise.resolve(mockJsonResponse(payload.rankings));
      }

      if (url.pathname === `/sessions/${session.session_id}/export-session-json`) {
        return Promise.resolve(mockJsonResponse(buildExportPayload(session, timeline)));
      }

      return Promise.resolve(mockJsonResponse({ message: "not found" }, 404));
    });
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

describe("App 会话详情", () => {
  afterEach(() => {
    window.history.pushState({}, "", "/");
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("会把会话详情渲染成回看工作台布局，而不是旧的事件列表页", async () => {
    window.history.pushState({}, "", "/sessions/session-workspace");

    const session: SessionSummary = {
      session_id: "session-workspace",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-workspace",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:01Z",
          event_type: "ProcessStarted",
          process_name: "R23.exe",
          pid: 1001,
          details: "manual launch",
        },
        {
          timestamp_utc: "2026-04-16T20:00:15Z",
          event_type: "ForegroundWindowChanged",
          process_name: "foreground-window",
          pid: 0,
          details: "Cinebench R23",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:02Z",
          key: "cpu.package.temp",
          value: 65.2,
          unit: "C",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:03Z",
          key: "gpu.package.power",
          value: 112.6,
          unit: "W",
          quality_flag: "valid",
        },
      ],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    expect(await screen.findByText("全局时间缩略图")).toBeInTheDocument();
    expect(screen.getByText("硬件微观波形区")).toBeInTheDocument();
    expect(screen.getByText("瞬态触发标记轨")).toBeInTheDocument();
    expect(screen.getByText("应用生命周期泳道")).toBeInTheDocument();
    expect(screen.getByText("智能过滤与排行")).toBeInTheDocument();
    expect(
      screen.getByText("当前优先展示当前窗口末尾最近样本排行，不表示当前实时 CPU / 内存占用。"),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "导出当前视图" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "导出完整会话" })).toBeInTheDocument();
  });

  it("导出当前视图时会附带最小 analysis bundle", async () => {
    window.history.pushState({}, "", "/sessions/session-export-analysis");

    const session: SessionSummary = {
      session_id: "session-export-analysis",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-export-analysis",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:01Z",
          event_type: "ProcessStarted",
          process_name: "R23.exe",
          pid: 1001,
          details: "manual launch",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:02Z",
          key: "cpu.package.temp",
          value: 65.2,
          unit: "C",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:03Z",
          key: "cpu.package.temp",
          value: 72.4,
          unit: "C",
          quality_flag: "valid",
        },
      ],
    };
    stubReviewFetch(session, timeline);

    const OriginalBlob = Blob;
    let exportedPayload = "";
    class CapturingBlob extends OriginalBlob {
      constructor(parts: BlobPart[], options?: BlobPropertyBag) {
        exportedPayload = parts
          .map((part) => (typeof part === "string" ? part : String(part)))
          .join("");
        super(parts, options);
      }
    }
    vi.stubGlobal("Blob", CapturingBlob);
    const createObjectUrlMock = vi.fn().mockImplementation(() => {
      return "blob:session-export-analysis";
    });
    const revokeObjectUrlMock = vi.fn();
    const originalCreateObjectURL = URL.createObjectURL;
    const originalRevokeObjectURL = URL.revokeObjectURL;
    Object.defineProperty(URL, "createObjectURL", {
      configurable: true,
      writable: true,
      value: createObjectUrlMock,
    });
    Object.defineProperty(URL, "revokeObjectURL", {
      configurable: true,
      writable: true,
      value: revokeObjectUrlMock,
    });

    const originalCreateElement = document.createElement.bind(document);
    const anchorClick = vi.fn();
    vi.spyOn(document, "createElement").mockImplementation(((tagName: string) => {
      const element = originalCreateElement(tagName);
      if (tagName === "a") {
        (element as HTMLAnchorElement).click = anchorClick;
      }
      return element;
    }) as typeof document.createElement);

    render(<App />);

    fireEvent.click(await screen.findByRole("button", { name: "导出当前视图" }));

    const payload = JSON.parse(exportedPayload);
    expect(payload.analysis_bundle.session_summary.session_id).toBe("session-export-analysis");
    expect(payload.analysis_bundle.metric_summary.items[0].key).toBe("cpu.package.temp");
    expect(payload.analysis_bundle.anomaly_candidates[0].label).toBe("CPU 温度 抬升");
    expect(payload.analysis_bundle.evidence_refs[0].kind).toBe("metric_summary");
    expect(anchorClick).toHaveBeenCalledTimes(1);

    Object.defineProperty(URL, "createObjectURL", {
      configurable: true,
      writable: true,
      value: originalCreateObjectURL,
    });
    Object.defineProperty(URL, "revokeObjectURL", {
      configurable: true,
      writable: true,
      value: originalRevokeObjectURL,
    });
  });

  it("导出完整会话时会调用 recorder export API 并下载完整 payload", async () => {
    window.history.pushState({}, "", "/sessions/session-export-raw");

    const session: SessionSummary = {
      session_id: "session-export-raw",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-export-raw",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:01Z",
          event_type: "ProcessStarted",
          process_name: "R23.exe",
          pid: 1001,
          details: "manual launch",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:02Z",
          key: "cpu.package.temp",
          value: 65.2,
          unit: "C",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:03Z",
          key: "cpu.package.temp",
          value: 72.4,
          unit: "C",
          quality_flag: "valid",
        },
      ],
    };
    const fetchMock = stubReviewFetch(session, timeline);

    const OriginalBlob = Blob;
    let exportedPayload = "";
    class CapturingBlob extends OriginalBlob {
      constructor(parts: BlobPart[], options?: BlobPropertyBag) {
        exportedPayload = parts
          .map((part) => (typeof part === "string" ? part : String(part)))
          .join("");
        super(parts, options);
      }
    }
    vi.stubGlobal("Blob", CapturingBlob);
    const createObjectUrlMock = vi.fn().mockImplementation(() => "blob:session-export-raw");
    const originalCreateObjectURL = URL.createObjectURL;
    const originalRevokeObjectURL = URL.revokeObjectURL;
    Object.defineProperty(URL, "createObjectURL", {
      configurable: true,
      writable: true,
      value: createObjectUrlMock,
    });
    Object.defineProperty(URL, "revokeObjectURL", {
      configurable: true,
      writable: true,
      value: vi.fn(),
    });
    const originalCreateElement = document.createElement.bind(document);
    const anchorClick = vi.fn();
    vi.spyOn(document, "createElement").mockImplementation(((tagName: string) => {
      const element = originalCreateElement(tagName);
      if (tagName === "a") {
        (element as HTMLAnchorElement).click = anchorClick;
      }
      return element;
    }) as typeof document.createElement);

    render(<App />);

    fireEvent.click(await screen.findByRole("button", { name: "导出完整会话" }));

    expect(fetchMock).toHaveBeenCalledWith(
      expect.stringContaining("/sessions/session-export-raw/export-session-json"),
    );
    await waitFor(() => {
      expect(exportedPayload).not.toBe("");
    });
    const payload = JSON.parse(exportedPayload);
    expect(payload.session.session_id).toBe("session-export-raw");
    expect(payload.analysis_bundle.session_summary.session_id).toBe("session-export-raw");
    expect(payload.telemetry[0].key).toBe("cpu.package.temp");
    expect(anchorClick).toHaveBeenCalledTimes(1);

    Object.defineProperty(URL, "createObjectURL", {
      configurable: true,
      writable: true,
      value: originalCreateObjectURL,
    });
    Object.defineProperty(URL, "revokeObjectURL", {
      configurable: true,
      writable: true,
      value: originalRevokeObjectURL,
    });
  });

  it("会把同名多实例聚合成一个应用泳道，并隐藏占位焦点文案", async () => {
    window.history.pushState({}, "", "/sessions/session-grouped-lanes");

    vi.stubGlobal(
      "fetch",
      vi.fn().mockImplementation((input: string) => {
        const url = new URL(input, "http://127.0.0.1:18787");

        if (url.pathname === "/status") {
          return Promise.resolve(
            mockJsonResponse({
              sampling: {
                poll_interval_ms: 750,
                probe_enabled: true,
                probe_interval_ms: 1250,
              },
              data_sources: {
                process_events: "healthy",
                foreground_window: "healthy",
                hardware_probe: "unknown",
              },
              runtime: {
                host_os: "windows",
                host_is_windows: true,
                capture_mode: "windows-host",
                foreground_window_support: "native",
              },
            }),
          );
        }

        if (url.pathname === "/sessions/session-grouped-lanes/review-overview") {
          return Promise.resolve(
            mockJsonResponse({
              session_id: "session-grouped-lanes",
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

        if (url.pathname === "/sessions/session-grouped-lanes/review-window") {
          return Promise.resolve(
            mockJsonResponse({
              session_id: "session-grouped-lanes",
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
                  id: "2026-04-16T20:00:01Z-chrome.exe-2001",
                  kind: "start",
                  label: "chrome.exe 启动",
                  details: "tab a",
                  process_name: "chrome.exe",
                  pid: 2001,
                  timestamp_utc: "2026-04-16T20:00:01Z",
                  severity: "info",
                },
              ],
              anomaly_spans: [],
            }),
          );
        }

        if (url.pathname === "/sessions/session-grouped-lanes/app-lanes") {
          return Promise.resolve(
            mockJsonResponse({
              session_id: "session-grouped-lanes",
              bounds: {
                start_at_utc: "2026-04-16T20:00:00Z",
                end_at_utc: "2026-04-16T20:05:00Z",
              },
              lanes: [
                {
                  id: "process:chrome.exe",
                  label: "chrome.exe",
                  kind: "process",
                  instance_count: 2,
                  segments: [
                    {
                      id: "segment-1",
                      start_at_utc: "2026-04-16T20:00:01Z",
                      end_at_utc: "2026-04-16T20:00:30Z",
                      state: "background",
                    },
                    {
                      id: "segment-2",
                      start_at_utc: "2026-04-16T20:00:03Z",
                      end_at_utc: "2026-04-16T20:00:45Z",
                      state: "background",
                    },
                  ],
                },
              ],
            }),
          );
        }

        if (url.pathname === "/sessions/session-grouped-lanes/rankings") {
          return Promise.resolve(
            mockJsonResponse({
              session_id: "session-grouped-lanes",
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
      }),
    );

    render(<App />);

    expect(await screen.findByText("应用 · chrome.exe")).toBeInTheDocument();
    expect(await screen.findByText("2 个实例")).toBeInTheDocument();
    expect(screen.queryByText("unsupported-non-windows")).not.toBeInTheDocument();
  });

  it("默认只展示应用语义泳道，并允许切回 raw evidence", async () => {
    window.history.pushState({}, "", "/sessions/session-app-like-filter");

    vi.stubGlobal(
      "fetch",
      vi.fn().mockImplementation((input: string) => {
        const url = new URL(input, "http://127.0.0.1:18787");

        if (url.pathname === "/status") {
          return Promise.resolve(
            mockJsonResponse({
              sampling: {
                poll_interval_ms: 750,
                probe_enabled: true,
                probe_interval_ms: 1250,
              },
              data_sources: {
                process_events: "healthy",
                foreground_window: "healthy",
                hardware_probe: "unknown",
              },
              runtime: {
                host_os: "windows",
                host_is_windows: true,
                capture_mode: "windows-host",
                foreground_window_support: "native",
              },
            }),
          );
        }

        if (url.pathname === "/sessions/session-app-like-filter/review-overview") {
          return Promise.resolve(
            mockJsonResponse({
              session_id: "session-app-like-filter",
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

        if (url.pathname === "/sessions/session-app-like-filter/review-window") {
          return Promise.resolve(
            mockJsonResponse({
              session_id: "session-app-like-filter",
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
                  id: "2026-04-16T20:00:01Z-chrome.exe-2001",
                  kind: "start",
                  label: "chrome.exe 启动",
                  details: "tab a",
                  process_name: "chrome.exe",
                  pid: 2001,
                  timestamp_utc: "2026-04-16T20:00:01Z",
                  severity: "info",
                },
                {
                  id: "2026-04-16T20:00:10Z-chrome.exe-2001",
                  kind: "focus",
                  label: "Chrome",
                  details: "Chrome",
                  process_name: "chrome.exe",
                  pid: 2001,
                  timestamp_utc: "2026-04-16T20:00:10Z",
                  severity: "info",
                },
              ],
              anomaly_spans: [],
            }),
          );
        }

        if (url.pathname === "/sessions/session-app-like-filter/app-lanes") {
          return Promise.resolve(
            mockJsonResponse({
              session_id: "session-app-like-filter",
              bounds: {
                start_at_utc: "2026-04-16T20:00:00Z",
                end_at_utc: "2026-04-16T20:05:00Z",
              },
              lanes: [
                {
                  id: "focus:Cinebench R23",
                  label: "Cinebench R23",
                  kind: "focus",
                  is_app_like: null,
                  segments: [
                    {
                      id: "segment-focus-noise",
                      start_at_utc: "2026-04-16T20:00:06Z",
                      end_at_utc: "2026-04-16T20:00:09Z",
                      state: "in_focus",
                    },
                  ],
                },
                {
                  id: "focus:Chrome",
                  label: "Chrome",
                  kind: "focus",
                  is_app_like: true,
                  segments: [
                    {
                      id: "segment-focus",
                      start_at_utc: "2026-04-16T20:00:10Z",
                      end_at_utc: "2026-04-16T20:01:00Z",
                      state: "in_focus",
                    },
                  ],
                },
                {
                  id: "process:chrome.exe",
                  label: "chrome.exe",
                  kind: "process",
                  is_app_like: true,
                  segments: [
                    {
                      id: "segment-app",
                      start_at_utc: "2026-04-16T20:00:01Z",
                      end_at_utc: "2026-04-16T20:03:00Z",
                      state: "background",
                    },
                  ],
                },
                {
                  id: "process:service-host.exe",
                  label: "service-host.exe",
                  kind: "process",
                  is_app_like: false,
                  segments: [
                    {
                      id: "segment-raw",
                      start_at_utc: "2026-04-16T20:00:05Z",
                      end_at_utc: "2026-04-16T20:04:00Z",
                      state: "background",
                    },
                  ],
                },
              ],
            }),
          );
        }

        if (url.pathname === "/sessions/session-app-like-filter/rankings") {
          return Promise.resolve(
            mockJsonResponse({
              session_id: "session-app-like-filter",
              bounds: {
                start_at_utc: "2026-04-16T20:00:00Z",
                end_at_utc: "2026-04-16T20:05:00Z",
              },
              groups: [
                {
                  id: "cpu",
                  title: "CPU 当前占用 Top（整机口径）",
                  status: "available",
                  empty_state: "当前后端还没有提供进程级 CPU 连续样本。",
                  entries: [
                    {
                      id: "cpu-chrome-2001",
                      label: "chrome.exe (2001)",
                      value_label: "41.5 %",
                      reason: "当前窗口末尾最近样本。",
                    },
                  ],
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
      }),
    );

    render(<App />);

    const appLikeToggle = await screen.findByRole("button", { name: "只看应用语义泳道" });

    expect(appLikeToggle).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText("应用 · chrome.exe")).toBeInTheDocument();
    expect(screen.getAllByText("焦点 · Chrome").length).toBeGreaterThan(0);
    expect(screen.queryByText("焦点 · Cinebench R23")).not.toBeInTheDocument();
    expect(screen.queryByText("应用 · service-host.exe")).not.toBeInTheDocument();

    fireEvent.click(appLikeToggle);

    expect(appLikeToggle).toHaveAttribute("aria-pressed", "false");
    expect(await screen.findByText("焦点 · Cinebench R23")).toBeInTheDocument();
    expect(await screen.findByText("应用 · service-host.exe")).toBeInTheDocument();
    expect(screen.getByText("raw evidence")).toBeInTheDocument();
  });

  it("渲染单会话详情、最小事件轨和最小硬件波形轨", async () => {
    window.history.pushState({}, "", "/sessions/session-1");

    const session: SessionSummary = {
      session_id: "session-1",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-1",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:01Z",
          event_type: "ProcessStarted",
          process_name: "R23.exe",
          pid: 1001,
          details: "manual launch",
        },
        {
          timestamp_utc: "2026-04-16T20:00:15Z",
          event_type: "ForegroundWindowChanged",
          process_name: "foreground-window",
          pid: 0,
          details: "Cinebench R23",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:02Z",
          key: "cpu.package.temp",
          value: 65.2,
          unit: "C",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:03Z",
          key: "cpu.package.temp",
          value: 68.4,
          unit: "C",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:04Z",
          key: "gpu.package.power",
          value: 112.6,
          unit: "W",
          quality_flag: "valid",
        },
      ],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    const expectedStartedAt = formatLocalDateTime("2026-04-16T20:00:00Z");
    const expectedEndedAt = formatLocalDateTime("2026-04-16T20:05:00Z");
    const expectedStartTick = formatLocalClock("2026-04-16T20:00:00Z");
    const expectedEndTick = formatLocalClock("2026-04-16T20:05:00Z");

    expect(screen.getByText("正在载入会话详情...")).toBeInTheDocument();
    expect(await screen.findByText("session-1")).toBeInTheDocument();
    expect(screen.getByText("事件轨")).toBeInTheDocument();
    expect(screen.getByText("X 轴：session 时间")).toBeInTheDocument();
    expect(screen.getByText("Y 轴：排版层，仅为防重叠")).toBeInTheDocument();
    expect(screen.getByText(expectedStartTick)).toBeInTheDocument();
    expect(screen.getByText(expectedEndTick)).toBeInTheDocument();
    expect(screen.getAllByText("R23.exe").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Cinebench R23").length).toBeGreaterThan(0);
    expect(screen.getByText("硬件波形轨")).toBeInTheDocument();
    expect(screen.getByText("X 轴：采样时间（本机时间）")).toBeInTheDocument();
    expect(screen.getByText("Y 轴：指标值（同单位共轴）")).toBeInTheDocument();
    expect(screen.getByText(expectedStartedAt)).toBeInTheDocument();
    expect(screen.getByText(expectedEndedAt)).toBeInTheDocument();
    expect(screen.getAllByText("cpu.package.temp").length).toBeGreaterThan(0);
    expect(screen.getAllByText("gpu.package.power").length).toBeGreaterThan(0);
    expect(screen.getByTestId("hardware-wave-chart")).toHaveAttribute(
      "data-series-ids",
      expect.stringContaining("cpu.package.temp"),
    );
  });

  it("支持按指标筛选硬件波形轨", async () => {
    window.history.pushState({}, "", "/sessions/session-metrics");

    const session: SessionSummary = {
      session_id: "session-metrics",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-metrics",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:01Z",
          event_type: "ProcessStarted",
          process_name: "R23.exe",
          pid: 1001,
          details: "manual launch",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:02Z",
          key: "cpu.package.temp",
          value: 65.2,
          unit: "C",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:03Z",
          key: "gpu.package.power",
          value: 112.6,
          unit: "W",
          quality_flag: "valid",
        },
      ],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    const cpuMetricToggle = await screen.findByRole("button", { name: /cpu\.package\.temp/i });
    const gpuMetricToggle = screen.getByRole("button", { name: /gpu\.package\.power/i });
    const chart = screen.getByTestId("hardware-wave-chart");

    expect(chart).toHaveAttribute("data-series-ids", expect.stringContaining("cpu.package.temp"));
    expect(chart).toHaveAttribute("data-series-ids", expect.stringContaining("gpu.package.power"));

    fireEvent.click(cpuMetricToggle);

    expect(cpuMetricToggle).toHaveAttribute("aria-pressed", "false");
    expect(gpuMetricToggle).toHaveAttribute("aria-pressed", "true");
    expect(chart).not.toHaveAttribute("data-series-ids", expect.stringContaining("cpu.package.temp"));
    expect(chart).toHaveAttribute("data-series-ids", expect.stringContaining("gpu.package.power"));
  });

  it("支持缩放时间窗口并联动事件列表和波形轨范围", async () => {
    window.history.pushState({}, "", "/sessions/session-window");

    const session: SessionSummary = {
      session_id: "session-window",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-window",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:10Z",
          event_type: "ProcessStarted",
          process_name: "launcher.exe",
          pid: 1101,
          details: "session bootstrap",
        },
        {
          timestamp_utc: "2026-04-16T20:00:40Z",
          event_type: "ForegroundWindowChanged",
          process_name: "foreground-window",
          pid: 0,
          details: "Benchmark Scene",
        },
        {
          timestamp_utc: "2026-04-16T20:04:20Z",
          event_type: "ProcessExited",
          process_name: "wrapup.exe",
          pid: 1101,
          details: "session finished",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:12Z",
          key: "cpu.package.temp",
          value: 65.2,
          unit: "C",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:04:22Z",
          key: "cpu.package.temp",
          value: 72.4,
          unit: "C",
          quality_flag: "valid",
        },
      ],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    expect((await screen.findAllByText("launcher.exe")).length).toBeGreaterThan(0);

    const oneMinuteButton = screen.getByRole("button", { name: "1 分钟" });

    fireEvent.click(oneMinuteButton);

    const slider = await screen.findByRole("slider", { name: "时间窗口位置" });
    const chart = await screen.findByTestId("hardware-wave-chart");

    expect(await screen.findByRole("button", { name: "1 分钟" })).toHaveAttribute("aria-pressed", "true");
    expect(
      screen.getByText(buildCurrentWindowLabel("2026-04-16T20:00:00Z", "2026-04-16T20:01:00Z")),
    ).toBeInTheDocument();
    expect(screen.getAllByText("launcher.exe").length).toBeGreaterThan(0);
    expect(screen.queryByText("wrapup.exe")).not.toBeInTheDocument();
    expect(chart).toHaveAttribute("data-x-axis-min", String(Date.parse("2026-04-16T20:00:00Z")));
    expect(chart).toHaveAttribute("data-x-axis-max", String(Date.parse("2026-04-16T20:01:00Z")));

    fireEvent.change(slider, { target: { value: "100" } });

    expect(
      await screen.findByText(buildCurrentWindowLabel("2026-04-16T20:04:00Z", "2026-04-16T20:05:00Z")),
    ).toBeInTheDocument();
    expect(screen.queryByText("launcher.exe")).not.toBeInTheDocument();
    expect(screen.getAllByText("wrapup.exe").length).toBeGreaterThan(0);
    const updatedChart = await screen.findByTestId("hardware-wave-chart");
    expect(updatedChart).toHaveAttribute("data-x-axis-min", String(Date.parse("2026-04-16T20:04:00Z")));
    expect(updatedChart).toHaveAttribute("data-x-axis-max", String(Date.parse("2026-04-16T20:05:00Z")));
  });

  it("点击事件会自动定位到对应时间窗口并把事件时间标到波形轨上", async () => {
    window.history.pushState({}, "", "/sessions/session-focus");

    const session: SessionSummary = {
      session_id: "session-focus",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-focus",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:10Z",
          event_type: "ProcessStarted",
          process_name: "launcher.exe",
          pid: 1101,
          details: "session bootstrap",
        },
        {
          timestamp_utc: "2026-04-16T20:04:20Z",
          event_type: "ProcessExited",
          process_name: "wrapup.exe",
          pid: 1101,
          details: "session finished",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:12Z",
          key: "cpu.package.temp",
          value: 65.2,
          unit: "C",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:04:22Z",
          key: "cpu.package.temp",
          value: 72.4,
          unit: "C",
          quality_flag: "valid",
        },
      ],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    const eventCardButton = await screen.findByRole("button", { name: /查看事件 wrapup\.exe/i });

    fireEvent.click(eventCardButton);

    const chart = await screen.findByTestId("hardware-wave-chart");

    expect(screen.getByRole("button", { name: "1 分钟" })).toHaveAttribute("aria-pressed", "true");
    expect(
      screen.getByText(buildCurrentWindowLabel("2026-04-16T20:04:00Z", "2026-04-16T20:05:00Z")),
    ).toBeInTheDocument();
    expect(chart).toHaveAttribute("data-mark-line-name", "wrapup.exe");
    expect(chart).toHaveAttribute("data-mark-line-x-axis", "2026-04-16T20:04:20Z");
  });

  it("点击事件摘要会同步选中摘要和对应事件卡", async () => {
    window.history.pushState({}, "", "/sessions/session-summary-focus");

    const session: SessionSummary = {
      session_id: "session-summary-focus",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-summary-focus",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:10Z",
          event_type: "ProcessStarted",
          process_name: "launcher.exe",
          pid: 1101,
          details: "session bootstrap",
        },
        {
          timestamp_utc: "2026-04-16T20:04:20Z",
          event_type: "ProcessExited",
          process_name: "wrapup.exe",
          pid: 1101,
          details: "session finished",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:12Z",
          key: "cpu.package.temp",
          value: 65.2,
          unit: "C",
          quality_flag: "valid",
        },
      ],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    const summaryButton = await screen.findByRole("button", { name: /定位到事件 wrapup\.exe/i });

    fireEvent.click(summaryButton);

    expect(await screen.findByRole("button", { name: /定位到事件 wrapup\.exe/i })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(await screen.findByRole("button", { name: /查看事件 wrapup\.exe/i })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByRole("button", { name: "1 分钟" })).toHaveAttribute("aria-pressed", "true");
  });

  it("会用更可读的硬件名称、摘要卡和同单位坐标来展示指标", async () => {
    window.history.pushState({}, "", "/sessions/session-readable-metrics");

    const session: SessionSummary = {
      session_id: "session-readable-metrics",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-readable-metrics",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:01Z",
          event_type: "ProcessStarted",
          process_name: "R23.exe",
          pid: 1001,
          details: "manual launch",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:02Z",
          key: "cpu.package.temp",
          value: 65.2,
          unit: "C",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:03Z",
          key: "cpu.package.temp",
          value: 68.4,
          unit: "C",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:04Z",
          key: "gpu.package.power",
          value: 112.6,
          unit: "W",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:05Z",
          key: "cpu.effective_clock",
          value: 5450,
          unit: "MHz",
          quality_flag: "valid",
        },
      ],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    const chart = await screen.findByTestId("hardware-wave-chart");

    expect(screen.getAllByText("CPU 温度").length).toBeGreaterThan(0);
    expect(screen.getAllByText("GPU 功耗").length).toBeGreaterThan(0);
    expect(screen.getAllByText("CPU 频率").length).toBeGreaterThan(0);
    expect(screen.getByText("最新 68.4 C")).toBeInTheDocument();
    expect(
      screen.getByText((_, element) =>
        element?.textContent?.replace(/\s+/g, " ").trim() === "范围 65.2 C - 68.4 C",
      ),
    ).toBeInTheDocument();
    expect(chart).toHaveAttribute("data-series", expect.stringContaining("CPU 温度"));
    expect(chart).toHaveAttribute("data-series", expect.stringContaining("GPU 功耗"));
    expect(chart).toHaveAttribute("data-y-axis-names", expect.stringContaining("温度 (C)"));
    expect(chart).toHaveAttribute("data-y-axis-names", expect.stringContaining("功耗 (W)"));
    expect(chart).toHaveAttribute("data-y-axis-names", expect.stringContaining("频率 (MHz)"));
  });

  it("会为内存指标补单位并在切换按钮展示当前值", async () => {
    window.history.pushState({}, "", "/sessions/session-readable-memory");

    const session: SessionSummary = {
      session_id: "session-readable-memory",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-readable-memory",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:01Z",
          event_type: "ProcessStarted",
          process_name: "R23.exe",
          pid: 1001,
          details: "manual launch",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:02Z",
          key: "raw.data.memory_available",
          value: 23.297016143798828,
          unit: "Unknown",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:03Z",
          key: "raw.data.memory_used",
          value: 5.021152496337891,
          unit: "Unknown",
          quality_flag: "valid",
        },
      ],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    const chart = await screen.findByTestId("hardware-wave-chart");

    expect(screen.getByText("最新 23.3 GiB")).toBeInTheDocument();
    expect(screen.getByText("当前 23.3 GiB")).toBeInTheDocument();
    expect(chart).toHaveAttribute("data-y-axis-names", expect.stringContaining("内存 (GiB)"));
  });

  it("会展示代表性的 CPU/GPU/内存指标，而不是只剩单一类别", async () => {
    window.history.pushState({}, "", "/sessions/session-hardware-overview");

    const session: SessionSummary = {
      session_id: "session-hardware-overview",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-hardware-overview",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:01Z",
          event_type: "ProcessStarted",
          process_name: "R23.exe",
          pid: 1001,
          details: "manual launch",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:02Z",
          key: "raw.load.cpu_total",
          value: 42.2,
          unit: "Unknown",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:03Z",
          key: "raw.load.cpu_core_max",
          value: 88.4,
          unit: "Unknown",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:04Z",
          key: "gpu.package.power",
          value: 144.2,
          unit: "W",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:05Z",
          key: "raw.data.memory_available",
          value: 23.3,
          unit: "Unknown",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:06Z",
          key: "raw.data.memory_used",
          value: 5.1,
          unit: "Unknown",
          quality_flag: "valid",
        },
      ],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    const chart = await screen.findByTestId("hardware-wave-chart");

    expect(screen.getAllByText("CPU 总负载").length).toBeGreaterThan(0);
    expect(screen.getAllByText("CPU 单核峰值负载").length).toBeGreaterThan(0);
    expect(screen.getAllByText("GPU 功耗").length).toBeGreaterThan(0);
    expect(screen.getAllByText("可用内存").length).toBeGreaterThan(0);
    expect(chart).toHaveAttribute("data-series", expect.stringContaining("CPU 总负载"));
    expect(chart).toHaveAttribute("data-series", expect.stringContaining("GPU 功耗"));
  });

  it("会在硬件总览里明确标出 CPU/GPU/内存覆盖和缺失情况", async () => {
    window.history.pushState({}, "", "/sessions/session-hardware-categories");

    const session: SessionSummary = {
      session_id: "session-hardware-categories",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-hardware-categories",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:01Z",
          event_type: "ProcessStarted",
          process_name: "R23.exe",
          pid: 1001,
          details: "manual launch",
        },
      ],
      telemetry: [
        {
          timestamp_utc: "2026-04-16T20:00:02Z",
          key: "raw.load.cpu_total",
          value: 42.2,
          unit: "Unknown",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:03Z",
          key: "raw.power.package",
          value: 132.5,
          unit: "Unknown",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:04Z",
          key: "raw.temperature.core_(tctl_tdie)",
          value: 71.2,
          unit: "Unknown",
          quality_flag: "valid",
        },
        {
          timestamp_utc: "2026-04-16T20:00:05Z",
          key: "raw.data.memory_available",
          value: 23.3,
          unit: "Unknown",
          quality_flag: "valid",
        },
      ],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    await screen.findByTestId("hardware-wave-chart");

    const cpuCard = screen
      .getAllByText("CPU")
      .find((element) => element.tagName === "H3")
      ?.closest("article");
    const gpuCard = screen
      .getAllByText("GPU")
      .find((element) => element.tagName === "H3")
      ?.closest("article");
    const memoryCard = screen
      .getAllByText("内存")
      .find((element) => element.tagName === "H3")
      ?.closest("article");

    expect(cpuCard).not.toBeNull();
    expect(gpuCard).not.toBeNull();
    expect(memoryCard).not.toBeNull();

    expect(within(cpuCard as HTMLElement).getByText("3 项指标")).toBeInTheDocument();
    expect(within(cpuCard as HTMLElement).getByText("CPU 总负载 / CPU 功耗")).toBeInTheDocument();
    expect(within(gpuCard as HTMLElement).getByText("暂无样本")).toBeInTheDocument();
    expect(within(gpuCard as HTMLElement).getByText("当前 timeline 未包含相关指标")).toBeInTheDocument();
    expect(within(memoryCard as HTMLElement).getByText("1 项指标")).toBeInTheDocument();
  });

  it("会把高密度事件收敛成更可读的摘要轨", async () => {
    window.history.pushState({}, "", "/sessions/session-dense");

    const session: SessionSummary = {
      session_id: "session-dense",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:01:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-dense",
      probe_status: "healthy",
      end_reason: "completed",
      events: [
        {
          timestamp_utc: "2026-04-16T20:00:00Z",
          event_type: "ProcessStarted",
          process_name: "R23.exe",
          pid: 1001,
          details: "manual launch",
        },
        {
          timestamp_utc: "2026-04-16T20:00:01Z",
          event_type: "ProcessStarted",
          process_name: "GameBar.exe",
          pid: 1002,
          details: "overlay launch",
        },
        {
          timestamp_utc: "2026-04-16T20:00:02Z",
          event_type: "ForegroundWindowChanged",
          process_name: "foreground-window",
          pid: 0,
          details: "Cinebench R23",
        },
        {
          timestamp_utc: "2026-04-16T20:00:03Z",
          event_type: "ProcessExited",
          process_name: "GameBar.exe",
          pid: 1002,
          details: "overlay exit",
        },
        {
          timestamp_utc: "2026-04-16T20:00:40Z",
          event_type: "ForegroundWindowChanged",
          process_name: "foreground-window",
          pid: 0,
          details: "桌面",
        },
      ],
      telemetry: [],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    expect(await screen.findByText("R23.exe +3")).toBeInTheDocument();
    expect(screen.getAllByText("桌面").length).toBeGreaterThan(0);
  });

  it("默认折叠长事件列表，并支持点击展开和收起", async () => {
    window.history.pushState({}, "", "/sessions/session-expandable-events");

    const session: SessionSummary = {
      session_id: "session-expandable-events",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-expandable-events",
      probe_status: "healthy",
      end_reason: "completed",
      events: Array.from({ length: 13 }, (_, index) => ({
        timestamp_utc: `2026-04-16T20:00:${String(index).padStart(2, "0")}Z`,
        event_type: "ProcessStarted",
        process_name: `event-${index + 1}.exe`,
        pid: 2000 + index,
        details: `event ${index + 1}`,
      })),
      telemetry: [],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    const expandButton = await screen.findByRole("button", { name: "展开全部事件 (13)" });

    expect(screen.getByText("event-1.exe")).toBeInTheDocument();
    expect(screen.queryByText("event-13.exe")).not.toBeInTheDocument();

    fireEvent.click(expandButton);

    expect(screen.getByText("event-13.exe")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "收起事件" })).toBeInTheDocument();
  });

  it("timeline 为空时渲染空状态", async () => {
    window.history.pushState({}, "", "/sessions/session-1");

    const session: SessionSummary = {
      session_id: "session-1",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-1",
      probe_status: "healthy",
      end_reason: "completed",
      events: [],
      telemetry: [],
    };
    stubReviewFetch(session, timeline);

    render(<App />);

    expect(await screen.findByText("这条 session 还没有可回看的事件或遥测样本。")).toBeInTheDocument();
  });

  it("review overview 请求失败时渲染错误状态", async () => {
    window.history.pushState({}, "", "/sessions/session-404");

    const session: SessionSummary = {
      session_id: "session-404",
      started_at_utc: "2026-04-16T20:00:00Z",
      ended_at_utc: "2026-04-16T20:05:00Z",
      probe_status: "healthy",
      end_reason: "completed",
    };
    const timeline: SessionTimeline = {
      session_id: "session-404",
      probe_status: "healthy",
      end_reason: "completed",
      events: [],
      telemetry: [],
    };
    stubReviewFetch(session, timeline, "overview");

    render(<App />);

    expect(await screen.findByText("会话详情加载失败，请确认 session 仍存在于当前数据库。")).toBeInTheDocument();
  });
});
