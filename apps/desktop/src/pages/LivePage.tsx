import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { Link } from "react-router-dom";

import { loadWindow, toRange, useLiveStatus, type Device, type LiveStatus } from "../api";
import type { VisibleRange } from "../charts/Chart";
import { CPU_TEMPERATURE_KEYS, GPU_PART_KEYS, GPU_TEMPERATURE_KEY, type CoreMetric } from "../charts/data";
import { LoadError, Message, Segmented } from "../components";
import { Toolbar } from "../Shell";
import { DeviceSwitch, TimelineView } from "./TimelineView";
import { tr } from "../language";

const LIVE_SESSION = "live";
const MINUTE = 60_000;

/** 时间段越长，刷新越慢，避免反复读取大量数据。 */
const SPANS = [
  { value: "5", label: tr("5 min", "5 分钟"), ms: 5 * MINUTE, refreshMs: 2_000 },
  { value: "30", label: tr("30 min", "30 分钟"), ms: 30 * MINUTE, refreshMs: 5_000 },
  { value: "120", label: tr("2 h", "2 小时"), ms: 120 * MINUTE, refreshMs: 15_000 },
  { value: "1440", label: tr("24 h", "24 小时"), ms: 1440 * MINUTE, refreshMs: 60_000 },
];

/** 正在看时连续滚动；在用别的软件，或很久没有操作时放慢，避免窗口一直开着白白占用 CPU。 */
type Pace = "active" | "background" | "idle";
const BACKGROUND_AFTER_MS = 5_000;
const IDLE_AFTER_MS = 2 * MINUTE;
const MIN_REFRESH_MS: Record<Pace, number> = { active: 0, background: 5_000, idle: 15_000 };

function usePace(): Pace {
  const [pace, setPace] = useState<Pace>("active");
  useEffect(() => {
    let hasFocus = true;
    let timers: Array<ReturnType<typeof setTimeout>> = [];
    const wake = ({ type }: Pick<Event, "type">) => {
      if (type === "focus" || type === "blur") {
        hasFocus = type === "focus";
      }
      timers.forEach(clearTimeout);
      setPace("active");
      timers = [
        setTimeout(() => setPace("idle"), IDLE_AFTER_MS),
        ...(hasFocus ? [] : [setTimeout(() => setPace("background"), BACKGROUND_AFTER_MS)]),
      ];
    };
    const events = ["pointermove", "pointerdown", "keydown", "wheel", "focus", "blur"];
    events.forEach((event) => globalThis.addEventListener(event, wake));
    wake({ type: "open" });
    return () => {
      timers.forEach(clearTimeout);
      events.forEach((event) => globalThis.removeEventListener(event, wake));
    };
  }, []);
  return pace;
}

const chartMetrics = (coreMetric: CoreMetric) =>
  [
    ...CPU_TEMPERATURE_KEYS,
    GPU_TEMPERATURE_KEY,
    "raw.temperature.gpu_memory_junction",
    "gpu.core.clock",
    "cpu.ppt.power",
    "cpu.package.power",
    "raw.power.package",
    "gpu.package.power",
    "cpu.effective_clock",
    "raw.load.cpu_total",
    // 包含显卡负载。
    ...GPU_PART_KEYS,
    "cpu.core.*.effective_clock",
    `cpu.core.*.${coreMetric}`,
  ].join(",");

export function LivePage() {
  const status = useLiveStatus();

  if (status.isPending) {
    return <Message title={tr("Connecting to the recorder…", "正在连接录制器…")} />;
  }
  if (status.isError) {
    return <LoadError error={status.error} retry={() => status.refetch()} />;
  }
  if (!status.data.is_running && status.data.end_at_utc === null) {
    return (
      <Message title={tr("View-only mode", "现在是只看不录模式")}>
        <p>
          <Link to="/recordings">{tr("See saved recordings", "查看已有录制")}</Link>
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
  /** 鼠标停在图上时不再刷新，方便看清数值。 */
  const [isHovering, setIsHovering] = useState(false);
  const [device, setDevice] = useState<Device>("cpu");
  const [coreMetric, setCoreMetric] = useState<CoreMetric>("effective_clock");
  const span = SPANS.find((item) => item.value === spanValue)!;
  const pace = usePace();
  const refreshMs = Math.max(span.refreshMs, MIN_REFRESH_MS[pace]);
  const isFollowing = status.is_running && !status.is_paused && anchorMs === null && zoom === null;
  const latestMs = () => (status.is_running && !status.is_paused ? Date.now() : Date.parse(status.end_at_utc ?? ""));
  const metrics = chartMetrics(coreMetric);

  const window = useQuery({
    queryKey: ["live-window", span.ms, anchorMs, coreMetric],
    queryFn: () => {
      const endMs = anchorMs ?? (latestMs() || Date.now());
      return loadWindow(LIVE_SESSION, toRange({ startMs: endMs - span.ms, endMs }), metrics);
    },
    refetchInterval: isFollowing && !isHovering ? refreshMs : false,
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
      <Toolbar title={tr("Live", "实时")}>
        {!isFollowing && status.is_running && !status.is_paused && (
          <button
            type="button"
            className="text"
            onClick={() => {
              setZoom(null);
              setAnchorMs(null);
            }}
          >
            {tr("Back to now", "回到现在")}
          </button>
        )}
        <DeviceSwitch value={device} onChange={setDevice} />
        <button
          type="button"
          disabled={!hasOlder}
          aria-label={tr("Earlier", "更早")}
          title={tr("Earlier", "更早")}
          onClick={() => move(-1)}
        >
          ‹
        </button>
        <button
          type="button"
          disabled={anchorMs === null}
          aria-label={tr("Later", "更晚")}
          title={tr("Later", "更晚")}
          onClick={() => move(1)}
        >
          ›
        </button>
        <Segmented
          label={tr("Time range", "时间段")}
          options={SPANS}
          value={spanValue}
          onChange={(value) => {
            setZoom(null);
            setSpanValue(value);
          }}
        />
      </Toolbar>
      {window.isPending && <Message title={tr("Loading…", "正在读取…")} />}
      {window.isError && !window.data && <LoadError error={window.error} retry={() => window.refetch()} />}
      {window.data && (
        <TimelineView
          sessionId={LIVE_SESSION}
          device={device}
          full={window.data}
          metrics={metrics}
          isLive
          follow={isFollowing && pace === "active" ? { refreshMs, isPaused: isHovering } : undefined}
          onHover={(hovering) => {
            setIsHovering(hovering);
            if (!hovering && isFollowing) {
              window.refetch();
            }
          }}
          zoom={zoom}
          onZoom={setZoom}
          coreMetric={coreMetric}
          onCoreMetric={setCoreMetric}
        />
      )}
    </section>
  );
}
