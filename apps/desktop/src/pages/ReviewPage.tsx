import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useParams } from "react-router-dom";

import { loadWindow, type MetricSummary } from "../api";
import type { VisibleRange } from "../charts/Chart";
import type { CoreMetric } from "../charts/data";
import { LoadError, Message, Segmented } from "../components";
import { formatDateTime, formatDuration, formatNumber, formatUnit } from "../format";
import { Toolbar } from "../Shell";
import { CoreTuningPanel } from "./CoreTuningPanel";
import { TimelineView } from "./TimelineView";

/** 切换录制时重新创建页面，避免沿用上一个录制的缩放。 */
export function ReviewPage() {
  const { sessionId = "" } = useParams();
  return <Review key={sessionId} sessionId={sessionId} />;
}

function Review({ sessionId }: { sessionId: string }) {
  const [tab, setTab] = useState<"timeline" | "cores" | "metrics">("timeline");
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
  return (
    <section className="page">
      <Toolbar
        title={formatDateTime(startMs)}
        detail={`${formatDuration(endMs - startMs)} · ${window.anomaly_spans.length} 次快速升温`}
      >
        <Segmented
          label="页面"
          options={[
            { value: "timeline", label: "时间轴" },
            { value: "cores", label: "核心调校" },
            { value: "metrics", label: "全部指标" },
          ]}
          value={tab}
          onChange={setTab}
        />
      </Toolbar>
      {tab === "timeline" && (
        <TimelineView
          sessionId={sessionId}
          full={window}
          zoom={zoom}
          onZoom={setZoom}
          coreMetric={coreMetric}
          onCoreMetric={setCoreMetric}
        />
      )}
      {tab === "cores" && (
        <div className="page-body">
          <CoreTuningPanel sessionId={sessionId} />
        </div>
      )}
      {tab === "metrics" && (
        <div className="page-body">
          <MetricTable summaries={window.metric_summaries} />
        </div>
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
    <>
      <input
        type="search"
        placeholder={`搜索 ${summaries.length} 项指标`}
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
    </>
  );
}
