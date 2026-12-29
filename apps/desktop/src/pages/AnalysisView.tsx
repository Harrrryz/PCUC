import { useQuery } from "@tanstack/react-query";
import { useMemo, useState, type ReactNode } from "react";

import {
  countTestedCores,
  describeBands,
  describeOffsets,
  MIN_SWITCHES,
  summarizeSwitches,
  type SwitchSummary,
} from "../analysis";
import {
  loadAnalysis,
  loadAppUsage,
  type CoreActivity,
  type CurvePoint,
  type LimitPeak,
  type RecordingAnalysis,
} from "../api";
import { Chart, type VisibleRange } from "../charts/Chart";
import { buildCurveChart, MIN_CURVE_POINTS, type CurveStyle } from "../charts/curve";
import { PALETTES, readableInk, type Palette } from "../charts/palette";
import { assignUsageColors, buildLayers, buildUsageChart, hideApps, mergeApps, type AppLoad, type UsageLayer } from "../charts/usage";
import { LoadError, Message, Segmented } from "../components";
import { formatApp, formatChange, formatNumber, formatSeconds, formatShortDate } from "../format";
import { useTheme } from "../theme";
import { LIMITS } from "../tuning";
import { BandDialog, type SelectedBand } from "./BandDialog";

const CHART_HEIGHT = 210;
const MAX_LISTED_APPS = 8;
/** 颜色从浅到深对应的最短时长（秒），以及使用的色阶。 */
const HEAT_LEVELS: Array<[number, number]> = [
  [3_600, 6],
  [1_800, 4],
  [600, 3],
  [60, 2],
  [10, 1],
  [0, 0],
];
const REACHED_RATIO = 0.98;

const VOLTAGE: CurveStyle = { formatX: (mhz) => `${(mhz / 1_000).toFixed(2)}G`, unit: "V", digits: 3 };
const TEMPERATURE: CurveStyle = { formatX: (watts) => `${formatNumber(watts, watts % 1 === 0 ? 0 : 1)} W`, unit: "°C", digits: 1 };

/** 整段录制的统计；随时间的变化在“时间轴”里看。 */
export function AnalysisView({ sessionId, baseId, bounds }: { sessionId: string; baseId: string; bounds: VisibleRange }) {
  const palette = PALETTES[useTheme().mode];
  const analysis = useQuery({ queryKey: ["analysis", sessionId], queryFn: () => loadAnalysis(sessionId) });
  const base = useQuery({
    queryKey: ["analysis", baseId],
    queryFn: () => loadAnalysis(baseId),
    enabled: baseId !== "",
  });

  if (analysis.isPending) {
    return <Message title="正在分析…" />;
  }
  if (analysis.isError) {
    return <LoadError error={analysis.error} retry={() => analysis.refetch()} />;
  }
  const data = analysis.data;
  const compared = baseId === "" ? undefined : base.data;
  return (
    <div className="analysis">
      {baseId !== "" && base.isError && <p className="analysis-note danger">读取对比的录制失败</p>}
      {data.cores.length > 0 && <Facts data={data} />}
      <div className="cards">
        {data.cores.length > 0 ? (
          <>
            <Card title="每个核心在哪些频率干过活" note="只算核心忙碌的时间，颜色越深时间越长。点一格看当时在用什么软件">
              <CoreBands sessionId={sessionId} data={data} palette={palette} />
            </Card>
            <Card title="离各项上限有多近" note="这段时间里的最高值">
              <Limits data={data} />
            </Card>
            <Card
              title="跑到这个频率，用了多少电压"
              note="主板电压由所有核心共用，只看 5 GHz 以上比较准"
              legend={compared && <CompareLegend palette={palette} />}
            >
              <Curve
                label="频率和电压的关系"
                points={data.voltage_by_clock}
                base={compared?.voltage_by_clock}
                style={VOLTAGE}
                palette={palette}
              />
            </Card>
            <Card
              title="同样的功耗，温度是多少"
              note="改设置或换散热后，看这条线有没有往下移"
              legend={compared && <CompareLegend palette={palette} />}
            >
              <Curve
                label="功耗和温度的关系"
                points={data.temperature_by_power}
                base={compared?.temperature_by_power}
                style={TEMPERATURE}
                palette={palette}
              />
            </Card>
          </>
        ) : (
          <p className="analysis-note muted">这条录制没有硬件数据，只能看软件占用。</p>
        )}
        <Software sessionId={sessionId} data={data} bounds={bounds} palette={palette} />
      </div>
    </div>
  );
}

