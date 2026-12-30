import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useSearchParams } from "react-router-dom";

import {
  listSessions,
  loadCoreTuning,
  loadLiveStatus,
  loadRecorderStatus,
  loadTuningProfile,
  loadWindow,
  saveTuningProfile,
  useCpuName,
  useLiveStatus,
  useStability,
  type CoreTuningEntry,
  type CoreTuningReport,
  type StabilityStatus,
  type TimeRange,
} from "../api";
import { showsOffsets } from "../analysis";
import { LoadError, Message } from "../components";
import { formatCoreGroup, formatDateTime, formatNumber, formatShortDate } from "../format";
import { Toolbar } from "../Shell";
import { describeLastTest, describeResult, summarizeFailures } from "../stability";
import {
  buildAiReport,
  describeChange,
  describeCore,
  describeLimits,
  describeOffsetSource,
  summarize,
} from "../tuning";
import { TestDialog, TestProgress } from "./StabilityTest";
import { tr } from "../language";

const LIVE = "live";
const LIVE_HOURS = 24;

interface Analysis {
  report: CoreTuningReport;
  /** 录制分析全程，不限制时间段。 */
  range?: TimeRange;
}

/** 实时数据只分析最近一段，并且不跨越 BIOS 偏移的变化。 */
async function loadAnalysis(sessionId: string): Promise<Analysis | null> {
  if (sessionId !== LIVE) {
    return { report: await loadCoreTuning(sessionId) };
  }
  const { end_at_utc: end } = await loadLiveStatus();
  if (!end) {
    return null;
  }
  const { offsets_since_utc: since } = await loadTuningProfile(LIVE);
  const endMs = Date.parse(end);
  const startMs = Math.max(endMs - LIVE_HOURS * 3_600_000, since ? Date.parse(since) : 0);
  const range = {
    start_at_utc: new Date(Math.min(startMs, endMs)).toISOString(),
    end_at_utc: new Date(endMs).toISOString(),
  };
  return { report: await loadCoreTuning(LIVE, range), range };
}

const useAnalysis = (sessionId: string) =>
  useQuery({
    queryKey: ["cores", sessionId],
    queryFn: () => loadAnalysis(sessionId),
    enabled: sessionId !== "",
    refetchOnWindowFocus: false,
  });

