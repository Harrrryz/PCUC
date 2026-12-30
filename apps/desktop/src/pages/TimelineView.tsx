import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";

import {
  loadAppUsage,
  loadCoreTuning,
  loadRankings,
  loadWindow,
  toRange,
  type RankingGroup,
  type ReviewWindow,
  type TemperatureRise,
} from "../api";
import { Chart, type VisibleRange } from "../charts/Chart";
import {
  buildCoreGrid,
  CPU_TEMPERATURE_KEYS,
  findSeries,
  summarizeApps,
  valueAt,
  type CoreMetric,
} from "../charts/data";
import { buildHeatmap, CORE_METRICS } from "../charts/heatmap";
import { PALETTES, type Palette } from "../charts/palette";
import { assignUsageColors, buildLayers, buildUsageChart, hideApps, mergeApps } from "../charts/usage";
import { buildPanels, buildTimeline, type ChartMetric, type Panel } from "../charts/timeline";
import { Segmented } from "../components";
import { formatApp, formatClock, formatCoreGroup, formatDuration, formatNumber, formatRange } from "../format";
import { useTheme } from "../theme";
import { UsageLegend, useHiddenApps } from "./AnalysisView";
import { RiseList } from "./Rises";
import { tr } from "../language";

/** 超过这个时长时，放大后重新读取所选时间段以显示更多细节。 */
const REFETCH_DETAIL_AFTER_MS = 10 * 60_000;
const RISE_CONTEXT_MS = 20_000;
/** 排行只看末尾这一小段，不必读取整段的进程数据。 */
const RANKING_SPAN_MS = 30_000;
const TOPOLOGY_SPAN_MS = 5_000;
const SETTLE_DELAY_MS = 250;
const MAX_LISTED_APPS = 6;
const USAGE_HEIGHT = 104;
/** 实时刷新会不断产生新的时间段，旧的很快就用不到了。 */
const USAGE_CACHE_MS = 10_000;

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
  isLive = false,
  follow,
  onHover,
  zoom,
  onZoom,
  coreMetric,
  onCoreMetric,
}: {
  sessionId: string;
  full: ReviewWindow;
  /** 只读取这些指标；不填表示全部。 */
  metrics?: string;
  isLive?: boolean;
  /** 正在跟随最新数据时填写。 */
  follow?: { refreshMs: number; isPaused: boolean };
  onHover?: (isHovering: boolean) => void;
  zoom: VisibleRange | null;
  onZoom: (range: VisibleRange | null) => void;
  coreMetric: CoreMetric;
  onCoreMetric: (metric: CoreMetric) => void;
}) {
  const palette: Palette = PALETTES[useTheme().mode];
  const [chartMetric, setChartMetric] = useState<ChartMetric>("temperature");
  const [pointerMs, setPointerMs] = useState<number | null>(null);
  const bounds = useMemo(
    () => ({ startMs: Date.parse(full.bounds.start_at_utc), endMs: Date.parse(full.bounds.end_at_utc) }),
    [full],
  );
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
  const apps = useMemo(() => summarizeApps(full.foreground_activity, settled.startMs, settled.endMs), [full, settled]);
  const usageRange = needsDetail ? settled : bounds;
  const usage = useQuery({
    queryKey: ["app-usage", sessionId, usageRange.startMs, usageRange.endMs, bounds.startMs],
    queryFn: async () => ({ report: await loadAppUsage(sessionId, toRange(usageRange)), bounds }),
    placeholderData: keepPreviousData,
    gcTime: USAGE_CACHE_MS,
  });
  const usageSlots = useRef(new Map<string, number>());
  const [hiddenApps, toggleApp] = useHiddenApps();
  const usageChart = useMemo(() => {
    if (!usage.data) {
      return null;
    }
    const { report, bounds: axis } = usage.data;
    const merged = mergeApps(report);
    assignUsageColors(usageSlots.current, merged, palette.apps.length, report.bucket_ms);
    const layers = buildLayers(report, merged, usageSlots.current, palette);
    const shown = hideApps(merged, layers, hiddenApps);
    return { layers, axis, option: buildUsageChart(report, shown.apps, shown.layers, axis, palette, false) };
  }, [usage.data, hiddenApps, palette]);

  const panels = useMemo(() => buildPanels(data, palette), [data, palette]);
  const option = useMemo(
    () => buildTimeline(data, panels, chartMetric, full.anomaly_spans, bounds, palette),
    [data, panels, chartMetric, full, bounds, palette],
  );
  const grid = useMemo(
    () => buildCoreGrid(data, coreMetric, settled.startMs, settled.endMs),
    [data, coreMetric, settled],
  );
  const heatmap = useMemo(() => {
    const groups = new Map(topology.data?.cores.map((core) => [core.core_index, formatCoreGroup(core)]));
    return buildHeatmap(grid, coreMetric, groups, palette);
  }, [grid, coreMetric, topology.data, palette]);
  const { unit, digits, fromZero } = CORE_METRICS[coreMetric];

  const focusRise = (rise: TemperatureRise) => {
    setChartMetric("temperature");
    onZoom({
      startMs: Math.max(bounds.startMs, Date.parse(rise.start_at_utc) - RISE_CONTEXT_MS),
      endMs: Math.min(bounds.endMs, Date.parse(rise.end_at_utc) + RISE_CONTEXT_MS),
    });
  };

  return (
    <div className="review">
      <div className="review-main">
        <MetricTabs
          panels={panels}
          atMs={pointerMs ?? visible.endMs}
          showTime={pointerMs !== null || !isLive || isZoomed}
          value={chartMetric}
          onChange={setChartMetric}
        />
        <section className="panel grow">
          <div className="panel-head">
            <Legend items={panels[chartMetric].lines.filter((line) => line.points.length > 0)} />
            <span className="muted">
              {follow?.isPaused && tr("Paused, move the mouse away to continue · ", "已停住，移开鼠标继续 · ")}
              {formatRange(visible.startMs, visible.endMs)}
            </span>
            {isZoomed && (
              <button type="button" className="text" onClick={() => onZoom(null)}>
                {tr("Show all", "显示全程")}
              </button>
            )}
          </div>
          <div className="chart-fill">
            <Chart
              label={tr(`${panels[chartMetric].title} and app in use`, `${panels[chartMetric].title}和正在使用的软件`)}
              option={option}
              visible={visible}
              onZoom={(range) => onZoom(coversAll(range, bounds) ? null : range)}
              onPointer={setPointerMs}
              onHover={onHover}
              glide={follow && { range: bounds, ...follow }}
            />
          </div>
          {apps.length > 0 && (
            <ul className="apps" aria-label={tr("Time used by app", "软件使用时长")}>
              {apps.slice(0, MAX_LISTED_APPS).map((item) => (
                <li key={item.app}>
                  {item.app}
                  <span className="muted">{formatDuration(item.durationMs)}</span>
                </li>
              ))}
              {apps.length > MAX_LISTED_APPS && (
                <li className="muted">
                  {tr(`${apps.length - MAX_LISTED_APPS} more`, `另外 ${apps.length - MAX_LISTED_APPS} 个`)}
                </li>
              )}
            </ul>
          )}
        </section>
        {usageChart && (
          <section className="panel cores">
            <div className="panel-head">
              <h2>{tr("CPU usage by app", "CPU 软件占用")}</h2>
              <UsageLegend layers={usageChart.layers} hidden={hiddenApps} onToggle={toggleApp} />
            </div>
            <Chart
              label={tr("CPU usage by app", "CPU 软件占用")}
              option={usageChart.option}
              height={USAGE_HEIGHT}
              visible={visible}
              onZoom={(range) => onZoom(coversAll(range, bounds) ? null : range)}
              onHover={onHover}
              glide={follow && { range: usageChart.axis, ...follow }}
            />
          </section>
        )}
        {grid.cores.length > 0 && (
          <section className="panel cores">
            <div className="panel-head">
              <h2>{tr("Cores", "核心")}</h2>
              <Segmented
                label={tr("Core metric", "核心指标")}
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
            <Chart
              label={tr("Each core over time", "每个核心随时间的变化")}
              option={heatmap.option}
              height={heatmap.height}
              onHover={onHover}
            />
          </section>
        )}
      </div>
      <aside>
        <RiseList
          sessionId={sessionId}
          rises={full.anomaly_spans}
          hasCpuTemperature={findSeries(full, ...CPU_TEMPERATURE_KEYS) !== undefined}
          canShowOnChart={(rise) =>
            Date.parse(rise.start_at_utc) >= bounds.startMs && Date.parse(rise.end_at_utc) <= bounds.endMs
          }
          onShowOnChart={focusRise}
        />
        <Usage groups={rankings.data?.groups ?? []} endMs={settled.endMs} />
      </aside>
    </div>
  );
}

