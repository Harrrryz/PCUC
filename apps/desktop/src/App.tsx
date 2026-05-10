import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import ReactECharts from "echarts-for-react";
import { useEffect, useState, type CSSProperties } from "react";
import { BrowserRouter, Link, Navigate, Route, Routes, useParams } from "react-router-dom";

import styles from "./App.module.css";
import {
  buildFocusedTimelineBounds,
  buildHardwareOverview,
  buildReviewEventMarkers,
  buildReviewEventTrackMarkers,
  buildTimelineTicks,
  buildVisibleTimelineBounds,
  buildWindowStartPercent,
  formatMetricValue,
  formatLocalClock,
  formatLocalDateTime,
  TIMELINE_WINDOW_PRESETS,
} from "./features/sessions/timeline";
import type {
  AppLane,
  AppLaneSegment,
  RankingPanel,
  ReviewAnomalySpan,
  ReviewMetricSeries,
  ReviewOverview,
  ReviewWindow,
  SessionSummary,
} from "./shared/contracts";
import {
  listSessions,
  loadSessionExport,
  loadRecorderStatus,
  loadAppLanes,
  loadRankingPanel,
  loadReviewOverview,
  loadReviewWindow,
} from "./shared/recorder-api";
import type { RecorderRuntimeTruth } from "./shared/contracts";

const COLLAPSED_EVENT_CARD_COUNT = 12;

type ExportAnalysisMetricSummary = {
  bounds: {
    start_at_utc: string;
    end_at_utc: string;
  };
  items: Array<{
    key: string;
    unit: string;
    display_label: string;
    category_label: string;
    latest_value: number;
    min_value: number;
    max_value: number;
  }>;
};

type ExportAnalysisEvidenceRef = {
  id: string;
  kind: "metric_summary" | "marker" | "app_lane" | "ranking_entry";
  source: string;
  label: string;
  start_at_utc: string | null;
  end_at_utc: string | null;
  metric_key: string | null;
  process_name: string | null;
  pid: number | null;
};

type ExportAnalysisBundle = {
  session_summary: {
    session_id: string;
    started_at_utc: string | null;
    ended_at_utc: string | null;
    probe_status: string;
    end_reason: string;
  };
  metric_summary: ExportAnalysisMetricSummary;
  anomaly_candidates: Array<{
    id: string;
    label: string;
    severity: ReviewAnomalySpan["severity"];
    start_at_utc: string;
    end_at_utc: string;
    evidence_ref_ids: string[];
  }>;
  evidence_refs: ExportAnalysisEvidenceRef[];
};

function buildExportAnalysisBundle(input: {
  overview: ReviewOverview;
  window: ReviewWindow;
  displayedLanes: AppLane[];
  rankings: RankingPanel;
}): ExportAnalysisBundle {
  const evidenceRefs = buildExportEvidenceRefs(input.window, input.displayedLanes, input.rankings);

  return {
    session_summary: {
      session_id: input.overview.sessionId,
      started_at_utc: input.overview.startedAtUtc,
      ended_at_utc: input.overview.endedAtUtc,
      probe_status: input.overview.probeStatus,
      end_reason: input.overview.endReason,
    },
    metric_summary: {
      bounds: toExportBounds(input.window.bounds),
      items: input.window.metricSummaries.map((summary) => ({
        key: summary.key,
        unit: summary.unit,
        display_label: summary.displayLabel,
        category_label: summary.categoryLabel,
        latest_value: summary.latestValue,
        min_value: summary.minValue,
        max_value: summary.maxValue,
      })),
    },
    anomaly_candidates: input.window.anomalySpans.map((span) => ({
      id: span.id,
      label: span.label,
      severity: span.severity,
      start_at_utc: span.startAtUtc,
      end_at_utc: span.endAtUtc,
      evidence_ref_ids: collectExportAnomalyEvidenceRefIds(span, input.window),
    })),
    evidence_refs: evidenceRefs,
  };
}

function buildExportEvidenceRefs(
  window: ReviewWindow,
  displayedLanes: AppLane[],
  rankings: RankingPanel,
): ExportAnalysisEvidenceRef[] {
  return [
    ...window.metricSummaries.map((summary) => ({
      id: `metric-summary:${summary.key}`,
      kind: "metric_summary" as const,
      source: "review_window.metric_summaries",
      label: summary.displayLabel,
      start_at_utc: new Date(window.bounds.startMs).toISOString(),
      end_at_utc: new Date(window.bounds.endMs).toISOString(),
      metric_key: summary.key,
      process_name: null,
      pid: null,
    })),
    ...window.markers.map((marker) => ({
      id: `marker:${marker.id}`,
      kind: "marker" as const,
      source: "review_window.markers",
      label: marker.label,
      start_at_utc: marker.timestampUtc,
      end_at_utc: marker.timestampUtc,
      metric_key: null,
      process_name: marker.processName,
      pid: marker.pid,
    })),
    ...displayedLanes.map((lane) => ({
      id: `app-lane:${lane.id}`,
      kind: "app_lane" as const,
      source: "app_lanes",
      label: lane.label,
      start_at_utc: lane.segments[0]?.startAtUtc ?? null,
      end_at_utc: lane.segments[lane.segments.length - 1]?.endAtUtc ?? null,
      metric_key: null,
      process_name: lane.label,
      pid: null,
    })),
    ...rankings.groups.flatMap((group) =>
      group.entries.map((entry) => ({
        id: `ranking:${group.id}:${entry.id}`,
        kind: "ranking_entry" as const,
        source: `rankings.${group.id}`,
        label: entry.label,
        start_at_utc: new Date(rankings.bounds.startMs).toISOString(),
        end_at_utc: new Date(rankings.bounds.endMs).toISOString(),
        metric_key: null,
        process_name: entry.label,
        pid: null,
      })),
    ),
  ];
}

function collectExportAnomalyEvidenceRefIds(
  span: ReviewAnomalySpan,
  window: ReviewWindow,
): string[] {
  return Array.from(
    new Set([
      ...window.metricSummaries
        .filter((summary) => span.label.startsWith(summary.displayLabel))
        .map((summary) => `metric-summary:${summary.key}`),
      ...window.markers
        .filter(
          (marker) => marker.timestampUtc >= span.startAtUtc && marker.timestampUtc <= span.endAtUtc,
        )
        .map((marker) => `marker:${marker.id}`),
    ]),
  );
}

function toExportBounds(bounds: { startMs: number; endMs: number }) {
  return {
    start_at_utc: new Date(bounds.startMs).toISOString(),
    end_at_utc: new Date(bounds.endMs).toISOString(),
  };
}

