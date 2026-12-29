import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef } from "react";

import { loadBandSoftware } from "../api";
import { formatApp, formatNumber, formatSeconds } from "../format";
import { tr } from "../language";

export interface SelectedBand {
  core: number;
  band: number;
  label: string;
  seconds: number;
}

/** 显示名称相同的进程合并，从大到小。 */
function mergeByName<T extends { app: string }>(items: T[], read: (item: T) => number): Array<[string, number]> {
  const totals = new Map<string, number>();
  for (const item of items) {
    const name = formatApp(item.app);
    totals.set(name, (totals.get(name) ?? 0) + read(item));
  }
  return [...totals].sort((left, right) => right[1] - left[1]);
}

/** 点击频率表的一格后，列出那段时间在运行的软件。 */
export function BandDialog({
  sessionId,
  selected,
  onClose,
}: {
  sessionId: string;
  selected: SelectedBand;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const software = useQuery({
    queryKey: ["band-software", sessionId, selected.core, selected.band],
    queryFn: () => loadBandSoftware(sessionId, selected.core, selected.band),
  });

  useEffect(() => {
    dialog.current?.showModal();
  }, []);

  return (
    <dialog
      ref={dialog}
      aria-label={tr("Apps at that time", "当时的软件")}
      onClose={onClose}
      onClick={(event) => event.target === dialog.current && dialog.current.close()}
    >
      <div className="dialog-body">
        <header>
          <div>
            <p className="muted">
              {tr("Core", "核心")} {selected.core}
            </p>
            <h1>{selected.label}</h1>
            <p className="muted">
              {tr("Active for", "活跃")} {formatSeconds(selected.seconds)}
            </p>
          </div>
          <button type="button" aria-label={tr("Close", "关闭")} onClick={() => dialog.current?.close()}>
            ✕
          </button>
        </header>
        {software.isPending && <p className="muted">{tr("Loading…", "正在读取…")}</p>}
        {software.isError && <p className="danger">{tr("Couldn't load", "读取失败")}</p>}
        {software.data && (
          <>
            <section>
              <h2>{tr("Highest CPU usage", "CPU 占用最高")}</h2>
              <Ranking
                items={mergeByName(software.data.apps, (item) => item.average_percent)}
                format={(percent) => `${formatNumber(percent, 1)}%`}
              />
            </section>
            <section>
              <h2>{tr("Apps in use", "前台软件")}</h2>
              <Ranking items={mergeByName(software.data.foreground, (item) => item.seconds)} format={formatSeconds} />
            </section>
          </>
        )}
      </div>
    </dialog>
  );
}

const MAX_ITEMS = 5;

function Ranking({ items, format }: { items: Array<[string, number]>; format: (value: number) => string }) {
  const largest = items[0]?.[1] ?? 0;
  if (largest <= 0) {
    return <p className="muted">{tr("No data", "没有数据")}</p>;
  }
  return (
    <ol className="ranking">
      {items.slice(0, MAX_ITEMS).map(([app, value]) => (
        <li key={app}>
          <span className="spread">
            <span className="ellipsis">{app}</span>
            <b>{format(value)}</b>
          </span>
          <i style={{ width: `${(value / largest) * 100}%` }} />
        </li>
      ))}
    </ol>
  );
}
