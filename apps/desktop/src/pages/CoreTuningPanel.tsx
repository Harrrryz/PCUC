import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import {
  compareCoreTuning,
  listSessions,
  loadCoreTuning,
  saveTuningProfile,
  type CoreTuningReport,
  type TuningProfile,
} from "../api";
import { LoadError, Message } from "../components";
import { formatDateTime, formatNumber } from "../format";

export function CoreTuningPanel({ sessionId }: { sessionId: string }) {
  const report = useQuery({ queryKey: ["cores", sessionId], queryFn: () => loadCoreTuning(sessionId) });

  if (report.isPending) {
    return <Message title="正在读取核心数据…" />;
  }
  if (report.isError) {
    return <LoadError error={report.error} retry={() => report.refetch()} />;
  }
  if (report.data.cores.length === 0) {
    return <Message title="这次录制没有逐核心数据" />;
  }
  return <CoreTable sessionId={sessionId} report={report.data} />;
}

function CoreTable({ sessionId, report }: { sessionId: string; report: CoreTuningReport }) {
  const [baseId, setBaseId] = useState("");
  const [offsets, setOffsets] = useState<Record<string, string>>(() =>
    Object.fromEntries(Object.entries(report.profile.core_offsets).map(([core, offset]) => [core, String(offset)])),
  );
  const [note, setNote] = useState(report.profile.note);
  const queryClient = useQueryClient();
  const sessions = useQuery({ queryKey: ["sessions"], queryFn: listSessions });
  const comparison = useQuery({
    queryKey: ["compare", baseId, sessionId],
    queryFn: () => compareCoreTuning(baseId, sessionId),
    enabled: baseId !== "",
  });
  const save = useMutation({
    mutationFn: (profile: TuningProfile) => saveTuningProfile(sessionId, profile),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ["cores", sessionId] }),
  });

  const deltas = new Map(baseId ? comparison.data?.cores.map((core) => [core.core_index, core]) : []);
  const filled = Object.entries(offsets).filter(([, value]) => value.trim() !== "");
  const isValid = filled.every(([, value]) => /^[+-]?\d{1,3}$/.test(value.trim()));
  const hasLoad = report.cores.some((core) => core.loaded_sample_count > 0);

  return (
    <div className="card table-card">
      <div className="card-title">
        <label>
          对比{" "}
          <select value={baseId} onChange={(event) => setBaseId(event.target.value)}>
            <option value="">不对比</option>
            {sessions.data
              ?.filter((session) => session.session_id !== sessionId && session.probe_status !== "disabled")
              .map((session) => (
                <option key={session.session_id} value={session.session_id}>
                  {formatDateTime(Date.parse(session.started_at_utc))}
                </option>
              ))}
          </select>
        </label>
        {comparison.isError && <span className="danger">对比失败</span>}
      </div>
      <p className="muted hint">
        “满载”只统计活跃占比 {formatNumber(report.loaded_threshold_percent)}% 以上的时刻。Vcore 由所有核心共用，单独测试一个核心时才能对比。
        {!hasLoad && " 这次录制没有满载数据。"}
      </p>
      <table>
        <thead>
          <tr>
            <th>核心</th>
            <th>BIOS 偏移</th>
            <th className="number">满载频率 MHz</th>
            <th className="number">最高频率 MHz</th>
            <th className="number">最高温度 °C</th>
            <th className="number">满载功耗 W</th>
            <th className="number">满载 Vcore V</th>
            <th className="number">满载样本</th>
            <th className="number">硬件错误</th>
          </tr>
        </thead>
        <tbody>
          {report.cores.map((core) => {
            const delta = deltas.get(core.core_index);
            return (
              <tr key={core.core_index}>
                <td>
                  核心 {core.core_index}
                  {core.ccd_index !== null && <small className="muted"> CCD{core.ccd_index}</small>}
                  {core.apic_core_id !== null && core.apic_core_id !== core.core_index && (
                    <small className="muted" title="硬件编号，动 BIOS 前请先核对">
                      {" "}
                      #{core.apic_core_id}
                    </small>
                  )}
                </td>
                <td>
                  <input
                    className="offset"
                    inputMode="numeric"
                    aria-label={`核心 ${core.core_index} BIOS 偏移`}
                    value={offsets[core.core_index] ?? ""}
                    onChange={(event) => setOffsets({ ...offsets, [core.core_index]: event.target.value })}
                  />
                </td>
                <Reading value={core.loaded_effective_clock_mhz} delta={delta?.loaded_effective_clock_mhz}>
                  {core.clock_below_peers && <small className="danger">▼ 低于同组</small>}
                </Reading>
                <Reading value={core.max_effective_clock_mhz} delta={delta?.max_effective_clock_mhz} />
                <Reading value={core.max_temperature_c} delta={delta?.max_temperature_c} digits={1} />
                <Reading value={core.loaded_power_watts} delta={delta?.loaded_power_watts} digits={1} />
                <Reading value={core.loaded_board_vcore_volts} delta={delta?.loaded_board_vcore_volts} digits={3} />
                <td className="number muted">
                  {core.loaded_sample_count}/{core.sample_count}
                </td>
                <td className="number">
                  {core.hardware_error_count > 0 ? (
                    <b className="danger">⚠ {core.hardware_error_count}</b>
                  ) : (
                    0
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {report.unassigned_hardware_error_count > 0 && (
        <p className="danger">⚠ 另有 {report.unassigned_hardware_error_count} 条硬件错误无法对应到具体核心。</p>
      )}
      <form
        className="profile"
        onSubmit={(event) => {
          event.preventDefault();
          save.mutate({
            note,
            core_offsets: Object.fromEntries(filled.map(([core, value]) => [core, Number(value)])),
          });
        }}
      >
        <input
          aria-label="BIOS 设置备注"
          placeholder="BIOS 设置备注，例如 PBO +200"
          value={note}
          onChange={(event) => setNote(event.target.value)}
        />
        <button type="submit" disabled={!isValid || save.isPending}>
          保存 BIOS 设置
        </button>
        {!isValid && <span className="danger">偏移只能填整数</span>}
        {save.isSuccess && <span className="muted">已保存</span>}
        {save.isError && <span className="danger">保存失败</span>}
      </form>
    </div>
  );
}

function Reading({
  value,
  delta,
  digits = 0,
  children,
}: {
  value: number | null;
  delta?: number | null;
  digits?: number;
  children?: React.ReactNode;
}) {
  return (
    <td className="number">
      {formatNumber(value, digits)}
      {delta !== undefined && delta !== null && (
        <small className="muted">
          {" "}
          {delta >= 0 ? "+" : "−"}
          {formatNumber(Math.abs(delta), digits)}
        </small>
      )}
      {children && <div>{children}</div>}
    </td>
  );
}
