import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Link, useParams } from "react-router-dom";

import { loadWindow, type MetricSummary } from "../api";
import type { VisibleRange } from "../charts/Chart";
import { CPU_TEMPERATURE_KEYS, findSeries, type CoreMetric } from "../charts/data";
import { LoadError, Message, Segmented, Stat } from "../components";
import { formatDateTime, formatDuration, formatNumber, formatUnit } from "../format";
import { CoreTuningPanel } from "./CoreTuningPanel";
import { TimelineView } from "./TimelineView";

export function ReviewPage() {
  const { sessionId = "" } = useParams();
  const [tab, setTab] = useState<"timeline" | "cores">("timeline");
  const [zoom, setZoom] = useState<VisibleRange | null>(null);
  const [coreMetric, setCoreMetric] = useState<CoreMetric>("effective_clock");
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
          <Link to="/recordings" className="muted">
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
        <>
          <TimelineView
            sessionId={sessionId}
            full={window}
            zoom={zoom}
            onZoom={setZoom}
            coreMetric={coreMetric}
            onCoreMetric={setCoreMetric}
          />
          <MetricTable summaries={window.metric_summaries} />
        </>
      ) : (
        <CoreTuningPanel key={sessionId} sessionId={sessionId} />
      )}
    </section>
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
