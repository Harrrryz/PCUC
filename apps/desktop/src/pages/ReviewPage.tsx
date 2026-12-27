import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { Link, useParams } from "react-router-dom";

import {
  loadCoreTuning,
  loadRankings,
  loadWindow,
  type MetricSummary,
  type ReviewWindow,
  type TemperatureRise,
  type TimeRange,
} from "../api";
import { Chart, type VisibleRange } from "../charts/Chart";
import { buildCoreGrid, CPU_TEMPERATURE_KEYS, findSeries, type CoreMetric } from "../charts/data";
import { buildHeatmap, CORE_METRICS } from "../charts/heatmap";
import { PALETTES } from "../charts/palette";
import { buildTimeline } from "../charts/timeline";
import { LoadError, Message, Segmented, Stat } from "../components";
import { formatApp, formatClock, formatDateTime, formatDuration, formatNumber, formatUnit } from "../format";
import { useTheme } from "../theme";
import { CoreTuningPanel } from "./CoreTuningPanel";

/** 超过这个时长的录制，放大后重新读取所选时间段以显示更多细节。 */
const REFETCH_DETAIL_AFTER_MS = 10 * 60_000;
const RISE_CONTEXT_MS = 20_000;
const SETTLE_DELAY_MS = 250;

/** 拖动停下后才更新，避免拖动过程中反复请求和重算。 */
function useSettled(range: VisibleRange): VisibleRange {
  const [settled, setSettled] = useState(range);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(range), SETTLE_DELAY_MS);
    return () => clearTimeout(timer);
  }, [range.startMs, range.endMs]);
  return settled;
}

const toRange = (range: VisibleRange): TimeRange => ({
  start_at_utc: new Date(range.startMs).toISOString(),
  end_at_utc: new Date(range.endMs).toISOString(),
});

export function ReviewPage() {
  const { sessionId = "" } = useParams();
  const [tab, setTab] = useState<"timeline" | "cores">("timeline");
  const full = useQuery({ queryKey: ["window", sessionId], queryFn: () => loadWindow(sessionId) });

  if (full.isPending) {
    return <Message title="正在读取录制…" />;
  }
  if (full.isError) {
    return <LoadError error={full.error} retry={() => full.refetch()} />;
  }
  const window = full.data;
  const startMs = Date.parse(window.bounds.start_at_utc);
  const endMs = Date.parse(window.bounds.end_at_utc);
  const hasCpuTemperature = findSeries(window, ...CPU_TEMPERATURE_KEYS) !== undefined;
  const highest = (...keys: string[]) =>
    window.metric_summaries.find((summary) => keys.includes(summary.key))?.max_value;

  return (
    <section className="page">
      <div className="page-title">
        <div>
          <Link to="/" className="muted">
            ← 录制
          </Link>
          <h1>{formatDateTime(startMs)}</h1>
        </div>
        <Segmented
          label="页面"
          options={[
            { value: "timeline", label: "时间轴" },
            { value: "cores", label: "核心调校" },
          ]}
          value={tab}
          onChange={setTab}
        />
      </div>
      <div className="stats">
        <Stat label="时长" value={formatDuration(endMs - startMs)} />
        <Stat
          label="CPU 最高温度"
          value={formatNumber(highest(...CPU_TEMPERATURE_KEYS), 1)}
          unit="°C"
        />
        <Stat label="CPU 最高功耗" value={formatNumber(highest("cpu.ppt.power", "cpu.package.power"), 1)} unit="W" />
        <Stat label="GPU 最高温度" value={formatNumber(highest("gpu.core.temp"), 1)} unit="°C" />
        <Stat label="快速升温" value={hasCpuTemperature ? String(window.anomaly_spans.length) : "–"} unit="次" />
      </div>
      {tab === "timeline" ? (
        <TimelineView key={sessionId} sessionId={sessionId} full={window} bounds={{ startMs, endMs }} />
      ) : (
        <CoreTuningPanel key={sessionId} sessionId={sessionId} />
      )}
    </section>
  );
}

