import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";

import { loadWindow, toRange, type Device, type TemperatureRise } from "../api";
import { CPU_TEMPERATURE_KEYS, GPU_TEMPERATURE_KEY } from "../charts/data";
import { describeIncrease, describeRiseRange, describeRiseSize, DEVICE_NAMES } from "../charts/timeline";
import { formatApp, formatClock, formatNumber, formatShortDate } from "../format";
import { tr } from "../language";

const HISTORY_MS = 24 * 3_600_000;
const MAX_HISTORY = 5;

const startOf = (rise: TemperatureRise) => Date.parse(rise.start_at_utc);
const newestFirst = (left: TemperatureRise, right: TemperatureRise) => startOf(right) - startOf(left);

function describeCause(rise: TemperatureRise): string {
  const [top] = rise.usage_increases ?? [];
  return top
    ? tr(`Probably ${formatApp(top.app)}`, `可能是 ${formatApp(top.app)}`)
    : tr("No clear cause found", "没有找到明显原因");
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
  device,
  hasTemperature,
  canShowOnChart,
  onShowOnChart,
}: {
  sessionId: string;
  rises: TemperatureRise[];
  device: Device;
  hasTemperature: boolean;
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
        <h2>{tr("Rapid rises", "快速升温")}</h2>
        {ordered.length > 1 && (
          <button type="button" className="text" aria-expanded={isExpanded} onClick={() => setIsExpanded(!isExpanded)}>
            {isExpanded ? tr("Show less", "收起") : tr(`Show all ${ordered.length}`, `展开全部 ${ordered.length} 次`)}
          </button>
        )}
      </div>
      {ordered.length === 0 && (
        <p className="muted">
          {hasTemperature
            ? tr("No rapid rises in this period.", "这段时间没有快速升温。")
            : tr(
                `No ${DEVICE_NAMES[device]} temperature data, so this can't be checked.`,
                `没有${device === "cpu" ? " CPU " : "显卡"}温度数据，无法判断。`,
              )}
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

  useEffect(() => {
    dialog.current?.showModal();
  }, []);

  return (
    <dialog
      ref={dialog}
      aria-label={tr("Temperature rise details", "升温详情")}
      onClose={onClose}
      onClick={(event) => event.target === dialog.current && dialog.current.close()}
    >
      <div className="dialog-body">
        <header>
          <div>
            <p className="muted">{formatShortDate(startOf(rise))}</p>
            <h1>{describeRiseSize(rise)}</h1>
            <p className="muted">{describeRiseRange(rise)}</p>
          </div>
          <button type="button" aria-label={tr("Close", "关闭")} onClick={() => dialog.current?.close()}>
            ✕
          </button>
        </header>
        <section>
          <h2>{tr("Possible causes", "可能的原因")}</h2>
          <Causes rise={rise} />
        </section>
        <section>
          <h2>{tr("Earlier rises", "之前几次")}</h2>
          {history.isPending && <p className="muted">{tr("Loading…", "正在读取…")}</p>}
          {history.isError && <p className="danger">{tr("Couldn't load", "读取失败")}</p>}
          {history.isSuccess && earlier.length === 0 && (
            <p className="muted">{tr("No sharp rises before this one.", "之前没有剧烈升温。")}</p>
          )}
          {earlier.map((item) => (
            <RiseButton
              key={item.id}
              rise={item}
              time={formatShortDate(startOf(item))}
              onClick={() => onSelect(item)}
            />
          ))}
        </section>
        {onShowOnChart && (
          <button type="button" className="primary" onClick={onShowOnChart}>
            {tr("Show on chart", "在图上查看")}
          </button>
        )}
      </div>
    </dialog>
  );
}

function Causes({ rise }: { rise: TemperatureRise }) {
  const increases = rise.usage_increases;
  if (increases === null) {
    return <p className="muted">{tr("No app data to compare with.", "没有可以对比的软件数据。")}</p>;
  }
  if (increases.length === 0) {
    return (
      <p className="muted">
        {tr("No app got noticeably busier during the rise.", "升温时没有哪个软件的占用明显变高。")}
      </p>
    );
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
    </>
  );
}
