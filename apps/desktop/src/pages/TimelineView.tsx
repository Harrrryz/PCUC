import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";

import {
  loadCoreTuning,
  loadRankings,
  loadWindow,
  toRange,
  type ReviewWindow,
  type TemperatureRise,
} from "../api";
import { Chart, type VisibleRange } from "../charts/Chart";
import { buildCoreGrid, CPU_TEMPERATURE_KEYS, findSeries, type CoreMetric } from "../charts/data";
import { buildHeatmap, CORE_METRICS } from "../charts/heatmap";
import { PALETTES } from "../charts/palette";
import { buildTimeline } from "../charts/timeline";
import { Segmented } from "../components";
import { formatApp, formatClock, formatNumber, formatRange } from "../format";
import { useTheme } from "../theme";

/** 超过这个时长时，放大后重新读取所选时间段以显示更多细节。 */
const REFETCH_DETAIL_AFTER_MS = 10 * 60_000;
const RISE_CONTEXT_MS = 20_000;
/** 排行只看末尾这一小段，不必读取整段的进程数据。 */
const RANKING_SPAN_MS = 30_000;
const TOPOLOGY_SPAN_MS = 5_000;
const SETTLE_DELAY_MS = 250;

/** 拖回全程时视为没有缩放，实时页面可以继续跟随。 */
const coversAll = (range: VisibleRange, bounds: VisibleRange) =>
  range.startMs - bounds.startMs < 1_000 && bounds.endMs - range.endMs < 1_000;

/** 拖动停下后才更新，避免拖动过程中反复请求和重算。 */
function useSettled(range: VisibleRange): VisibleRange {
  const [settled, setSettled] = useState(range);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(range), SETTLE_DELAY_MS);
    return () => clearTimeout(timer);
  }, [range.startMs, range.endMs]);
  return settled;
}

export function TimelineView({
  sessionId,
  full,
  metrics,
  zoom,
  onZoom,
  coreMetric,
  onCoreMetric,
}: {
  sessionId: string;
  full: ReviewWindow;
  /** 只读取这些指标；不填表示全部。 */
  metrics?: string;
  zoom: VisibleRange | null;
  onZoom: (range: VisibleRange | null) => void;
  coreMetric: CoreMetric;
  onCoreMetric: (metric: CoreMetric) => void;
}) {
  const palette = PALETTES[useTheme().mode];
  const bounds = useMemo(
    () => ({ startMs: Date.parse(full.bounds.start_at_utc), endMs: Date.parse(full.bounds.end_at_utc) }),
    [full],
  );
  const cpuTemperature = findSeries(full, ...CPU_TEMPERATURE_KEYS);
  const visible = zoom ?? bounds;
  const settled = useSettled(visible);
  const isZoomed = visible.startMs > bounds.startMs || visible.endMs < bounds.endMs;
  const needsDetail = isZoomed && bounds.endMs - bounds.startMs > REFETCH_DETAIL_AFTER_MS;

  const detail = useQuery({
    queryKey: ["window", sessionId, settled, metrics],
    queryFn: () => loadWindow(sessionId, toRange(settled), metrics),
    enabled: needsDetail,
    placeholderData: keepPreviousData,
  });
  const rankings = useQuery({
    queryKey: ["rankings", sessionId, settled.endMs],
    queryFn: () =>
      loadRankings(
        sessionId,
        toRange({ startMs: Math.max(settled.startMs, settled.endMs - RANKING_SPAN_MS), endMs: settled.endMs }),
      ),
    placeholderData: keepPreviousData,
  });
  const topology = useQuery({
    queryKey: ["topology", sessionId],
    queryFn: () => loadCoreTuning(sessionId, toRange({ ...bounds, startMs: bounds.endMs - TOPOLOGY_SPAN_MS })),
    staleTime: Infinity,
  });

  const data = needsDetail && detail.data ? detail.data : full;
  const timeline = useMemo(
    () => buildTimeline(data, full.anomaly_spans, bounds, palette),
    [data, full, bounds.startMs, bounds.endMs, palette],
  );
  const grid = useMemo(
    () => buildCoreGrid(data, coreMetric, settled.startMs, settled.endMs),
    [data, coreMetric, settled],
  );
  const heatmap = useMemo(() => {
    const ccds = new Map(topology.data?.cores.map((core) => [core.core_index, core.ccd_index]));
    return buildHeatmap(grid, coreMetric, ccds, palette);
  }, [grid, coreMetric, topology.data, palette]);
  const { unit, digits, fromZero } = CORE_METRICS[coreMetric];

  const focusRise = (rise: TemperatureRise) =>
    onZoom({
      startMs: Math.max(bounds.startMs, Date.parse(rise.start_at_utc) - RISE_CONTEXT_MS),
      endMs: Math.min(bounds.endMs, Date.parse(rise.end_at_utc) + RISE_CONTEXT_MS),
    });

  return (
    <>
      <div className="review">
        <div className="card">
          <div className="card-title">
            <div className="legend">
              {timeline.legend.map((item) => (
                <span key={item.name}>
                  <i style={{ background: item.color }} />
                  {item.name}
                </span>
              ))}
            </div>
            <span className="muted">
              {formatRange(visible.startMs, visible.endMs)}
            </span>
            <button type="button" disabled={!isZoomed} onClick={() => onZoom(null)}>
                显示全程
            </button>
          </div>
          <Chart
            label="温度、功耗、频率、负载和软件时间轴"
            option={timeline.option}
            height={timeline.height}
            visible={visible}
            onZoom={(range) => onZoom(coversAll(range, bounds) ? null : range)}
          />
          {grid.cores.length > 0 && (
            <>
              <div className="card-title heatmap-title">
                <h2>每个核心</h2>
                <Segmented
                  label="核心指标"
                  options={(Object.keys(CORE_METRICS) as CoreMetric[]).map((value) => ({
                    value,
                    label: CORE_METRICS[value].label,
                  }))}
                  value={coreMetric}
                  onChange={onCoreMetric}
                />
                <div className="ramp muted">
                  {formatNumber(fromZero ? 0 : grid.min, digits)}
                  <i style={{ background: `linear-gradient(to right, ${palette.ramp.join(", ")})` }} />
                  {formatNumber(grid.max, digits)} {unit}
                </div>
              </div>
              <Chart label="每个核心随时间的变化" option={heatmap.option} height={heatmap.height} />
            </>
          )}
        </div>
        <aside>
          <RiseList
            rises={full.anomaly_spans}
            hasCpuTemperature={cpuTemperature !== undefined}
            onSelect={focusRise}
          />
          {rankings.data?.groups
            .filter((group) => group.id === "cpu" || group.id === "memory")
            .map((group) => (
              <div className="card" key={group.id}>
                <h2>{group.id === "cpu" ? "CPU 占用" : "内存占用"}</h2>
                <p className="muted hint">{formatClock(settled.endMs)} 前后，按软件合计</p>
                {group.entries.length === 0 ? (
                  <p className="muted">没有数据</p>
                ) : (
                  <ol className="ranking">
                    {group.entries.map((entry) => (
                      <li key={entry.id}>
                        <span title={entry.label}>{formatApp(entry.label)}</span>
                        <b>{entry.value_label}</b>
                      </li>
                    ))}
                  </ol>
                )}
              </div>
            ))}
        </aside>
      </div>
    </>
  );
}

