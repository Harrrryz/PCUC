import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";

import { loadWindow, toRange, type TemperatureRise } from "../api";
import { CPU_TEMPERATURE_KEYS, GPU_TEMPERATURE_KEY } from "../charts/data";
import { describeIncrease, DEVICE_NAMES } from "../charts/timeline";
import { formatApp, formatClock, formatNumber, formatShortDate } from "../format";

const HISTORY_MS = 24 * 3_600_000;
const MAX_HISTORY = 5;

const startOf = (rise: TemperatureRise) => Date.parse(rise.start_at_utc);
const newestFirst = (left: TemperatureRise, right: TemperatureRise) => startOf(right) - startOf(left);

function describeCause(rise: TemperatureRise): string {
  const [top] = rise.usage_increases ?? [];
  return top ? `可能是 ${formatApp(top.app)}` : "没有找到明显原因";
}

function Degrees({ rise }: { rise: TemperatureRise }) {
  return (
    <b>
      {DEVICE_NAMES[rise.device]} {formatNumber(rise.start_value)} → {formatNumber(rise.peak_value)}°C
    </b>
  );
}

/** 默认只显示最近一次，点击查看详细原因。 */
export function RiseList({
  sessionId,
  rises,
  hasCpuTemperature,
  canShowOnChart,
  onShowOnChart,
}: {
  sessionId: string;
  rises: TemperatureRise[];
  hasCpuTemperature: boolean;
  canShowOnChart: (rise: TemperatureRise) => boolean;
  onShowOnChart: (rise: TemperatureRise) => void;
}) {
  const [isExpanded, setIsExpanded] = useState(false);
  const [selected, setSelected] = useState<TemperatureRise | null>(null);
  const ordered = [...rises].sort(newestFirst);
  const shown = isExpanded ? ordered : ordered.slice(0, 1);

  return (
    <section>
      <div className="spread">
        <h2>快速升温</h2>
        {ordered.length > 1 && (
          <button type="button" className="text" aria-expanded={isExpanded} onClick={() => setIsExpanded(!isExpanded)}>
            {isExpanded ? "收起" : `展开全部 ${ordered.length} 次`}
          </button>
        )}
      </div>
      {ordered.length === 0 && (
        <p className="muted">
          {hasCpuTemperature ? "这段时间没有快速升温。" : "没有 CPU 温度数据，无法判断。"}
        </p>
      )}
      {shown.map((rise) => (
        <RiseButton key={rise.id} rise={rise} time={formatClock(startOf(rise))} onClick={() => setSelected(rise)} />
      ))}
      {selected && (
        <RiseDialog
          sessionId={sessionId}
          rise={selected}
          onSelect={setSelected}
          onClose={() => setSelected(null)}
          onShowOnChart={
            canShowOnChart(selected)
              ? () => {
                  onShowOnChart(selected);
                  setSelected(null);
                }
              : undefined
          }
        />
      )}
    </section>
  );
}

function RiseButton({ rise, time, onClick }: { rise: TemperatureRise; time: string; onClick: () => void }) {
  return (
    <button type="button" className="rise" onClick={onClick}>
      <span className="spread">
        <Degrees rise={rise} />
        <span className="muted">{time}</span>
      </span>
      <span className="muted">{describeCause(rise)}</span>
    </button>
  );
}

function RiseDialog({
  sessionId,
  rise,
  onSelect,
  onClose,
  onShowOnChart,
}: {
  sessionId: string;
  rise: TemperatureRise;
  onSelect: (rise: TemperatureRise) => void;
  onClose: () => void;
  onShowOnChart?: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const history = useQuery({
    queryKey: ["rise-history", sessionId, rise.id],
    queryFn: () =>
      loadWindow(
        sessionId,
        toRange({ startMs: startOf(rise) - HISTORY_MS, endMs: startOf(rise) }),
        [...CPU_TEMPERATURE_KEYS, GPU_TEMPERATURE_KEY].join(","),
      ),
  });
  const earlier = (history.data?.anomaly_spans ?? [])
    .filter((item) => startOf(item) < startOf(rise))
    .sort(newestFirst)
    .slice(0, MAX_HISTORY);
  const seconds = Math.max(1, Math.round((Date.parse(rise.end_at_utc) - startOf(rise)) / 1000));

  useEffect(() => {
    dialog.current?.showModal();
  }, []);

  return (
    <dialog
      ref={dialog}
      aria-label="升温详情"
      onClose={onClose}
      onClick={(event) => event.target === dialog.current && dialog.current.close()}
    >
      <div className="dialog-body">
        <header>
          <div>
            <p className="muted">{formatShortDate(startOf(rise))}</p>
            <h1>
              {DEVICE_NAMES[rise.device]} {seconds} 秒升了 {formatNumber(rise.peak_value - rise.start_value)}°C
            </h1>
            <p className="muted">
              从 {formatNumber(rise.start_value)}°C 到 {formatNumber(rise.peak_value)}°C
            </p>
          </div>
          <button type="button" aria-label="关闭" onClick={() => dialog.current?.close()}>
            ✕
          </button>
        </header>
        <section>
          <h2>可能的原因</h2>
          <Causes rise={rise} />
        </section>
        <section>
          <h2>之前几次</h2>
          {history.isPending && <p className="muted">正在读取…</p>}
          {history.isError && <p className="danger">读取失败</p>}
          {history.isSuccess && earlier.length === 0 && <p className="muted">之前没有剧烈升温。</p>}
          {earlier.map((item) => (
            <RiseButton key={item.id} rise={item} time={formatShortDate(startOf(item))} onClick={() => onSelect(item)} />
          ))}
        </section>
        {onShowOnChart && (
          <button type="button" className="primary" onClick={onShowOnChart}>
            在图上查看
          </button>
        )}
      </div>
    </dialog>
  );
}

function Causes({ rise }: { rise: TemperatureRise }) {
  const increases = rise.usage_increases;
  if (increases === null) {
    return <p className="muted">没有可以对比的软件数据。</p>;
  }
  if (increases.length === 0) {
    return <p className="muted">升温时没有哪个软件的占用明显变高。</p>;
  }
  const largest = increases[0].increase_percent;
  return (
    <>
      <ol className="ranking">
        {increases.map((item) => (
          <li key={item.app}>
            <span className="spread">
              <span className="ellipsis" title={item.app}>
                {formatApp(item.app)}
              </span>
              <b>{describeIncrease(rise.device, item.increase_percent)}</b>
            </span>
            <i style={{ width: `${(item.increase_percent / largest) * 100}%` }} />
          </li>
        ))}
      </ol>
      <p className="muted hint">
        升温时{DEVICE_NAMES[rise.device]}占用突然变高的软件，排在前面的可能性更大，但不一定就是原因。
      </p>
    </>
  );
}
