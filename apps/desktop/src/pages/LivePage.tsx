import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Link } from "react-router-dom";

import {
  loadLiveStatus,
  loadWindow,
  pauseLive,
  resumeLive,
  saveRecent,
  startRecording,
  stopRecording,
  toRange,
  type LiveStatus,
  type ReviewWindow,
  type SavedRecording,
} from "../api";
import type { VisibleRange } from "../charts/Chart";
import { CPU_TEMPERATURE_KEYS, type CoreMetric } from "../charts/data";
import { LoadError, Message, Segmented, Stat } from "../components";
import { formatDuration, formatNumber, formatShortDate } from "../format";
import { TimelineView } from "./TimelineView";

const LIVE_SESSION = "live";
const MINUTE = 60_000;
const RECENT_MINUTES = 5;

/** 时间段越长，刷新越慢，避免反复读取大量数据。 */
const SPANS = [
  { value: "5", label: "5 分钟", ms: 5 * MINUTE, refreshMs: 2_000 },
  { value: "30", label: "30 分钟", ms: 30 * MINUTE, refreshMs: 5_000 },
  { value: "120", label: "2 小时", ms: 120 * MINUTE, refreshMs: 15_000 },
  { value: "1440", label: "24 小时", ms: 1440 * MINUTE, refreshMs: 60_000 },
];

const chartMetrics = (coreMetric: CoreMetric) =>
  [
    ...CPU_TEMPERATURE_KEYS,
    "gpu.core.temp",
    "cpu.ppt.power",
    "cpu.package.power",
    "raw.power.package",
    "gpu.package.power",
    "cpu.effective_clock",
    "raw.load.cpu_total",
    "gpu.load",
    "cpu.core.*.effective_clock",
    `cpu.core.*.${coreMetric}`,
  ].join(",");

export function LivePage() {
  const status = useQuery({ queryKey: ["live"], queryFn: loadLiveStatus, refetchInterval: 2_000 });

  if (status.isPending) {
    return <Message title="正在连接录制器…" />;
  }
  if (status.isError) {
    return <LoadError error={status.error} retry={() => status.refetch()} />;
  }
  if (!status.data.is_running && status.data.end_at_utc === null) {
    return (
      <Message title="现在是只看不录模式">
        <p>
          <Link to="/recordings">查看已有录制</Link>
        </p>
      </Message>
    );
  }
  return <LiveView status={status.data} />;
}

function LiveView({ status }: { status: LiveStatus }) {
  const [spanValue, setSpanValue] = useState(SPANS[0].value);
  /** 为空表示跟随最新数据。 */
  const [anchorMs, setAnchorMs] = useState<number | null>(null);
  const [zoom, setZoom] = useState<VisibleRange | null>(null);
  const [coreMetric, setCoreMetric] = useState<CoreMetric>("effective_clock");
  const span = SPANS.find((item) => item.value === spanValue)!;
  const isFollowing = status.is_running && !status.is_paused && anchorMs === null && zoom === null;
  const latestMs = () => (status.is_running && !status.is_paused ? Date.now() : Date.parse(status.end_at_utc ?? ""));
  const metrics = chartMetrics(coreMetric);

  const window = useQuery({
    queryKey: ["live-window", span.ms, anchorMs, coreMetric],
    queryFn: () => {
      const endMs = anchorMs ?? (latestMs() || Date.now());
      return loadWindow(LIVE_SESSION, toRange({ startMs: endMs - span.ms, endMs }), metrics);
    },
    refetchInterval: isFollowing ? span.refreshMs : false,
    placeholderData: keepPreviousData,
  });

  const move = (direction: -1 | 1) => {
    const next = (anchorMs ?? latestMs()) + (direction * span.ms) / 2;
    setZoom(null);
    setAnchorMs(next >= latestMs() ? null : next);
  };
  const shownStartMs = window.data ? Date.parse(window.data.bounds.start_at_utc) : 0;
  const hasOlder = status.start_at_utc !== null && Date.parse(status.start_at_utc) < shownStartMs;

  return (
    <section className="page">
      <LiveControls status={status} />
      <CurrentValues window={window.data} />
      <div className="live-range">
        <Segmented
          label="时间段"
          options={SPANS}
          value={spanValue}
          onChange={(value) => {
            setZoom(null);
            setSpanValue(value);
          }}
        />
        <button type="button" disabled={!hasOlder} onClick={() => move(-1)}>
          ← 更早
        </button>
        <button type="button" disabled={anchorMs === null} onClick={() => move(1)}>
          更晚 →
        </button>
        {!isFollowing && status.is_running && !status.is_paused && (
          <button
            type="button"
            onClick={() => {
              setZoom(null);
              setAnchorMs(null);
            }}
          >
            回到现在
          </button>
        )}
      </div>
      {window.isError && !window.data && <LoadError error={window.error} retry={() => window.refetch()} />}
      {window.data && (
        <TimelineView
          sessionId={LIVE_SESSION}
          full={window.data}
          metrics={metrics}
          zoom={zoom}
          onZoom={setZoom}
          coreMetric={coreMetric}
          onCoreMetric={setCoreMetric}
        />
      )}
    </section>
  );
}