function Card({
  title,
  note,
  legend,
  children,
}: {
  title: ReactNode;
  note: string;
  legend?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="card">
      <div className="spread">
        <h2>{title}</h2>
        {legend}
      </div>
      <p className="muted">{note}</p>
      {children}
    </section>
  );
}

function Facts({ data }: { data: RecordingAnalysis }) {
  const facts = [
    { title: "硬件错误", value: `${data.hardware_error_count} 次`, note: "没有错误不代表一定稳定" },
    {
      title: "忙过 1 分钟以上的核心",
      value: `${countTestedCores(data)} / ${data.cores.length}`,
      note: "其余核心的偏移几乎没测到",
    },
    { title: "全核满载", value: formatSeconds(data.all_core_seconds), note: "所有核心一起满载的时间" },
    { title: "数据时长", value: formatSeconds(data.sampled_seconds), note: describeOffsets(data) },
  ];
  return (
    <dl className="facts">
      {facts.map((fact) => (
        <div key={fact.title}>
          <dt className="muted">{fact.title}</dt>
          <dd>
            <strong>{fact.value}</strong>
            <small className="muted">{fact.note}</small>
          </dd>
        </div>
      ))}
    </dl>
  );
}

function CoreBands({ sessionId, data, palette }: { sessionId: string; data: RecordingAnalysis; palette: Palette }) {
  const [selected, setSelected] = useState<SelectedBand | null>(null);
  const bands = describeBands(data.band_edges_mhz);
  const isNewCcd = (core: CoreActivity, index: number) => index > 0 && core.ccd_index !== data.cores[index - 1].ccd_index;
  return (
    <>
      <table className="bands">
        <thead>
          <tr>
            <th>核心</th>
            <th className="number">偏移</th>
            {bands.map((band) => (
              <th key={band}>{band}</th>
            ))}
            <th title="从空闲直接冲到高频的次数。每秒只记录一次，实际会更多">突然加速</th>
          </tr>
        </thead>
        <tbody>
          {data.cores.map((core, index) => (
            <tr key={core.core_index} className={isNewCcd(core, index) ? "new-ccd" : undefined}>
              <td title={core.max_clock_mhz === null ? undefined : `最高 ${formatNumber(core.max_clock_mhz)} MHz`}>
                核心 {core.core_index}
                {core.hardware_error_count > 0 && <b className="danger"> 报错 {core.hardware_error_count} 次</b>}
              </td>
              <td className="number muted">{core.bios_offset ?? "–"}</td>
              {core.band_seconds.map((seconds, band) => (
                <BandCell
                  key={bands[band]}
                  label={`核心 ${core.core_index}，${bands[band]}`}
                  seconds={seconds}
                  palette={palette}
                  onClick={() => setSelected({ core: core.core_index, band, label: bands[band], seconds })}
                />
              ))}
              <td>{core.jump_count} 次</td>
            </tr>
          ))}
        </tbody>
      </table>
      {selected && <BandDialog sessionId={sessionId} selected={selected} onClose={() => setSelected(null)} />}
    </>
  );
}

function BandCell({
  label,
  seconds,
  palette,
  onClick,
}: {
  label: string;
  seconds: number;
  palette: Palette;
  onClick: () => void;
}) {
  if (seconds === 0) {
    return (
      <td>
        <span className="muted">–</span>
      </td>
    );
  }
  const [, step] = HEAT_LEVELS.find(([minimum]) => seconds >= minimum)!;
  const background = palette.ramp[step];
  return (
    <td>
      <button
        type="button"
        aria-label={`${label}，${formatSeconds(seconds)}`}
        style={{ background, color: readableInk(background) }}
        onClick={onClick}
      >
        {formatSeconds(seconds)}
      </button>
    </td>
  );
}

function Limits({ data }: { data: RecordingAnalysis }) {
  const highest = [...new Set(data.cores.map((core) => core.ccd_index))].flatMap((ccd) => {
    const clocks = data.cores.filter((core) => core.ccd_index === ccd).flatMap((core) => core.max_clock_mhz ?? []);
    return clocks.length > 0
      ? [`${ccd === null ? "" : `CCD${ccd} `}${formatNumber(Math.max(...clocks))} MHz`]
      : [];
  });
  return (
    <div className="limits">
      {data.limits.map((item) => (
        <Limit key={item.kind} item={item} />
      ))}
      <p className="muted hint">
        单核最高：{highest.join("，")}
        {data.max_clock_limit_mhz !== null && `；CPU 允许 ${formatNumber(data.max_clock_limit_mhz)} MHz`}
      </p>
    </div>
  );
}