function Legend({ items }: { items: Array<{ name: string; color: string }> }) {
  return (
    <div className="legend">
      {items.map((item) => (
        <span key={item.name}>
          <i style={{ background: item.color }} />
          {item.name}
        </span>
      ))}
    </div>
  );
}

/** 显示鼠标所指时刻的数值，没有指向时显示时间段末尾的数值。 */
function MetricTabs({
  panels,
  atMs,
  showTime,
  value,
  onChange,
}: {
  panels: Record<ChartMetric, Panel>;
  atMs: number;
  showTime: boolean;
  value: ChartMetric;
  onChange: (metric: ChartMetric) => void;
}) {
  return (
    <div className="metrics" role="radiogroup" aria-label={tr("Chart metric", "图表指标")}>
      {(Object.keys(panels) as ChartMetric[]).map((metric) => {
        const { title, unit, lines } = panels[metric];
        const [main, second] = lines;
        const secondValue = valueAt(second.points, atMs);
        return (
          <button
            key={metric}
            type="button"
            role="radio"
            aria-checked={metric === value}
            aria-label={title}
            onClick={() => onChange(metric)}
          >
            <span className="metric-title">
              {title}
              {showTime && <small> {formatClock(atMs)}</small>}
            </span>
            <strong>
              {formatNumber(valueAt(main.points, atMs))}
              <small>{unit}</small>
            </strong>
            <span className="muted">
              {main.name}
              {secondValue !== undefined && ` · ${second.name} ${formatNumber(secondValue)}`}
            </span>
          </button>
        );
      })}
    </div>
  );
}