export function TuningPage() {
  const [params, setParams] = useSearchParams();
  const sessionId = params.get("session") ?? LIVE;
  const [baseId, setBaseId] = useState("");
  const sessions = useQuery({ queryKey: ["sessions"], queryFn: listSessions });
  const live = useLiveStatus();
  const cpuName = useCpuName();
  const analysis = useAnalysis(sessionId);
  const base = useAnalysis(baseId);
  // 测试结果对应当前的偏移，只在看实时数据时显示。
  const stability = useStability().data;
  const tests = sessionId === LIVE ? stability : undefined;
  const [isChoosingTest, setIsChoosingTest] = useState(false);

  const recordings = (sessions.data ?? []).filter(
    (session) =>
      session.session_id !== LIVE && (session.probe_status !== "disabled" || session.session_id === sessionId),
  );
  const options = (excludedId: string) =>
    recordings
      .filter((session) => session.session_id !== excludedId)
      .map((session) => (
        <option key={session.session_id} value={session.session_id}>
          {formatDateTime(Date.parse(session.started_at_utc))}
        </option>
      ));
  const report = analysis.data?.report;
  const hasCores = report !== undefined && report.cores.length > 0;
  const change = baseId && base.data && analysis.data ? describeChange(base.data.report, analysis.data.report) : null;

  return (
    <section className="page">
      <Toolbar title={tr("Tuning", "调校")}>
        <select
          aria-label={tr("Data to analyze", "分析的数据")}
          value={sessionId}
          onChange={(event) => {
            setBaseId("");
            setParams(event.target.value === LIVE ? {} : { session: event.target.value });
          }}
        >
          <option value={LIVE}>{tr(`Last ${LIVE_HOURS} hours`, `最近 ${LIVE_HOURS} 小时`)}</option>
          {options("")}
        </select>
        <select aria-label={tr("Compare", "对比")} value={baseId} onChange={(event) => setBaseId(event.target.value)}>
          <option value="">{tr("No comparison", "不对比")}</option>
          {options(sessionId)}
        </select>
        <button type="button" disabled={analysis.isFetching} onClick={() => analysis.refetch()}>
          {analysis.isFetching ? tr("Analyzing…", "正在分析…") : tr("Analyze again", "重新分析")}
        </button>
        {analysis.data && hasCores && (
          // 数据变化后重新显示“复制给 AI”。
          <CopyForAi
            key={`${analysis.dataUpdatedAt}-${change}`}
            sessionId={sessionId}
            analysis={analysis.data}
            change={change}
          />
        )}
      </Toolbar>
      {analysis.isPending ? (
        <Message title={tr("Analyzing…", "正在分析…")} />
      ) : analysis.isError ? (
        <LoadError error={analysis.error} retry={() => analysis.refetch()} />
      ) : !hasCores ? (
        <Message title={tr("No core data", "没有核心数据")}>
          <p className="muted">
            {sessionId === LIVE
              ? tr("Log for a while first, then analyze.", "需要先记录一段时间，才能分析。")
              : tr(
                  "This recording has no per-core data. Please choose another one.",
                  "这次录制没有记录每个核心的数据，请选别的录制。",
                )}
          </p>
        </Message>
      ) : (
        <div className="page-body">
          {tests?.active?.kind === "test" && <TestProgress active={tests.active} />}
          <Conclusion report={report} tests={tests} />
          {sessionId === LIVE && live.data?.is_paused && (
            <p className="change">
              {tr(
                "Logging is paused. Click “Resume logging” at the bottom left before testing.",
                "现在暂停了记录，测试前先点左下角的“继续记录”。",
              )}
            </p>
          )}
          {baseId && (
            <p className="change">
              {base.isError ? tr("Couldn't compare", "对比失败") : (change ?? tr("Comparing…", "正在对比…"))}
            </p>
          )}
          <Cores
            key={sessionId}
            sessionId={sessionId}
            report={report}
            hasOffsets={showsOffsets(cpuName, report.cores)}
            tests={tests}
            startTest={live.data?.is_running ? () => setIsChoosingTest(true) : undefined}
          />
          {isChoosingTest && tests && (
            <TestDialog cores={report.cores} status={tests} onClose={() => setIsChoosingTest(false)} />
          )}
        </div>
      )}
    </section>
  );
}

function CopyForAi({ sessionId, analysis, change }: { sessionId: string; analysis: Analysis; change: string | null }) {
  const copy = useMutation({
    mutationFn: async () => {
      const [status, window] = await Promise.all([
        loadRecorderStatus(),
        loadWindow(sessionId, analysis.range, "cpu.package.temp"),
      ]);
      await navigator.clipboard.writeText(
        buildAiReport({
          cpuName: status.runtime.cpu_name,
          range: analysis.range ?? window.bounds,
          report: analysis.report,
          change,
          rises: window.anomaly_spans,
        }),
      );
    },
  });
  return (
    <button type="button" className="primary" disabled={copy.isPending} onClick={() => copy.mutate()}>
      {copy.isSuccess
        ? tr("Copied", "已复制")
        : copy.isError
          ? tr("Copy failed, retry", "复制失败，重试")
          : tr("Copy for AI", "复制给 AI")}
    </button>
  );
}

function Conclusion({ report, tests }: { report: CoreTuningReport; tests?: StabilityStatus }) {
  const hasPassedTest = (core: CoreTuningEntry) =>
    describeResult(
      core,
      tests?.cores.find((item) => item.core_index === core.core_index),
    ).verdict === "ok";
  const summary = (tests && summarizeFailures(report.cores, tests.cores)) ?? summarize(report, hasPassedTest);
  const lastTest = tests && describeLastTest(tests);
  const limits = describeLimits(report);
  return (
    <div className="conclusion" data-verdict={summary.verdict}>
      <h1>{summary.title}</h1>
      {limits && <p>{limits}</p>}
      {tests?.score && (
        <p>
          {tr("R23 multi-core", "R23 多核")} {formatNumber(tests.score.value)} {tr("points", "分")}
          <span className="muted"> · {formatShortDate(Date.parse(tests.score.tested_at_utc))}</span>
        </p>
      )}
      {lastTest && <p className="danger">{lastTest}</p>}
    </div>
  );
}