function downloadJsonPayload(filename: string, payload: unknown) {
  const blob = new Blob([JSON.stringify(payload, null, 2)], {
    type: "application/json",
  });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  anchor.click();
  URL.revokeObjectURL(url);
}

function App() {
  const [queryClient] = useState(
    () =>
      new QueryClient({
        defaultOptions: {
          queries: {
            retry: false,
            refetchOnWindowFocus: false,
          },
        },
      }),
  );

  return (
    <QueryClientProvider client={queryClient}>
      <BrowserRouter>
        <main className={styles.shell}>
          <div className={styles.frame}>
            <section className={styles.hero}>
              <p className={styles.eyebrow}>PCUC Phase 2</p>
              <h1 className={styles.heroTitle}>回看工作台</h1>
              <p className={styles.heroText}>
                桌面端现在直接读取 recorder 的正式 `/review-*` 接口，
                把缩略图、硬件波形、触发标记、应用泳道和排行统一渲染成回看工作台。
              </p>
            </section>
            <Routes>
              <Route path="/" element={<SessionListSection />} />
              <Route path="/sessions/:sessionId" element={<SessionDetailPage />} />
              <Route path="*" element={<Navigate replace to="/" />} />
            </Routes>
          </div>
        </main>
      </BrowserRouter>
    </QueryClientProvider>
  );
}

function SessionListSection() {
  return (
    <section className={styles.panel}>
      <header className={styles.sectionHeader}>
        <div>
          <h2 className={styles.sectionTitle}>会话列表</h2>
          <p className={styles.sectionMeta}>数据来自 GET /sessions</p>
        </div>
      </header>
      <SessionList />
    </section>
  );
}

function SessionList() {
  const sessionsQuery = useQuery({
    queryKey: ["sessions"],
    queryFn: listSessions,
  });

  if (sessionsQuery.isPending) {
    return <StatusState title="正在读取会话列表..." copy="本阶段先读取 recorder 已结束或已记录的本地会话。" />;
  }

  if (sessionsQuery.isError) {
    return (
      <StatusState
        title="会话列表加载失败，请检查 recorder-agent 是否正在运行。"
        copy="UI 当前直接读取本地 API；若 recorder 未启动、端口不可达或返回异常，这里会保留错误态。"
      />
    );
  }

  if (sessionsQuery.data.length === 0) {
    return <StatusState title="当前还没有已录制会话。" copy="先启动 recorder-agent 录制一次 session，再回到这里查看回放入口。" />;
  }

  return (
    <div className={styles.sessionGrid}>
      {sessionsQuery.data.map((session) => (
        <SessionCard key={session.session_id} session={session} />
      ))}
    </div>
  );
}

function SessionCard({ session }: { session: SessionSummary }) {
  return (
    <Link className={styles.sessionCard} to={`/sessions/${session.session_id}`}>
      <div className={styles.sessionHeading}>
        <div>
          <h3 className={styles.sessionId}>{session.session_id}</h3>
        </div>
        <div className={styles.sessionTime}>
          <p className={styles.sessionTimeLabel}>Started</p>
          <p className={styles.sessionTimeValue}>{formatLocalDateTime(session.started_at_utc)}</p>
        </div>
      </div>
      <div className={styles.sessionFooter}>
        <span className={`${styles.badge} ${toneClassName(session.probe_status)}`}>{session.probe_status}</span>
        <span className={`${styles.badge} ${styles.badgeToneNeutral}`}>{session.end_reason}</span>
        <span className={`${styles.badge} ${styles.badgeToneNeutral}`}>
          {session.ended_at_utc ? `结束于 ${formatLocalDateTime(session.ended_at_utc)}` : "录制仍在进行"}
        </span>
      </div>
    </Link>
  );
}

