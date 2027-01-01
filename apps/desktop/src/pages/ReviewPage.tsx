import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Link, useParams } from "react-router-dom";

import { listSessions, loadWindow, type Device, type MetricSummary } from "../api";
import type { VisibleRange } from "../charts/Chart";
import type { CoreMetric } from "../charts/data";
import { LoadError, Message, Segmented } from "../components";
import { formatDateTime, formatDuration, formatNumber, formatUnit } from "../format";
import { Toolbar } from "../Shell";
import { AnalysisView } from "./AnalysisView";
import { ExportButtons } from "./ExportButtons";
import { DeviceSwitch, TimelineView } from "./TimelineView";
import { plural, tr } from "../language";

/** 切换录制时重新创建页面，避免沿用上一个录制的缩放。 */
export function ReviewPage() {
  const { sessionId = "" } = useParams();
  return <Review key={sessionId} sessionId={sessionId} />;
}

function Review({ sessionId }: { sessionId: string }) {
  const [tab, setTab] = useState<"analysis" | "timeline" | "metrics">("analysis");
  const [baseId, setBaseId] = useState("");
  const [zoom, setZoom] = useState<VisibleRange | null>(null);
  const [device, setDevice] = useState<Device>("cpu");
  const [coreMetric, setCoreMetric] = useState<CoreMetric>("effective_clock");
  const sessions = useQuery({ queryKey: ["sessions"], queryFn: listSessions });
  const full = useQuery({ queryKey: ["window", sessionId], queryFn: () => loadWindow(sessionId) });

  if (full.isPending) {
    return <Message title={tr("Loading recordings…", "正在读取录制…")} />;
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
        detail={`${formatDuration(endMs - startMs)} · ${tr(
          plural(window.anomaly_spans.length, "rapid rise"),
          `${window.anomaly_spans.length} 次快速升温`,
        )}`}
      >
        {tab === "analysis" && (
          <select aria-label={tr("Compare", "对比")} value={baseId} onChange={(event) => setBaseId(event.target.value)}>
            <option value="">{tr("No comparison", "不对比")}</option>
            {(sessions.data ?? [])
              .filter((session) => session.session_id !== sessionId && session.probe_status !== "disabled")
              .map((session) => (
                <option key={session.session_id} value={session.session_id}>
                  {formatDateTime(Date.parse(session.started_at_utc))}
                </option>
              ))}
          </select>
        )}
        {tab === "timeline" && <DeviceSwitch value={device} onChange={setDevice} />}
        {tab === "analysis" && <ExportButtons sessionId={sessionId} bounds={{ startMs, endMs }} />}
        <Segmented
          label={tr("Page", "页面")}
          options={[
            { value: "analysis", label: tr("Analysis", "分析") },
            { value: "timeline", label: tr("Timeline", "时间轴") },
            { value: "metrics", label: tr("All metrics", "全部指标") },
          ]}
          value={tab}
          onChange={setTab}
        />
        <Link className="button" to={`/tuning?session=${sessionId}`}>
          {tr("Analyze cores", "分析核心")}
        </Link>
      </Toolbar>
      {tab === "analysis" && <AnalysisView sessionId={sessionId} baseId={baseId} bounds={{ startMs, endMs }} />}
      {tab === "timeline" && (
        <TimelineView
          sessionId={sessionId}
          device={device}
          full={window}
          zoom={zoom}
          onZoom={setZoom}
          coreMetric={coreMetric}
          onCoreMetric={setCoreMetric}
        />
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
        placeholder={tr(`Search ${summaries.length} metrics`, `搜索 ${summaries.length} 项指标`)}
        aria-label={tr("Search metrics", "搜索指标")}
        value={filter}
        onChange={(event) => setFilter(event.target.value)}
      />
      <table>
        <thead>
          <tr>
            <th>{tr("Metric", "指标")}</th>
            <th>{tr("Category", "类别")}</th>
            <th className="number">{tr("Min", "最低")}</th>
            <th className="number">{tr("Max", "最高")}</th>
            <th className="number">{tr("Last", "最后")}</th>
            <th>{tr("Unit", "单位")}</th>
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
