import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import { Link, NavLink } from "react-router-dom";

import {
  pauseLive,
  resumeLive,
  saveRecent,
  startRecording,
  stopRecording,
  useLiveStatus,
  type LiveStatus,
  type SavedRecording,
} from "./api";
import { formatBytes, formatDuration, formatShortDate } from "./format";
import { tr } from "./language";

const RECENT_MINUTES = 5;

const ICONS = {
  live: "M2 9h3l2-5 3 10 2-5h4",
  recordings: "M3 4.5h12M3 9h12M3 13.5h12",
  tuning: "M5 5h8v8H5zM7 2.5V5M11 2.5V5M7 13v2.5M11 13v2.5M2.5 7H5M2.5 11H5M13 7h2.5M13 11h2.5",
  ai: "M3 3.5h12v8.5H8.5L5 15v-3H3z",
  settings: "M3 5.5h6m4 0h2M3 12.5h2m4 0h6M11 3.5v4M7 10.5v4",
};

function Icon({ path }: { path: string }) {
  return (
    <svg viewBox="0 0 18 18" width="18" height="18" aria-hidden="true">
      <path d={path} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

/** 软件外框：侧栏、内容区和状态栏铺满窗口，只有内容区内部滚动。 */
export function Shell({ children }: { children: ReactNode }) {
  const status = useLiveStatus();
  return (
    <div className="app">
      <aside className="sidebar">
        <nav>
          <NavLink to="/" end>
            <Icon path={ICONS.live} />
            {tr("Live", "实时")}
          </NavLink>
          <NavLink to="/recordings">
            <Icon path={ICONS.recordings} />
            {tr("Recordings", "录制")}
          </NavLink>
          <NavLink to="/tuning">
            <Icon path={ICONS.tuning} />
            {tr("Tuning", "调校")}
          </NavLink>
          <NavLink to="/ai">
            <Icon path={ICONS.ai} />
            AI
          </NavLink>
          <NavLink to="/settings">
            <Icon path={ICONS.settings} />
            {tr("Settings", "设置")}
          </NavLink>
        </nav>
        {status.data?.is_running && <RecordControls status={status.data} />}
      </aside>
      <main>{children}</main>
      <StatusBar status={status.data} isOffline={status.isError} />
    </div>
  );
}

function RecordControls({ status }: { status: LiveStatus }) {
  const queryClient = useQueryClient();
  const [saved, setSaved] = useState<SavedRecording | null>(null);
  const action = useMutation({
    mutationFn: async (run: () => Promise<SavedRecording | void>) => (await run()) ?? null,
    onMutate: () => setSaved(null),
    onSuccess: (result) => {
      setSaved(result);
      void queryClient.invalidateQueries({ queryKey: ["live"] });
      void queryClient.invalidateQueries({ queryKey: ["sessions"] });
    },
  });
  const isRecording = status.recording_since_utc !== null;

  return (
    <div className="record">
      {action.isError && <p className="danger">{tr("That didn't work. Please try again.", "操作失败，请重试。")}</p>}
      {saved && (
        <p role="status">
          {saved.session_id ? (
            <>
              {tr("Recording saved.", "录制已保存。")}{" "}
              <Link to={`/sessions/${saved.session_id}`}>{tr("Open", "查看")}</Link>
            </>
          ) : (
            tr("Nothing was saved because there was no data for that period.", "这段时间没有数据，没有保存。")
          )}
        </p>
      )}
      <button
        type="button"
        className={isRecording ? "recording" : "primary"}
        disabled={action.isPending || (status.is_paused && !isRecording)}
        onClick={() => action.mutate(isRecording ? stopRecording : startRecording)}
      >
        {isRecording
          ? `■ ${tr("Stop recording", "停止录制")} ${formatDuration(Date.now() - Date.parse(status.recording_since_utc!))}`
          : tr("● Start recording", "● 开始录制")}
      </button>
      <button type="button" disabled={action.isPending} onClick={() => action.mutate(() => saveRecent(RECENT_MINUTES))}>
        {tr(`Save last ${RECENT_MINUTES} min`, `保存刚才 ${RECENT_MINUTES} 分钟`)}
      </button>
      <button
        type="button"
        disabled={action.isPending}
        onClick={() => action.mutate(status.is_paused ? resumeLive : pauseLive)}
      >
        {status.is_paused ? tr("Resume logging", "继续记录") : tr("Pause logging", "暂停记录")}
      </button>
    </div>
  );
}

function StatusBar({ status, isOffline }: { status: LiveStatus | undefined; isOffline: boolean }) {
  const isActive = !isOffline && status?.is_running === true && !status.is_paused;
  const state = isOffline
    ? tr("Can't reach the recorder", "连不上录制器")
    : !status
      ? tr("Connecting…", "正在连接…")
      : !status.is_running
        ? tr("View only", "只看不录")
        : status.is_paused
          ? tr("Logging paused", "已暂停记录")
          : tr("Logging", "正在记录");
  return (
    <footer className="statusbar">
      <span>
        <i className={isActive ? "dot" : "dot off"} />
        {state}
      </span>
      {isActive && status.probe_status === "degraded" && (
        <span className="danger">
          {tr(
            "⚠ Can't read the CPU temperature. The recorder may not be running as administrator.",
            "⚠ 读不到 CPU 温度，录制器可能没有以管理员身份运行",
          )}
        </span>
      )}
      {!isOffline && status?.start_at_utc && (
        <>
          <span>
            {tr("Oldest", "最早")} {formatShortDate(Date.parse(status.start_at_utc))}
          </span>
          <span>
            {tr("About", "约")} {formatBytes(status.used_bytes)} / {formatBytes(status.max_bytes)}
          </span>
        </>
      )}
    </footer>
  );
}

/** 每页顶部的标题和操作。 */
export function Toolbar({ title, detail, children }: { title: string; detail?: string; children?: ReactNode }) {
  return (
    <header className="toolbar">
      <h1>{title}</h1>
      {detail && <span className="muted">{detail}</span>}
      <div className="toolbar-actions">{children}</div>
    </header>
  );
}