function LiveControls({ status }: { status: LiveStatus }) {
  const queryClient = useQueryClient();
  const [saved, setSaved] = useState<SavedRecording | null>(null);
  const action = useMutation({
    mutationFn: async (run: () => Promise<SavedRecording | void>) => (await run()) ?? null,
    onMutate: () => setSaved(null),
    onSuccess: (result) => {
      setSaved(result);
      void queryClient.invalidateQueries({ queryKey: ["live"] });
      void queryClient.invalidateQueries({ queryKey: ["sessions"] });
    },
  });
  const isRecording = status.recording_since_utc !== null;
  const isDisabled = !status.is_running || action.isPending;

  return (
    <>
      <div className="page-title">
        <div>
          <h1>实时</h1>
          <p className="muted hint">{describeStatus(status)}</p>
        </div>
        <div className="buttons">
          <button
            type="button"
            className={isRecording ? "recording" : "primary"}
            disabled={isDisabled || (status.is_paused && !isRecording)}
            onClick={() => action.mutate(isRecording ? stopRecording : startRecording)}
          >
            {isRecording
              ? `■ 停止录制 ${formatDuration(Date.now() - Date.parse(status.recording_since_utc!))}`
              : "● 开始录制"}
          </button>
          <button type="button" disabled={isDisabled} onClick={() => action.mutate(() => saveRecent(RECENT_MINUTES))}>
            保存刚才 {RECENT_MINUTES} 分钟
          </button>
          <button type="button" disabled={isDisabled} onClick={() => action.mutate(status.is_paused ? resumeLive : pauseLive)}>
            {status.is_paused ? "继续记录" : "暂停记录"}
          </button>
        </div>
      </div>
      {status.is_running && status.probe_status === "degraded" && (
        <p className="notice">⚠ 读不到 CPU 温度等硬件数据，通常是因为录制器没有以管理员身份运行。</p>
      )}
      {action.isPending && <p className="notice">正在处理…</p>}
      {action.isError && <p className="notice danger">操作失败，请重试。</p>}
      {saved && (
        <p className="notice" role="status">
          {saved.session_id ? (
            <>
              录制已保存。<Link to={`/sessions/${saved.session_id}`}>查看</Link>
            </>
          ) : (
            "这段时间没有数据，没有保存。"
          )}
        </p>
      )}
    </>
  );
}

function describeStatus(status: LiveStatus): string {
  const stored = status.start_at_utc
    ? `最早可以看到 ${formatShortDate(Date.parse(status.start_at_utc))}`
    : "还没有数据";
  const state = !status.is_running ? "没有在记录" : status.is_paused ? "已暂停记录" : "正在记录";
  return `${state} · 保留最近 ${status.retention_hours} 小时 · ${stored}`;
}

function CurrentValues({ window }: { window: ReviewWindow | undefined }) {
  const latest = (...keys: string[]) =>
    window?.metric_summaries.find((summary) => keys.includes(summary.key))?.latest_value;
  return (
    <div className="stats">
      <Stat label="CPU 温度" value={formatNumber(latest(...CPU_TEMPERATURE_KEYS), 1)} unit="°C" />
      <Stat label="CPU 功耗" value={formatNumber(latest("cpu.ppt.power", "cpu.package.power"), 1)} unit="W" />
      <Stat label="CPU 负载" value={formatNumber(latest("raw.load.cpu_total"))} unit="%" />
      <Stat label="GPU 温度" value={formatNumber(latest("gpu.core.temp"), 1)} unit="°C" />
      <Stat label="GPU 功耗" value={formatNumber(latest("gpu.package.power"), 1)} unit="W" />
    </div>
  );
}