function Cores({
  hasOffsets,
  sessionId,
  report,
  tests,
  startTest,
}: {
  sessionId: string;
  report: CoreTuningReport;
  tests?: StabilityStatus;
  hasOffsets: boolean;
  /** 只看不录时不能测试。 */
  startTest?: () => void;
}) {
  const [isEditing, setIsEditing] = useState(false);
  return (
    <>
      <div className="panel-head">
        <span className="muted">
          {[hasOffsets && describeOffsetSource(report), report.profile.note].filter(Boolean).join(" · ")}
        </span>
        {!isEditing && (
          <button type="button" className="text" onClick={() => setIsEditing(true)}>
            {tr("Edit", "修改")}
          </button>
        )}
        {tests && startTest && !isEditing && (
          <button type="button" className="start-test" disabled={tests.active !== null} onClick={startTest}>
            {tr("Test…", "测试…")}
          </button>
        )}
      </div>
      {isEditing ? (
        <OffsetEditor sessionId={sessionId} report={report} hasOffsets={hasOffsets} close={() => setIsEditing(false)} />
      ) : (
        <>
          <table>
            <thead>
              <tr>
                <th>{tr("Core", "核心")}</th>
                {hasOffsets && (
                  <th
                    className="number"
                    title={tr(
                      "Curve Optimizer in the BIOS. Cores are numbered from 0 here; BIOS numbering may differ, so check before changing anything.",
                      "BIOS 里的 Curve Optimizer。核心从 0 开始编号，BIOS 里的编号可能不同，改之前先核对",
                    )}
                  >
                    {tr("CO", "CO 降压")}
                  </th>
                )}
                <th className="number">{tr("All-core clock", "全核满载频率")}</th>
                <th>{tr("Result", "结果")}</th>
                {tests && <th>{tr("Single-core test", "单核测试")}</th>}
              </tr>
            </thead>
            <tbody>
              {report.cores.map((core) => {
                const result = tests?.cores.find((item) => item.core_index === core.core_index);
                const test = describeResult(core, result);
                // 单核测试通过就说明满载过，不再说数据不足。
                const { verdict, label } = describeCore(core, test.verdict === "ok");
                return (
                  <tr key={core.core_index}>
                    <td>
                      {tr("Core", "核心")} {core.core_index}
                      {formatCoreGroup(core) && <small className="muted"> {formatCoreGroup(core)}</small>}
                    </td>
                    {hasOffsets && <td className="number">{core.bios_offset ?? "–"}</td>}
                    <td className="number">
                      {core.shared_load_clock_mhz === null ? "–" : `${formatNumber(core.shared_load_clock_mhz)} MHz`}
                    </td>
                    <td className="verdict" data-verdict={verdict}>
                      {label}
                    </td>
                    {tests && (
                      <td className="verdict" data-verdict={test.verdict} title={result?.message ?? undefined}>
                        {test.label}
                      </td>
                    )}
                  </tr>
                );
              })}
            </tbody>
          </table>
          <Details report={report} />
        </>
      )}
    </>
  );
}