function RiseList({
  rises,
  hasCpuTemperature,
  onSelect,
}: {
  rises: TemperatureRise[];
  hasCpuTemperature: boolean;
  onSelect: (rise: TemperatureRise) => void;
}) {
  return (
    <div className="card">
      <h2>快速升温</h2>
      <p className="muted hint">10 秒内升高 8°C 以上。软件占用只是线索，不一定是原因。</p>
      {rises.length === 0 && (
        <p className="muted">
          {hasCpuTemperature ? "这段时间没有快速升温。" : "没有 CPU 温度数据，无法判断。"}
        </p>
      )}
      {rises.map((rise) => (
        <button type="button" className="rise" key={rise.id} onClick={() => onSelect(rise)}>
          <span className="rise-title">
            <b>
              ▲ {formatNumber(rise.start_value)} → {formatNumber(rise.peak_value)} °C
            </b>
            <span className="muted">{formatClock(Date.parse(rise.start_at_utc))}</span>
          </span>
          <span>
            {rise.foreground_app
              ? `正在使用 ${formatApp(rise.foreground_app)}${rise.foreground_title ? `：${rise.foreground_title}` : ""}`
              : "没有前台窗口信息"}
          </span>
          <UsageIncreases increases={rise.usage_increases} />
          {rise.peak_core_index !== null && (
            <span className="muted">
              最快：核心 {rise.peak_core_index}，{formatNumber(rise.peak_core_clock_mhz)} MHz
            </span>
          )}
        </button>
      ))}
    </div>
  );
}

function UsageIncreases({ increases }: { increases: TemperatureRise["usage_increases"] }) {
  if (increases === null) {
    return <span className="muted">没有可对比的进程数据</span>;
  }
  if (increases.length === 0) {
    return <span className="muted">没有占用明显上涨的软件</span>;
  }
  return (
    <span className="increases" title="按单个核心计算，多线程程序会超过 100%">
      {increases.map((item) => (
        <span key={item.app}>
          {formatApp(item.app)}
          <b>+{formatNumber(item.increase_percent)}%</b>
        </span>
      ))}
    </span>
  );
}