function Limit({ item }: { item: LimitPeak }) {
  const { name, unit } = LIMITS[item.kind];
  const ratio = item.limit === null ? 0 : Math.min(1, item.max / item.limit);
  const isReached = ratio >= REACHED_RATIO;
  return (
    <div>
      <div className="spread">
        <span>{name}</span>
        <span>
          最高 {formatNumber(item.max)}
          {item.limit === null ? ` ${unit} · 没有记录上限` : ` / ${formatNumber(item.limit)} ${unit}`}
          {isReached && <b className="danger"> · 碰到约 {formatSeconds(Math.max(1, item.reached_seconds))}</b>}
        </span>
      </div>
      {item.limit !== null && (
        <div className="meter">
          <i className={isReached ? "reached" : undefined} style={{ width: `${ratio * 100}%` }} />
        </div>
      )}
    </div>
  );
}

function CompareLegend({ palette }: { palette: Palette }) {
  return (
    <div className="legend compare">
      <span>
        <i style={{ background: palette.cpu }} />
        这次
      </span>
      <span>
        <i style={{ background: palette.inkMuted }} />
        对比（虚线）
      </span>
    </div>
  );
}

function Curve({
  label,
  points,
  base = [],
  style,
  palette,
}: {
  label: string;
  points: CurvePoint[];
  base?: CurvePoint[];
  style: CurveStyle;
  palette: Palette;
}) {
  const option = useMemo(() => buildCurveChart(points, base, style, palette), [points, base, style, palette]);
  return points.length < MIN_CURVE_POINTS ? (
    <NotEnough>数据不够，建议录 20 分钟以上。</NotEnough>
  ) : (
    <Chart label={label} option={option} height={CHART_HEIGHT} />
  );
}

const NotEnough = ({ children }: { children: ReactNode }) => (
  <p className="not-enough muted" style={{ height: CHART_HEIGHT }}>
    {children}
  </p>
);

function Software({
  sessionId,
  data,
  bounds,
  palette,
}: {
  sessionId: string;
  data: RecordingAnalysis;
  bounds: VisibleRange;
  palette: Palette;
}) {
  const usage = useQuery({ queryKey: ["app-usage", sessionId], queryFn: () => loadAppUsage(sessionId) });
  const [hidden, toggle] = useHiddenApps();
  const { apps, layers } = useMemo(() => {
    if (!usage.data) {
      return { apps: [], layers: [] };
    }
    const merged = mergeApps(usage.data);
    const slots = new Map<string, number>();
    assignUsageColors(slots, merged, palette.apps.length, usage.data.bucket_ms);
    return { apps: merged, layers: buildLayers(usage.data, merged, slots, palette) };
  }, [usage.data, palette]);
  const option = useMemo(() => {
    const shown = hideApps(apps, layers, hidden);
    return usage.data ? buildUsageChart(usage.data, shown.apps, shown.layers, bounds, palette, true) : null;
  }, [usage.data, apps, layers, hidden, bounds.startMs, bounds.endMs, palette]);
  const switches = useMemo(() => summarizeSwitches(data.foreground_apps), [data]);
  const [chosen, setChosen] = useState<"switches" | "average" | null>(null);
  const tab = chosen ?? (switches.length > 0 ? "switches" : "average");

  return (
    <>
      <Card
        title="CPU 软件占用"
        note="占整颗 CPU 的百分比，点软件名可以隐藏。Ctrl+滚轮放大，左右滑动，双击还原"
        legend={<UsageLegend layers={layers} hidden={hidden} onToggle={toggle} />}
      >
        {usage.isError ? (
          <NotEnough>读取失败</NotEnough>
        ) : !option || apps.length === 0 ? (
          <NotEnough>{usage.isPending ? "正在读取…" : "没有软件数据"}</NotEnough>
        ) : (
          <Chart label="CPU 软件占用" option={option} height={CHART_HEIGHT} />
        )}
      </Card>
      <Card
        title={tab === "switches" ? "切换软件时的变化" : "整段平均占用"}
        note={
          tab === "switches"
            ? "切换前后各 5 秒的最高值相差多少，点一行看每次切换"
            : "一直在后台占着 CPU 的软件会排在前面"
        }
        legend={
          <Segmented
            label="软件统计"
            options={[
              { value: "switches", label: "切换" },
              { value: "average", label: "平均占用" },
            ]}
            value={tab}
            onChange={setChosen}
          />
        }
      >
        {tab === "switches" ? <Switches items={switches} /> : <Averages apps={apps} layers={layers} palette={palette} />}
      </Card>
    </>
  );
}