function Details({ report }: { report: CoreTuningReport }) {
  return (
    <details>
      <summary>{tr("Details", "详细数据")}</summary>
      <table>
        <thead>
          <tr>
            <th>{tr("Core", "核心")}</th>
            <th className="number">{tr("Max clock MHz", "最高频率 MHz")}</th>
            <th className="number">{tr("Max temp °C", "最高温度 °C")}</th>
            <th className="number">{tr("Full-load power W", "满载功耗 W")}</th>
            <th
              className="number"
              title={tr(
                "Shared by all cores. Only comparable when one core is tested alone.",
                "所有核心共用，单独测试一个核心时才能对比",
              )}
            >
              {tr("Full-load Vcore V", "满载 Vcore V")}
            </th>
            <th
              className="number"
              title={tr(
                `Seconds the core was active at least ${report.loaded_threshold_percent}% of the time`,
                `核心活跃占比在 ${report.loaded_threshold_percent}% 以上的秒数`,
              )}
            >
              {tr("Full-load time", "满载时间")}
            </th>
          </tr>
        </thead>
        <tbody>
          {report.cores.map((core) => (
            <tr key={core.core_index}>
              <td>
                {tr("Core", "核心")} {core.core_index}
              </td>
              <td className="number">{formatNumber(core.max_effective_clock_mhz)}</td>
              <td className="number">{formatNumber(core.max_temperature_c, 1)}</td>
              <td className="number">{formatNumber(core.loaded_power_watts, 1)}</td>
              <td className="number">{formatNumber(core.loaded_board_vcore_volts, 3)}</td>
              <td className="number">
                {core.loaded_sample_count} {tr("s", "秒")}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </details>
  );
}

function OffsetEditor({
  sessionId,
  report,
  hasOffsets,
  close,
}: {
  sessionId: string;
  report: CoreTuningReport;
  hasOffsets: boolean;
  close: () => void;
}) {
  const [note, setNote] = useState(report.profile.note);
  const [offsets, setOffsets] = useState<Record<string, string>>(() =>
    Object.fromEntries(Object.entries(report.profile.core_offsets).map(([core, offset]) => [core, String(offset)])),
  );
  const queryClient = useQueryClient();
  const filled = Object.entries(offsets).filter(([, value]) => value.trim() !== "");
  const isValid = filled.every(([, value]) => /^[+-]?\d{1,3}$/.test(value.trim()));
  const save = useMutation({
    mutationFn: () => {
      const core_offsets = Object.fromEntries(filled.map(([core, value]) => [core, Number(value)]));
      const saved = report.profile.core_offsets;
      const isUnchanged =
        filled.length === Object.keys(saved).length && filled.every(([core]) => core_offsets[core] === saved[core]);
      // 只改备注时，偏移仍然算自动读取。
      return saveTuningProfile(sessionId, {
        note,
        core_offsets,
        ...(isUnchanged && report.profile.offsets_since_utc
          ? { offsets_since_utc: report.profile.offsets_since_utc }
          : {}),
      });
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: ["cores", sessionId] });
      close();
    },
  });

  return (
    <form
      className="offset-editor"
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate();
      }}
    >
      {hasOffsets && (
        <div className="offset-grid">
          {report.cores.map((core) => (
            <label key={core.core_index}>
              {tr("Core", "核心")} {core.core_index}
              <input
                inputMode="numeric"
                aria-label={`${tr("Core", "核心")} ${core.core_index} ${tr("CO", "CO 降压")}`}
                value={offsets[core.core_index] ?? ""}
                onChange={(event) => setOffsets({ ...offsets, [core.core_index]: event.target.value })}
              />
            </label>
          ))}
        </div>
      )}
      <input
        aria-label={tr("BIOS notes", "BIOS 设置备注")}
        placeholder={tr("BIOS notes, for example PBO +200", "BIOS 设置备注，例如 PBO +200")}
        value={note}
        onChange={(event) => setNote(event.target.value)}
      />
      <div className="panel-head">
        <button type="submit" className="primary" disabled={!isValid || save.isPending}>
          {tr("Save", "保存")}
        </button>
        <button type="button" onClick={close}>
          {tr("Cancel", "取消")}
        </button>
        {!isValid && <span className="danger">{tr("CO must be a whole number", "CO 只能填整数")}</span>}
        {save.isError && <span className="danger">{tr("Couldn't save", "保存失败")}</span>}
        <span className="muted hint">
          {tr("This only changes the notes here, not the BIOS.", "这里只改记录，不会改 BIOS。")}
        </span>
      </div>
    </form>
  );
}
