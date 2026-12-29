import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Link } from "react-router-dom";

import { deleteSession, listSessions, loadOverview, useStability, type Session } from "../api";
import { LoadError, Message } from "../components";
import { formatDateTime, formatDuration, formatNumber } from "../format";
import { Toolbar } from "../Shell";

export function RecordingsPage() {
  const sessions = useQuery({ queryKey: ["sessions"], queryFn: listSessions });
  const testSessions = useStability().data?.session_ids ?? [];

  if (sessions.isPending) {
    return <Message title="正在读取录制…" />;
  }
  if (sessions.isError) {
    return <LoadError error={sessions.error} retry={() => sessions.refetch()} />;
  }
  return (
    <section className="page">
      <Toolbar title="录制" detail={`${sessions.data.length} 次`} />
      {sessions.data.length === 0 ? (
        <Message title="还没有录制">
          <p className="muted">点左下角的“开始录制”，或保存刚才几分钟。</p>
        </Message>
      ) : (
        <div className="page-body">
          <table>
            <thead>
              <tr>
                <th>开始时间</th>
                <th>时长</th>
                <th className="number">CPU 最高温度</th>
                <th className="number">GPU 最高温度</th>
                <th>状态</th>
                <th aria-label="操作" />
              </tr>
            </thead>
            <tbody>
              {sessions.data.map((session) => (
                <RecordingRow
                  key={session.session_id}
                  session={session}
                  isTest={testSessions.includes(session.session_id)}
                />
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

function describeStatus(session: Session): string {
  if (session.ended_at_utc === null) {
    return "正在录制";
  }
  return session.end_reason === "completed" ? "正常结束" : "异常中断";
}

function RecordingRow({ session, isTest }: { session: Session; isTest: boolean }) {
  const [isConfirming, setIsConfirming] = useState(false);
  const queryClient = useQueryClient();
  const hasHardware = session.probe_status !== "disabled";
  const overview = useQuery({
    queryKey: ["overview", session.session_id],
    queryFn: () => loadOverview(session.session_id),
    enabled: hasHardware,
  });
  const remove = useMutation({
    mutationFn: () => deleteSession(session.session_id),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["sessions"] }),
  });
  const highest = (...keys: string[]) => {
    const summary = overview.data?.metric_summaries.find((item) => keys.includes(item.key));
    return summary ? `${formatNumber(summary.max_value)} °C` : "–";
  };
  const startMs = Date.parse(session.started_at_utc);
  const endMs = session.ended_at_utc ? Date.parse(session.ended_at_utc) : Date.now();

  return (
    <tr>
      <td>
        <Link to={`/sessions/${session.session_id}`}>{formatDateTime(startMs)}</Link>
        {isTest && <small className="muted"> 测试</small>}
      </td>
      <td>{formatDuration(endMs - startMs)}</td>
      <td className="number">{highest("cpu.package.temp", "raw.temperature.core_(tctl_tdie)")}</td>
      <td className="number">{highest("gpu.core.temp")}</td>
      <td className="muted">
        {describeStatus(session)}
        {!hasHardware && " · 无硬件数据"}
      </td>
      <td className="actions">
        {remove.isError && <span className="danger">删除失败</span>}
        {isConfirming ? (
          <>
            <button type="button" className="danger" disabled={remove.isPending} onClick={() => remove.mutate()}>
              确认删除
            </button>
            <button type="button" onClick={() => setIsConfirming(false)}>
              取消
            </button>
          </>
        ) : (
          session.ended_at_utc !== null && (
            <button type="button" className="quiet" onClick={() => setIsConfirming(true)}>
              删除
            </button>
          )
        )}
      </td>
    </tr>
  );
}