export function useHiddenApps(): [ReadonlySet<string>, (name: string) => void] {
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());
  const toggle = (name: string) =>
    setHidden((current) => {
      const next = new Set(current);
      if (!next.delete(name)) {
        next.add(name);
      }
      return next;
    });
  return [hidden, toggle];
}

/** 点击名称可以隐藏，方便看清被压扁的其他软件。 */
export function UsageLegend({
  layers,
  hidden,
  onToggle,
}: {
  layers: UsageLayer[];
  hidden: ReadonlySet<string>;
  onToggle: (name: string) => void;
}) {
  return (
    <div className="legend">
      {[...layers.slice(1), ...layers.slice(0, 1)].map((layer) => {
        const isShown = !hidden.has(layer.name);
        return (
          <button
            key={layer.name}
            type="button"
            aria-pressed={isShown}
            title={isShown ? "点击隐藏" : "点击显示"}
            onClick={() => onToggle(layer.name)}
          >
            <i style={{ background: layer.color }} />
            {layer.name}
          </button>
        );
      })}
    </div>
  );
}

function Averages({ apps, layers, palette }: { apps: AppLoad[]; layers: UsageLayer[]; palette: Palette }) {
  const shown = apps.slice(0, MAX_LISTED_APPS);
  const colorOf = (app: string) => layers.find((layer) => layer.name === app)?.color ?? palette.otherApp;
  if (shown.length === 0) {
    return <p className="muted">没有数据</p>;
  }
  return (
    <ol className="ranking">
      {shown.map((app) => (
        <li key={app.app}>
          <span className="spread">
            <span className="ellipsis">{app.app}</span>
            <b>{formatNumber(app.averagePercent, 1)}%</b>
          </span>
          <i
            style={{
              width: `${(app.averagePercent / Math.max(shown[0].averagePercent, 0.1)) * 100}%`,
              background: colorOf(app.app),
            }}
          />
        </li>
      ))}
    </ol>
  );
}

function Switches({ items }: { items: SwitchSummary[] }) {
  const [opened, setOpened] = useState<string | null>(null);
  if (items.length === 0) {
    return <p className="muted">这段时间没有切换过软件。</p>;
  }
  return (
    <div className="switches">
      <table>
        <thead>
          <tr>
            <th>切换到</th>
            <th className="number">用了</th>
            <th className="number">切换</th>
            <th className="number">功耗</th>
            <th className="number">温度</th>
            <th className="number">使用时平均</th>
          </tr>
        </thead>
        <tbody>
          {items.map((item) => (
            <SwitchRows
              key={item.app}
              item={item}
              isOpen={opened === item.app}
              toggle={() => setOpened(opened === item.app ? null : item.app)}
            />
          ))}
        </tbody>
      </table>
      <p className="muted hint">
        灰色表示切换不到 {MIN_SWITCHES} 次，只能参考。切换后升温不一定是它造成的，也可能是后台软件。
      </p>
    </div>
  );
}

function SwitchRows({ item, isOpen, toggle }: { item: SwitchSummary; isOpen: boolean; toggle: () => void }) {
  const className = item.switches.length < MIN_SWITCHES ? "number muted" : "number";
  return (
    <>
      <tr>
        <td>
          <button type="button" className="text" aria-expanded={isOpen} onClick={toggle}>
            {item.app}
          </button>
        </td>
        <td className="number">{formatSeconds(item.foregroundSeconds)}</td>
        <td className="number">{item.switches.length} 次</td>
        <td className={className} title={`频率 ${formatChange(item.clock)} MHz`}>
          {formatChange(item.power)} W
        </td>
        <td className={className}>{formatChange(item.temperature, 1)} °C</td>
        <td className="number muted">
          {formatNumber(item.averagePower)} W · {formatNumber(item.averageTemperature)} °C
        </td>
      </tr>
      {isOpen &&
        item.switches.map((change) => (
          <tr key={change.at_utc} className="detail">
            <td>{formatShortDate(Date.parse(change.at_utc))}</td>
            <td className="number" colSpan={2}>
              {formatChange(change.clock_change_mhz)} MHz
            </td>
            <td className="number">{formatChange(change.power_change_watts)} W</td>
            <td className="number">{formatChange(change.temperature_change_c, 1)} °C</td>
            <td className="muted others">
              {change.other_increases.length === 0
                ? "后台没有明显变化"
                : `同时变忙：${change.other_increases.map((other) => `${formatApp(other.app)} 多用 ${formatNumber(other.increase_percent / 100, 1)} 个核心`).join("，")}`}
            </td>
          </tr>
        ))}
    </>
  );
}