function Usage({ groups, endMs }: { groups: RankingGroup[]; endMs: number }) {
  const [groupId, setGroupId] = useState("cpu");
  const group = groups.find((item) => item.id === groupId);
  const entries = group?.entries ?? [];
  const largest = Math.max(...entries.map((entry) => parseFloat(entry.value_label)), 0);
  return (
    <section>
      <div className="spread">
        <h2>{tr("Top usage", "占用最高")}</h2>
        <Segmented
          label={tr("Usage type", "占用类型")}
          options={[
            { value: "cpu", label: "CPU" },
            { value: "memory", label: tr("Memory", "内存") },
            { value: "gpu", label: tr("GPU", "显卡") },
          ]}
          value={groupId}
          onChange={setGroupId}
        />
      </div>
      <p className="muted hint">{formatClock(endMs)}</p>
      {entries.length === 0 && <p className="muted">{tr("No data", "没有数据")}</p>}
      <ol className="ranking">
        {entries.map((entry) => (
          <li key={entry.id}>
            <span className="spread">
              <span className="ellipsis" title={groupId === "gpu" ? `${entry.label}\n${entry.reason}` : entry.label}>
                {formatApp(entry.label)}
              </span>
              <b>{entry.value_label}</b>
            </span>
            <i style={{ width: `${largest > 0 ? (parseFloat(entry.value_label) / largest) * 100 : 0}%` }} />
          </li>
        ))}
      </ol>
      {group?.note && <p className="muted hint">{group.note}</p>}
    </section>
  );
}