function SessionDetailPage() {
  const { sessionId = "" } = useParams();
  const [hiddenMetricKeys, setHiddenMetricKeys] = useState<string[]>([]);
  const [selectedWindowPresetKey, setSelectedWindowPresetKey] = useState("full");
  const [windowStartPercent, setWindowStartPercent] = useState(0);
  const [selectedEventKey, setSelectedEventKey] = useState<string | undefined>();
  const [expandedEventListWindowKey, setExpandedEventListWindowKey] = useState<string>();
  const [showOnlyAppLikeLanes, setShowOnlyAppLikeLanes] = useState(true);
  const [showOnlyFocusLanes, setShowOnlyFocusLanes] = useState(false);
  const [showOnlyMarkedLanes, setShowOnlyMarkedLanes] = useState(false);
  const recorderStatusQuery = useQuery({
    queryKey: ["recorder-status"],
    queryFn: loadRecorderStatus,
  });

  const overviewQuery = useQuery({
    queryKey: ["session-review-overview", sessionId],
    queryFn: () => loadReviewOverview(sessionId),
    enabled: sessionId !== "",
  });

  useEffect(() => {
    setHiddenMetricKeys([]);
    setSelectedWindowPresetKey("full");
    setWindowStartPercent(0);
    setSelectedEventKey(undefined);
    setExpandedEventListWindowKey(undefined);
    setShowOnlyAppLikeLanes(true);
    setShowOnlyFocusLanes(false);
    setShowOnlyMarkedLanes(false);
  }, [sessionId]);

  const overview = overviewQuery.data;
  const runtimeTruth = recorderStatusQuery.data?.runtime;
  const bounds = overview?.bounds ?? { startMs: Date.now(), endMs: Date.now() + 1000 };
  const sessionDurationMs = Math.max(bounds.endMs - bounds.startMs, 1000);
  const selectedWindowPreset =
    TIMELINE_WINDOW_PRESETS.find((preset) => preset.key === selectedWindowPresetKey) ??
    TIMELINE_WINDOW_PRESETS[0];
  const activeWindowPreset =
    selectedWindowPreset.spanMs !== undefined && selectedWindowPreset.spanMs > sessionDurationMs
      ? TIMELINE_WINDOW_PRESETS[0]
      : selectedWindowPreset;
  const visibleBounds = buildVisibleTimelineBounds(
    bounds,
    activeWindowPreset.spanMs,
    windowStartPercent / 100,
  );
  const visibleRange = {
    startAtUtc: new Date(visibleBounds.startMs).toISOString(),
    endAtUtc: new Date(visibleBounds.endMs).toISOString(),
  };
  const windowQuery = useQuery({
    queryKey: ["session-review-window", sessionId, visibleRange.startAtUtc, visibleRange.endAtUtc],
    queryFn: () => loadReviewWindow(sessionId, visibleRange),
    enabled: sessionId !== "" && overview !== undefined,
  });
  const appLanesQuery = useQuery({
    queryKey: ["session-app-lanes", sessionId, visibleRange.startAtUtc, visibleRange.endAtUtc],
    queryFn: () => loadAppLanes(sessionId, visibleRange),
    enabled: sessionId !== "" && overview !== undefined,
  });
  const rankingsQuery = useQuery({
    queryKey: ["session-rankings", sessionId, visibleRange.startAtUtc, visibleRange.endAtUtc],
    queryFn: () => loadRankingPanel(sessionId, visibleRange),
    enabled: sessionId !== "" && overview !== undefined,
  });

  if (overviewQuery.isPending) {
    return (
      <section className={styles.panel}>
        <StatusState title="正在载入会话详情..." copy="当前详情页会先读取 review overview，再按当前窗口读取波形、标记、泳道和排行。" />
      </section>
    );
  }

  if (overviewQuery.isError || !overview) {
    return (
      <section className={styles.panel}>
        <StatusState
          title="会话详情加载失败，请确认 session 仍存在于当前数据库。"
          copy="详情页当前直接依赖 `/sessions/:session_id/review-*` 读取出口。"
        />
      </section>
    );
  }

  if (windowQuery.isPending || appLanesQuery.isPending || rankingsQuery.isPending) {
    return (
      <section className={styles.panel}>
        <StatusState title="正在载入会话详情..." copy="当前详情页会先读取 review overview，再按当前窗口读取波形、标记、泳道和排行。" />
      </section>
    );
  }

  if (windowQuery.isError || appLanesQuery.isError || rankingsQuery.isError || !windowQuery.data || !appLanesQuery.data || !rankingsQuery.data) {
    return (
      <section className={styles.panel}>
        <StatusState
          title="会话详情加载失败，请确认 review API 已可用。"
          copy="详情页当前直接依赖 `/sessions/:session_id/review-overview`、`/review-window`、`/app-lanes` 和 `/rankings`。"
        />
      </section>
    );
  }

  const windowData = windowQuery.data;
  const appLanes = appLanesQuery.data;
  const rankings = rankingsQuery.data;
  const metricSeries = windowData.metricSeries;
  const hardwareOverview = buildHardwareOverview(metricSeries);
  const metricSummaries = overview.metricSummaries;
  const visibleWindowKey = `${visibleBounds.startMs}:${visibleBounds.endMs}`;
  const isEventListExpanded = expandedEventListWindowKey === visibleWindowKey;
  const eventMarkers = buildReviewEventMarkers(windowData.markers, visibleBounds);
  const eventTrackMarkers = buildReviewEventTrackMarkers(windowData.markers, visibleBounds);
  const eventTrackTicks = buildTimelineTicks(visibleBounds);
  const selectedEvent = windowData.markers.find((marker) => marker.id === selectedEventKey);
  const selectedEventMarkerIndex = eventMarkers.findIndex((event) => event.eventIdentity === selectedEventKey);
  const collapsedEventMarkers =
    !isEventListExpanded &&
    selectedEventMarkerIndex >= COLLAPSED_EVENT_CARD_COUNT &&
    eventMarkers.length > COLLAPSED_EVENT_CARD_COUNT
      ? [
          ...eventMarkers.slice(0, COLLAPSED_EVENT_CARD_COUNT - 1),
          eventMarkers[selectedEventMarkerIndex],
        ]
      : eventMarkers.slice(0, COLLAPSED_EVENT_CARD_COUNT);
  const displayedEventMarkers = isEventListExpanded ? eventMarkers : collapsedEventMarkers;
  const canToggleEventList = eventMarkers.length > COLLAPSED_EVENT_CARD_COUNT;
  const visibleMetricSeries = windowData.metricSeries.filter(
    (series) => !hiddenMetricKeys.includes(series.key),
  );
  const visibleMetricSummaries = windowData.metricSummaries.filter(
    (summary) => !hiddenMetricKeys.includes(summary.key),
  );
  const displayedLanes = filterAppLanes(
    appLanes.lanes,
    visibleBounds,
    windowData.markers,
    showOnlyAppLikeLanes,
    showOnlyFocusLanes,
    showOnlyMarkedLanes,
  );
  const minimapBars = buildMinimapBars(overview.minimapMetric);
  const minimapWindowStyle = buildWindowOverlayStyle(bounds, visibleBounds);

  function focusEvent(event: {
    eventIdentity: string;
    timestampMs: number;
  }) {
    const targetPreset =
      activeWindowPreset.spanMs !== undefined
        ? activeWindowPreset
        : resolveFocusPreset(sessionDurationMs);

    setSelectedEventKey(event.eventIdentity);

    if (targetPreset.spanMs === undefined) {
      return;
    }

    const focusedBounds = buildFocusedTimelineBounds(
      bounds,
      targetPreset.spanMs,
      event.timestampMs,
    );
    setSelectedWindowPresetKey(targetPreset.key);
    setWindowStartPercent(
      buildWindowStartPercent(bounds, targetPreset.spanMs, focusedBounds.startMs),
    );
  }

  function exportCurrentView() {
    const analysisBundle = buildExportAnalysisBundle({
      overview: overview!,
      window: windowData,
      displayedLanes,
      rankings,
    });
    const payload = {
      session_id: overview!.sessionId,
      visible_bounds: {
        start_utc: new Date(visibleBounds.startMs).toISOString(),
        end_utc: new Date(visibleBounds.endMs).toISOString(),
      },
      overview: overview!,
      window: windowData,
      app_lanes: displayedLanes,
      rankings,
      analysis_bundle: analysisBundle,
    };
    downloadJsonPayload(
      `${overview!.sessionId}-${visibleBounds.startMs}-${visibleBounds.endMs}.json`,
      payload,
    );
  }

  async function exportCompleteSession() {
    try {
      const payload = await loadSessionExport(sessionId);
      downloadJsonPayload(`${sessionId}-session-export.json`, payload);
    } catch (error) {
      console.error("failed to export full session", error);
    }
  }

  if (windowData.markers.length === 0 && windowData.metricSeries.length === 0) {
    return (
      <section className={styles.panel}>
        <div className={styles.panelHeaderWithBack}>
          <Link className={styles.backLink} to="/">
            ← 返回会话列表
          </Link>
          <div>
            <h2 className={styles.sectionTitle}>{sessionId}</h2>
            <p className={styles.sectionMeta}>数据来自 GET /sessions/:session_id/review-*</p>
          </div>
        </div>
        <StatusState title="这条 session 还没有可回看的事件或遥测样本。" copy="当前回看工作台只消费已派生出的 review 数据；如果录制时没有事件或遥测样本，这里会明确给出空态。" />
      </section>
    );
  }

  return (
    <div className={styles.panelStack}>
      <section className={styles.panel}>
        <div className={styles.panelHeaderWithBack}>
          <Link className={styles.backLink} to="/">
            ← 返回会话列表
          </Link>
          <div>
            <p className={styles.sectionEyebrow}>Workspace</p>
            <h2 className={styles.sectionTitle}>{sessionId}</h2>
            <p className={styles.sectionMeta}>数据来自 GET /sessions/:session_id/review-overview、/review-window、/app-lanes、/rankings</p>
          </div>
        </div>
        <div className={styles.toolbarRow}>
          <div className={styles.detailMetaGrid}>
            <DetailMeta
              label="Started"
              value={formatLocalDateTime(overview.startedAtUtc ?? sessionId)}
            />
            <DetailMeta
              label="Ended"
              value={
                overview.endedAtUtc
                  ? formatLocalDateTime(overview.endedAtUtc)
                  : overview.endReason === "running"
                    ? "still running"
                    : "not recorded"
              }
            />
            <DetailMeta label="Probe" value={overview.probeStatus} />
            <DetailMeta label="End Reason" value={overview.endReason} />
            {runtimeTruth ? (
              <>
                <DetailMeta label="Host Runtime" value={formatRuntimeHostValue(runtimeTruth)} />
                <DetailMeta label="Capture Truth" value={formatCaptureTruthValue(runtimeTruth)} />
                <DetailMeta
                  label="Foreground Identity"
                  value={formatForegroundIdentityValue(runtimeTruth)}
                />
              </>
            ) : null}
          </div>
          <div className={styles.toolbarActions}>
            <button type="button" className={styles.exportButton} onClick={exportCurrentView}>
              导出当前视图
            </button>
            <button type="button" className={styles.exportButton} onClick={() => void exportCompleteSession()}>
              导出完整会话
            </button>
          </div>
        </div>
        {runtimeTruth && !runtimeTruth.hostIsWindows ? (
          <RuntimeTruthBanner runtimeTruth={runtimeTruth} />
        ) : null}
        <TimelineWindowControls
          bounds={bounds}
          visibleBounds={visibleBounds}
          activePresetKey={activeWindowPreset.key}
          onSelectPreset={(presetKey) => {
            setSelectedWindowPresetKey(presetKey);
            setWindowStartPercent(0);
          }}
          onWindowStartPercentChange={setWindowStartPercent}
          sessionDurationMs={sessionDurationMs}
          windowStartPercent={windowStartPercent}
        />
      </section>

      <section className={styles.panel}>
        <div className={styles.trackSection}>
          <header className={styles.sectionHeader}>
            <div>
              <p className={styles.sectionEyebrow}>缩略导航</p>
              <h2 className={styles.sectionTitle}>全局时间缩略图</h2>
              <p className={styles.sectionMeta}>当前先用前端本地适配后的代表性指标构建缩略图与窗口选区。</p>
            </div>
          </header>
          {overview.minimapMetric === null ? (
            <p className={styles.windowEmptyState}>当前没有可用于缩略图的关键指标。</p>
          ) : (
            <>
              <div className={styles.minimapTrack}>
                <div className={styles.minimapBars}>
                  {minimapBars.map((bar) => (
                    <span
                      key={bar.key}
                      className={styles.minimapBar}
                      style={{ height: `${bar.heightPercent}%` }}
                    />
                  ))}
                </div>
                <div className={styles.minimapWindow} style={minimapWindowStyle} />
              </div>
              <div className={styles.minimapSummaryRow}>
                <span>
                  主指标：{overview.minimapMetric.key}
                </span>
                <span>
                  缩略选区：{formatLocalDateTime(visibleBounds.startMs)} - {formatLocalDateTime(visibleBounds.endMs)}
                </span>
                <span>
                  会话全程：{formatLocalDateTime(bounds.startMs)} - {formatLocalDateTime(bounds.endMs)}
                </span>
              </div>
            </>
          )}
        </div>
      </section>

      <section className={styles.panel}>
        <div className={styles.trackSection}>
          <header className={styles.sectionHeader}>
            <div>
              <p className={styles.sectionEyebrow}>硬件波形轨</p>
              <h2 className={styles.sectionTitle}>硬件微观波形区</h2>
              <p className={styles.sectionMeta}>基于 review window 返回的多指标波形图，并保留现有时间窗口与事件对齐逻辑。</p>
            </div>
          </header>
          {metricSeries.length === 0 ? (
            <StatusState title="这条 session 没有硬件样本。" copy="当前 recorder 会把 probe 派生到 review window；如果 probe 禁用或降级到 0 样本，这里会明确标识。" />
          ) : (
            <>
              <div className={styles.axisGuide}>
                <span className={styles.axisGuideItem}>X 轴：采样时间（本机时间）</span>
                <span className={styles.axisGuideItem}>Y 轴：指标值（同单位共轴）</span>
              </div>
              <div className={styles.hardwareOverviewGrid}>
                {hardwareOverview.map((item) => (
                  <article key={item.key} className={styles.hardwareOverviewCard}>
                    <div className={styles.hardwareOverviewHeader}>
                      <h3 className={styles.hardwareOverviewTitle}>{item.label}</h3>
                      <span
                        className={`${styles.hardwareOverviewBadge} ${
                          item.metricCount > 0
                            ? styles.hardwareOverviewBadgeActive
                            : styles.hardwareOverviewBadgeMuted
                        }`}
                      >
                        {item.statusLabel}
                      </span>
                    </div>
                    <p className={styles.hardwareOverviewDetail}>{item.detailLabel}</p>
                  </article>
                ))}
              </div>
              <div className={styles.metricSummaryGrid}>
                {visibleMetricSummaries.map((summary) => (
                  <article key={summary.key} className={styles.metricSummaryCard}>
                    <div className={styles.metricSummaryHeader}>
                      <span className={styles.metricSummaryCategory}>{summary.categoryLabel}</span>
                      <h3 className={styles.metricSummaryTitle}>{summary.displayLabel}</h3>
                    </div>
                    <p className={styles.metricSummaryKey}>{summary.key}</p>
                    <p className={styles.metricSummaryValue}>
                      最新 {formatMetricValue(summary.latestValue, summary.unit)}
                    </p>
                    <p className={styles.metricSummaryRange}>
                      范围 {formatMetricValue(summary.minValue, summary.unit)} -{" "}
                      {formatMetricValue(summary.maxValue, summary.unit)}
                    </p>
                  </article>
                ))}
              </div>
              <div className={styles.metricLegend}>
                {metricSummaries.map((summary) => (
                  <button
                    key={summary.key}
                    type="button"
                    className={`${styles.metricChip} ${
                      hiddenMetricKeys.includes(summary.key)
                        ? styles.metricChipInactive
                        : styles.metricChipActive
                    }`}
                    aria-pressed={hiddenMetricKeys.includes(summary.key) ? "false" : "true"}
                    onClick={() => {
                      setHiddenMetricKeys((current) =>
                        current.includes(summary.key)
                          ? current.filter((key) => key !== summary.key)
                          : [...current, summary.key],
                      );
                    }}
                  >
                    <span className={styles.metricChipLabel}>{summary.displayLabel}</span>
                    <span className={styles.metricChipKey}>{summary.key}</span>
                    <span className={styles.metricChipValue}>
                      当前 {formatMetricValue(summary.latestValue, summary.unit)}
                    </span>
                  </button>
                ))}
              </div>
              <div className={styles.chartCard}>
                {visibleMetricSeries.length === 0 ? (
                  <p className={styles.chartEmptyState}>至少选择一个指标才能绘制波形。</p>
                ) : (
                  <ReactECharts
                    option={{
                      animation: false,
                      grid: { left: 48, right: 20, top: 16, bottom: 32 },
                      legend: { show: false },
                      tooltip: {
                        trigger: "axis",
                        formatter: (params: Array<{ seriesId?: string; value?: [string, number] }>) =>
                          buildMetricTooltip(params, visibleMetricSummaries),
                      },
                      xAxis: {
                        type: "time",
                        name: "时间（本机时区）",
                        nameLocation: "middle",
                        nameGap: 28,
                        min: visibleBounds.startMs,
                        max: visibleBounds.endMs,
                        axisLabel: {
                          formatter: (value: number) => formatLocalClock(value),
                        },
                      },
                      yAxis: buildMetricAxes(visibleMetricSummaries),
                      series: visibleMetricSeries.map((series) => {
                        const summary = visibleMetricSummaries.find(
                          (item) => item.key === series.key,
                        );
                        const yAxisIndex = visibleMetricSummaries
                          .map((item) => item.unit)
                          .filter((unit, index, array) => array.indexOf(unit) === index)
                          .indexOf(summary?.unit ?? series.unit);

                        return {
                          id: series.key,
                          name: summary?.displayLabel ?? series.key,
                          type: "line",
                          showSymbol: false,
                          yAxisIndex: Math.max(0, yAxisIndex),
                          data: series.points,
                          markLine:
                            selectedEvent !== undefined
                              ? {
                                  symbol: ["none", "none"],
                                  lineStyle: { color: "#0f3f67", width: 1.5, type: "dashed" },
                                  label: { show: true, formatter: selectedEvent.processName },
                                  data: [
                                    {
                                      name: selectedEvent.processName,
                                      xAxis: selectedEvent.timestampUtc,
                                    },
                                  ],
                                }
                              : undefined,
                        };
                      }),
                    }}
                    style={{ height: 320, width: "100%" }}
                  />
                )}
              </div>
              {windowData.anomalySpans.length > 0 ? (
                <div className={styles.anomalyChipRow}>
                  {windowData.anomalySpans.map((span) => (
                    <span key={span.id} className={styles.anomalyChip}>
                      {span.label} · {formatLocalClock(span.startAtUtc)} - {formatLocalClock(span.endAtUtc)}
                    </span>
                  ))}
                </div>
              ) : null}
            </>
          )}
        </div>
      </section>

      <section className={styles.panel}>
        <div className={styles.trackSection}>
          <header className={styles.sectionHeader}>
            <div>
              <p className={styles.sectionEyebrow}>事件轨</p>
              <h2 className={styles.sectionTitle}>瞬态触发标记轨</h2>
              <p className={styles.sectionMeta}>当前直接消费 review window 的 markers，并保留现有的窗口缩放与事件聚合逻辑。</p>
            </div>
          </header>
          {windowData.markers.length === 0 ? (
            <StatusState title="这条 session 没有行为事件。" copy="当前 recorder 只会展示已派生进 review window 的进程事件与窗口切换事件。" />
          ) : (
            <>
              <div className={styles.axisGuide}>
                <span className={styles.axisGuideItem}>X 轴：session 时间</span>
                <span className={styles.axisGuideItem}>Y 轴：排版层，仅为防重叠</span>
              </div>
              <div className={styles.markerSummaryGrid}>
                {windowData.markers.map((marker) => (
                  <article
                    key={marker.id}
                    className={`${styles.markerSummaryCard} ${markerToneClassName(marker.kind)}`}
                  >
                    <p className={styles.markerSummaryKind}>{resolveMarkerKindLabel(marker.kind)}</p>
                    <h3 className={styles.markerSummaryTitle}>
                      {resolveMarkerKindLabel(marker.kind)} · {marker.label}
                    </h3>
                    <p className={styles.markerSummaryMeta}>{formatLocalDateTime(marker.timestampUtc)}</p>
                  </article>
                ))}
              </div>
              <div className={styles.eventRail}>
                <div className={styles.eventRailAxis} />
                {eventTrackMarkers.map((event) => (
                  <div
                    key={event.key}
                    className={styles.eventMarker}
                    style={
                      {
                        left: `${event.offsetPercent}%`,
                        "--event-lane-offset": `${event.laneIndex * 34}px`,
                      } as CSSProperties
                    }
                  >
                    <button
                      type="button"
                      className={`${styles.eventMarkerButton} ${styles.eventMarkerLabel} ${
                        event.labelSide === "end" ? styles.eventMarkerLabelEnd : ""
                      } ${
                        selectedEventKey === event.eventIdentity
                          ? styles.eventMarkerLabelSelected
                          : ""
                      }`}
                      aria-pressed={selectedEventKey === event.eventIdentity ? "true" : "false"}
                      aria-label={`定位到事件 ${event.label}`}
                      onClick={() =>
                        focusEvent({
                          eventIdentity: event.eventIdentity,
                          timestampMs: event.timestampMs,
                        })
                      }
                      title={`${event.timestampLabel} · ${event.eventCount} 个事件`}
                    >
                      {event.label}
                    </button>
                  </div>
                ))}
              </div>
              <div className={styles.eventTickRow}>
                {eventTrackTicks.map((tick, index) => (
                  <span
                    key={tick.key}
                    className={`${styles.eventTick} ${
                      index === 0
                        ? styles.eventTickStart
                        : index === eventTrackTicks.length - 1
                          ? styles.eventTickEnd
                          : ""
                    }`}
                    style={{ left: `${tick.offsetPercent}%` }}
                  >
                    {tick.label}
                  </span>
                ))}
              </div>
              <div className={styles.eventRangeSummary}>
                <span>
                  当前窗口：{formatLocalDateTime(visibleBounds.startMs)} - {formatLocalDateTime(visibleBounds.endMs)}
                </span>
                <span>
                  会话全程：{formatLocalDateTime(bounds.startMs)} - {formatLocalDateTime(bounds.endMs)}
                </span>
              </div>
              {eventMarkers.length === 0 ? (
                <p className={styles.windowEmptyState}>当前时间窗口内没有事件。</p>
              ) : (
                <>
                  <div className={styles.eventList}>
                    {displayedEventMarkers.map((event) => (
                      <article key={event.key} className={styles.eventCard}>
                        <button
                          type="button"
                          className={`${styles.eventCardButton} ${
                            selectedEventKey === event.eventIdentity
                              ? styles.eventCardButtonSelected
                              : ""
                          }`}
                          aria-pressed={selectedEventKey === event.eventIdentity ? "true" : "false"}
                          aria-label={`查看事件 ${event.label}`}
                          onClick={() =>
                            focusEvent({
                              eventIdentity: event.eventIdentity,
                              timestampMs: event.timestampMs,
                            })
                          }
                        >
                          <div className={styles.eventTitleRow}>
                            <h3 className={styles.eventTitle}>{event.label}</h3>
                            <p className={styles.eventMeta}>{event.timestampLabel}</p>
                          </div>
                          <p className={styles.eventMeta}>{event.eventType}</p>
                          <p className={styles.eventMeta}>{event.details}</p>
                        </button>
                      </article>
                    ))}
                  </div>
                  {canToggleEventList ? (
                    <div className={styles.eventListActions}>
                      <button
                        type="button"
                        className={styles.eventListToggle}
                        onClick={() =>
                          setExpandedEventListWindowKey((current) =>
                            current === visibleWindowKey ? undefined : visibleWindowKey,
                          )
                        }
                      >
                        {isEventListExpanded ? "收起事件" : `展开全部事件 (${eventMarkers.length})`}
                      </button>
                    </div>
                  ) : null}
                </>
              )}
            </>
          )}
        </div>
      </section>

      <section className={styles.panel}>
              <div className={styles.workspaceSplit}>
          <div className={styles.trackSection}>
            <header className={styles.sectionHeader}>
              <div>
                <p className={styles.sectionEyebrow}>应用轨道</p>
                <h2 className={styles.sectionTitle}>应用生命周期泳道</h2>
                <p className={styles.sectionMeta}>当前直接消费 app lanes API 返回的 background / in_focus 段。</p>
              </div>
            </header>
            <div className={styles.filterToggleRow}>
              <button
                type="button"
                className={`${styles.filterToggle} ${showOnlyAppLikeLanes ? styles.filterToggleActive : ""}`}
                aria-pressed={showOnlyAppLikeLanes ? "true" : "false"}
                onClick={() => setShowOnlyAppLikeLanes((current) => !current)}
              >
                只看应用语义泳道
              </button>
              <button
                type="button"
                className={`${styles.filterToggle} ${showOnlyFocusLanes ? styles.filterToggleActive : ""}`}
                aria-pressed={showOnlyFocusLanes ? "true" : "false"}
                onClick={() => setShowOnlyFocusLanes((current) => !current)}
              >
                只看焦点泳道
              </button>
              <button
                type="button"
                className={`${styles.filterToggle} ${showOnlyMarkedLanes ? styles.filterToggleActive : ""}`}
                aria-pressed={showOnlyMarkedLanes ? "true" : "false"}
                onClick={() => setShowOnlyMarkedLanes((current) => !current)}
              >
                只看当前窗口触发应用
              </button>
            </div>
            {displayedLanes.length === 0 ? (
              <p className={styles.windowEmptyState}>当前时间窗口内没有可显示的应用泳道。</p>
            ) : (
              <div className={styles.swimlaneList}>
                {displayedLanes.map((lane) => (
                    <div key={lane.id} className={styles.swimlaneRow}>
                      <div className={styles.swimlaneLabelColumn}>
                        <div className={styles.swimlaneLabelRow}>
                          <p className={styles.swimlaneLabel}>
                            {lane.kind === "focus" ? `焦点 · ${lane.label}` : `应用 · ${lane.label}`}
                          </p>
                          {lane.kind === "process" && (lane.instanceCount ?? 0) > 1 ? (
                            <span className={styles.swimlaneInstanceBadge}>
                              {lane.instanceCount} 个实例
                            </span>
                          ) : null}
                          {lane.kind === "process" ? (
                            <span className={swimlaneEvidenceBadgeClassName(lane, runtimeTruth)}>
                              {resolveLaneEvidenceLabel(lane, runtimeTruth)}
                            </span>
                          ) : null}
                        </div>
                        <p className={styles.swimlaneMeta}>
                          {resolveLaneMeta(lane, runtimeTruth)}
                        </p>
                      </div>
                    <div className={styles.swimlaneTrack}>
                      {lane.visibleSegments.map((segment) => (
                        <span
                          key={segment.id}
                          className={`${styles.swimlaneSegment} ${
                            segment.state === "in_focus"
                              ? styles.swimlaneSegmentFocus
                              : styles.swimlaneSegmentBackground
                          }`}
                          style={buildLaneSegmentStyle(segment, visibleBounds)}
                          title={`${lane.label} · ${formatLocalDateTime(segment.startAtUtc)} - ${formatLocalDateTime(segment.endAtUtc)}`}
                        />
                      ))}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>

          <aside className={styles.sidePanel}>
            <header className={styles.sectionHeader}>
              <div>
                <p className={styles.sectionEyebrow}>右侧面板</p>
                <h2 className={styles.sectionTitle}>智能过滤与排行</h2>
                <p className={styles.sectionMeta}>当前优先诚实展示 review rankings 能支持到的排行，其余位置明确标成等待后端资源样本。</p>
              </div>
            </header>
            <div className={styles.rankingGrid}>
              {rankings.groups.map((group) => (
                <article key={group.id} className={styles.rankingCard}>
                  <div className={styles.rankingHeader}>
                    <h3 className={styles.rankingTitle}>{group.title}</h3>
                    <span className={`${styles.badge} ${
                      group.status === "available" ? styles.badgeToneHealthy : styles.badgeToneNeutral
                    }`}>
                      {group.status === "available" ? "available" : "insufficient"}
                    </span>
                  </div>
                  {group.entries.length === 0 ? (
                    <p className={styles.rankingEmpty}>{group.emptyState}</p>
                  ) : (
                    <div className={styles.rankingList}>
                      {group.entries.map((entry) => (
                        <article key={entry.id} className={styles.rankingItem}>
                          <div className={styles.rankingItemHeader}>
                            <h4 className={styles.rankingItemTitle}>{entry.label}</h4>
                            <span className={styles.rankingItemValue}>{entry.valueLabel}</span>
                          </div>
                          <p className={styles.rankingItemReason}>{entry.reason}</p>
                        </article>
                      ))}
                    </div>
                  )}
                </article>
              ))}
            </div>
          </aside>
        </div>
      </section>
    </div>
  );
}

function TimelineWindowControls({
  bounds,
  visibleBounds,
  activePresetKey,
  onSelectPreset,
  onWindowStartPercentChange,
  sessionDurationMs,
  windowStartPercent,
}: {
  bounds: { startMs: number; endMs: number };
  visibleBounds: { startMs: number; endMs: number };
  activePresetKey: string;
  onSelectPreset: (presetKey: string) => void;
  onWindowStartPercentChange: (value: number) => void;
  sessionDurationMs: number;
  windowStartPercent: number;
}) {
  const isZoomedWindow =
    visibleBounds.startMs !== bounds.startMs || visibleBounds.endMs !== bounds.endMs;

  return (
    <section className={styles.windowControls}>
      <div className={styles.windowControlsHeader}>
        <div>
          <p className={styles.windowControlsLabel}>查看窗口</p>
          <p className={styles.windowControlsMeta}>只影响当前回看工作台视图，不请求新增接口。</p>
        </div>
      </div>
      <div className={styles.windowPresetRow}>
        {TIMELINE_WINDOW_PRESETS.map((preset) => {
          const disabled = preset.spanMs !== undefined && preset.spanMs > sessionDurationMs;

          return (
            <button
              key={preset.key}
              type="button"
              className={`${styles.windowPresetButton} ${
                activePresetKey === preset.key ? styles.windowPresetButtonActive : ""
              }`}
              aria-pressed={activePresetKey === preset.key ? "true" : "false"}
              disabled={disabled}
              onClick={() => onSelectPreset(preset.key)}
            >
              {preset.label}
            </button>
          );
        })}
      </div>
      {isZoomedWindow ? (
        <label className={styles.windowSliderBlock}>
          <span className={styles.windowSliderLabel}>时间窗口位置</span>
          <input
            aria-label="时间窗口位置"
            className={styles.windowSlider}
            type="range"
            min="0"
            max="100"
            step="1"
            value={windowStartPercent}
            onChange={(event) => onWindowStartPercentChange(Number(event.target.value))}
          />
        </label>
      ) : null}
    </section>
  );
}

function DetailMeta({ label, value }: { label: string; value: string }) {
  return (
    <article className={styles.detailMetaCard}>
      <p className={styles.detailMetaLabel}>{label}</p>
      <p className={styles.detailMetaValue}>{value}</p>
    </article>
  );
}

function RuntimeTruthBanner({ runtimeTruth }: { runtimeTruth: RecorderRuntimeTruth }) {
  return (
    <section className={styles.runtimeTruthBanner}>
      <p className={styles.runtimeTruthEyebrow}>Data Honesty</p>
      <h3 className={styles.runtimeTruthTitle}>
        当前 recorder 不是 Windows host，当前视图按 non-Windows capture 诚实降级。
      </h3>
      <p className={styles.runtimeTruthCopy}>
        当前 host runtime：{runtimeTruth.hostOs}（非 Windows）
      </p>
      <p className={styles.runtimeTruthCopy}>
        non-Windows capture 不等于 Windows .exe evidence；这里的应用/进程证据不能按 Windows app
        语义解读。
      </p>
      <p className={styles.runtimeTruthCopy}>
        foreground identity 可能退化，前台窗口目前可能只显示 unsupported-non-windows 或其它占位值。
      </p>
    </section>
  );
}

function StatusState({ title, copy }: { title: string; copy: string }) {
  return (
    <section className={styles.statusState}>
      <h3 className={styles.statusTitle}>{title}</h3>
      <p className={styles.statusCopy}>{copy}</p>
    </section>
  );
}

function buildMetricAxes(metricSummaries: Array<{ unit: string; categoryLabel: string }>) {
  const grouped = new Map<string, string[]>();

  for (const summary of metricSummaries) {
    const existingCategories = grouped.get(summary.unit) ?? [];
    if (!existingCategories.includes(summary.categoryLabel)) {
      existingCategories.push(summary.categoryLabel);
    }
    grouped.set(summary.unit, existingCategories);
  }

  return Array.from(grouped.entries()).map(([unit, categories], index) => ({
    type: "value",
    name: `${categories.join(" / ")} (${unit})`,
    position: index % 2 === 0 ? "left" : "right",
    offset: index > 1 ? 48 : 0,
    alignTicks: true,
  }));
}

function buildMetricTooltip(
  params: Array<{ seriesId?: string; value?: [string, number] }>,
  metricSummaries: Array<{ key: string; displayLabel: string; unit: string }>,
) {
  const firstPoint = params[0]?.value?.[0];
  const header = firstPoint ? formatLocalDateTime(firstPoint) : "";
  const body = params
    .map((param) => {
      const summary = metricSummaries.find((item) => item.key === param.seriesId);
      const value = param.value?.[1];
      if (value === undefined) {
        return undefined;
      }

      return `${summary?.displayLabel ?? param.seriesId ?? "指标"}: ${formatMetricValue(
        value,
        summary?.unit ?? "Unknown",
      )}`;
    })
    .filter((line): line is string => line !== undefined)
    .join("<br/>");

  return header === "" ? body : `${header}<br/>${body}`;
}

function resolveFocusPreset(sessionDurationMs: number) {
  const zoomPresets = TIMELINE_WINDOW_PRESETS.filter(
    (preset): preset is (typeof TIMELINE_WINDOW_PRESETS)[number] & { spanMs: number } =>
      preset.spanMs !== undefined && preset.spanMs < sessionDurationMs,
  );

  return zoomPresets[zoomPresets.length - 1] ?? TIMELINE_WINDOW_PRESETS[0];
}

function toneClassName(status: string): string {
  if (status === "healthy") {
    return styles.badgeToneHealthy;
  }

  if (status === "degraded") {
    return styles.badgeToneDegraded;
  }

  return styles.badgeToneNeutral;
}

function formatRuntimeHostValue(runtimeTruth: RecorderRuntimeTruth): string {
  return runtimeTruth.hostIsWindows ? "Windows host" : `${runtimeTruth.hostOs}（非 Windows）`;
}

function formatCaptureTruthValue(runtimeTruth: RecorderRuntimeTruth): string {
  if (runtimeTruth.captureMode === "windows-host") {
    return "Windows .exe evidence";
  }

  return "non-Windows preview";
}

function formatForegroundIdentityValue(runtimeTruth: RecorderRuntimeTruth): string {
  if (runtimeTruth.foregroundWindowSupport === "native") {
    return "Windows foreground identity";
  }

  return "degraded";
}

function markerToneClassName(kind: "start" | "stop" | "focus" | "anomaly"): string {
  if (kind === "start") {
    return styles.markerSummaryStart;
  }

  if (kind === "stop") {
    return styles.markerSummaryStop;
  }

  if (kind === "focus") {
    return styles.markerSummaryFocus;
  }

  return styles.markerSummaryAnomaly;
}

function resolveMarkerKindLabel(kind: "start" | "stop" | "focus" | "anomaly"): string {
  if (kind === "start") {
    return "启动";
  }

  if (kind === "stop") {
    return "退出";
  }

  if (kind === "focus") {
    return "焦点";
  }

  return "异常";
}

function buildWindowOverlayStyle(
  bounds: { startMs: number; endMs: number },
  visibleBounds: { startMs: number; endMs: number },
): CSSProperties {
  const totalDuration = Math.max(bounds.endMs - bounds.startMs, 1000);
  const leftPercent = ((visibleBounds.startMs - bounds.startMs) / totalDuration) * 100;
  const widthPercent = ((visibleBounds.endMs - visibleBounds.startMs) / totalDuration) * 100;

  return {
    left: `${Math.max(0, leftPercent)}%`,
    width: `${Math.min(100, Math.max(4, widthPercent))}%`,
  };
}

function buildMinimapBars(series: ReviewMetricSeries | null) {
  if (series === null || series.points.length === 0) {
    return [];
  }

  const bucketCount = Math.min(28, series.points.length);
  const bucketSize = Math.max(1, Math.floor(series.points.length / bucketCount));
  const values = Array.from({ length: bucketCount }, (_, index) => {
    const startIndex = index * bucketSize;
    const bucket = series.points.slice(startIndex, startIndex + bucketSize);
    const average =
      bucket.reduce((sum, [, value]) => sum + value, 0) / Math.max(bucket.length, 1);

    return {
      key: `${series.key}-${index}`,
      value: average,
    };
  });
  const maxValue = Math.max(...values.map((item) => item.value));
  const minValue = Math.min(...values.map((item) => item.value));
  const range = Math.max(maxValue - minValue, 1);

  return values.map((item) => ({
    ...item,
    heightPercent: 24 + ((item.value - minValue) / range) * 76,
  }));
}

function filterAppLanes(
  lanes: AppLane[],
  visibleBounds: { startMs: number; endMs: number },
  markers: Array<{ label: string; processName: string }>,
  showOnlyAppLikeLanes: boolean,
  showOnlyFocusLanes: boolean,
  showOnlyMarkedLanes: boolean,
): Array<AppLane & { visibleSegments: AppLaneSegment[] }> {
  const markerNames = new Set(markers.flatMap((marker) => [marker.label, marker.processName]));
  const hasExplicitProcessAppLikeHints = lanes.some(
    (lane) => lane.kind === "process" && lane.isAppLike !== null && lane.isAppLike !== undefined,
  );

  return lanes
    .map((lane) => ({
      ...lane,
      visibleSegments: lane.segments.filter((segment) => overlaps(segment, visibleBounds)),
    }))
    .filter((lane) => lane.visibleSegments.length > 0)
    .filter((lane) =>
      showOnlyAppLikeLanes && hasExplicitProcessAppLikeHints
        ? lane.isAppLike === true
        : true,
    )
    .filter((lane) => (showOnlyFocusLanes ? lane.kind === "focus" : true))
    .filter((lane) => (showOnlyMarkedLanes ? markerNames.has(lane.label) : true));
}

function resolveLaneEvidenceLabel(
  lane: AppLane,
  runtimeTruth: RecorderRuntimeTruth | undefined,
): string {
  if (lane.isAppLike === true) {
    return "Windows app";
  }

  if (runtimeTruth && !runtimeTruth.hostIsWindows) {
    return "non-Windows noise";
  }

  return "raw evidence";
}

function resolveLaneMeta(
  lane: AppLane,
  runtimeTruth: RecorderRuntimeTruth | undefined,
): string {
  if (lane.kind === "focus") {
    return "前台焦点段";
  }

  if (lane.isAppLike === true) {
    return "默认视图已按 Windows app 语义保留。";
  }

  if (runtimeTruth && !runtimeTruth.hostIsWindows) {
    return "non-Windows capture 下的 raw evidence，可能包含环境噪声。";
  }

  if (lane.isAppLike === false) {
    return "raw evidence，可能是后台或系统噪声。";
  }

  return "原始进程运行段。";
}

function swimlaneEvidenceBadgeClassName(
  lane: AppLane,
  runtimeTruth: RecorderRuntimeTruth | undefined,
): string {
  const baseClassName = styles.swimlaneEvidenceBadge;

  if (lane.isAppLike === true) {
    return `${baseClassName} ${styles.swimlaneEvidenceBadgeApp}`;
  }

  if (runtimeTruth && !runtimeTruth.hostIsWindows) {
    return `${baseClassName} ${styles.swimlaneEvidenceBadgeNoise}`;
  }

  return `${baseClassName} ${styles.swimlaneEvidenceBadgeRaw}`;
}

function overlaps(
  segment: { startMs: number; endMs: number },
  visibleBounds: { startMs: number; endMs: number },
) {
  return segment.endMs >= visibleBounds.startMs && segment.startMs <= visibleBounds.endMs;
}

function buildLaneSegmentStyle(
  segment: AppLaneSegment,
  visibleBounds: { startMs: number; endMs: number },
): CSSProperties {
  const clippedStart = Math.max(segment.startMs, visibleBounds.startMs);
  const clippedEnd = Math.min(segment.endMs, visibleBounds.endMs);
  const duration = Math.max(visibleBounds.endMs - visibleBounds.startMs, 1000);
  const leftPercent = ((clippedStart - visibleBounds.startMs) / duration) * 100;
  const widthPercent = ((clippedEnd - clippedStart) / duration) * 100;

  return {
    left: `${Math.max(0, leftPercent)}%`,
    width: `${Math.max(2, widthPercent)}%`,
  };
}

export default App;