function TimelineView({
  sessionId,
  full,
  bounds,
}: {
  sessionId: string;
  full: ReviewWindow;
  bounds: VisibleRange;
}) {
  const palette = PALETTES[useTheme().mode];
  const [zoom, setZoom] = useState<VisibleRange | null>(null);
  const [coreMetric, setCoreMetric] = useState<CoreMetric>("effective_clock");
  const visible = zoom ?? bounds;
  const settled = useSettled(visible);
  const isZoomed = visible.startMs > bounds.startMs || visible.endMs < bounds.endMs;
  const needsDetail = isZoomed && bounds.endMs - bounds.startMs > REFETCH_DETAIL_AFTER_MS;

  const detail = useQuery({
    queryKey: ["window", sessionId, settled],
    queryFn: () => loadWindow(sessionId, toRange(settled)),
    enabled: needsDetail,
    placeholderData: keepPreviousData,
  });
  const rankings = useQuery({
    queryKey: ["rankings", sessionId, isZoomed ? settled : null],
    queryFn: () => loadRankings(sessionId, isZoomed ? toRange(settled) : undefined),
    placeholderData: keepPreviousData,
  });
  const cores = useQuery({ queryKey: ["cores", sessionId], queryFn: () => loadCoreTuning(sessionId) });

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
    const ccds = new Map(cores.data?.cores.map((core) => [core.core_index, core.ccd_index]));
    return buildHeatmap(grid, coreMetric, ccds, palette);
  }, [grid, coreMetric, cores.data, palette]);
  const { unit, digits, fromZero } = CORE_METRICS[coreMetric];

  const focusRise = (rise: TemperatureRise) =>
    setZoom({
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
              {formatClock(visible.startMs)} – {formatClock(visible.endMs)}
            </span>
            <button type="button" disabled={!isZoomed} onClick={() => setZoom(null)}>
              显示全程
            </button>
          </div>
          <Chart
            label="温度、功耗、频率、负载和软件时间轴"
            option={timeline.option}
            height={timeline.height}
            visible={visible}
            onZoom={setZoom}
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
                  onChange={setCoreMetric}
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
            hasCpuTemperature={findSeries(full, ...CPU_TEMPERATURE_KEYS) !== undefined}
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
      <MetricTable summaries={full.metric_summaries} />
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
          {hasCpuTemperature ? "这次录制没有快速升温。" : "这次录制没有 CPU 温度，无法判断。"}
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

function MetricTable({ summaries }: { summaries: MetricSummary[] }) {
  const [filter, setFilter] = useState("");
  const keyword = filter.trim().toLowerCase();
  const matched = summaries.filter((summary) =>
    `${summary.display_label} ${summary.category_label} ${summary.key}`.toLowerCase().includes(keyword),
  );
  return (
    <details className="card">
      <summary>全部指标（{summaries.length}）</summary>
      <input
        type="search"
        placeholder="搜索指标"
        aria-label="搜索指标"
        value={filter}
        onChange={(event) => setFilter(event.target.value)}
      />
      <table>
        <thead>
          <tr>
            <th>指标</th>
            <th>类别</th>
            <th className="number">最低</th>
            <th className="number">最高</th>
            <th className="number">最后</th>
            <th>单位</th>
          </tr>
        </thead>
        <tbody>
          {matched.map((summary) => (
            <tr key={summary.key}>
              <td title={summary.key}>{summary.display_label}</td>
              <td className="muted">{summary.category_label}</td>
              <td className="number">{formatNumber(summary.min_value, 1)}</td>
              <td className="number">{formatNumber(summary.max_value, 1)}</td>
              <td className="number">{formatNumber(summary.latest_value, 1)}</td>
              <td className="muted">{formatUnit(summary.unit)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </details>
  );
}
