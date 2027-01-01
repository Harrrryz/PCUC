import { useQuery } from "@tanstack/react-query";
import { useMemo, useState, type ReactNode } from "react";

import {
  countTestedCores,
  describeBands,
  describeOffsets,
  MIN_SWITCHES,
  showsOffsets,
  summarizeSwitches,
  type SwitchSummary,
} from "../analysis";
import {
  loadAnalysis,
  loadAppUsage,
  useCpuName,
  type CoreActivity,
  type CurvePoint,
  type LimitPeak,
  type RecordingAnalysis,
} from "../api";
import { Chart, type VisibleRange } from "../charts/Chart";
import { buildCurveChart, MIN_CURVE_POINTS, TEMPERATURE_CURVE, VOLTAGE_CURVE, type CurveStyle } from "../charts/curve";
import { heatStep, PALETTES, readableInk, type Palette } from "../charts/palette";
import {
  assignUsageColors,
  buildLayers,
  buildUsageChart,
  hideApps,
  mergeApps,
  type AppLoad,
  type UsageLayer,
} from "../charts/usage";
import { LoadError, Message, Segmented } from "../components";
import { formatApp, formatChange, formatCoreGroup, formatNumber, formatSeconds, formatShortDate } from "../format";
import { useTheme } from "../theme";
import { describeExtraCores, LIMITS } from "../tuning";
import { GPU_ERRORS_HINT, GPU_ERRORS_TITLE, GpuErrorList } from "./GpuErrors";
import { BandDialog, type SelectedBand } from "./BandDialog";
import { CLAUSE_SEPARATOR, plural, tr } from "../language";

const CHART_HEIGHT = 210;
const MAX_LISTED_APPS = 8;
const REACHED_RATIO = 0.98;

/** 整段录制的统计；随时间的变化在“时间轴”里看。 */
export function AnalysisView({
  sessionId,
  baseId,
  bounds,
}: {
  sessionId: string;
  baseId: string;
  bounds: VisibleRange;
}) {
  const palette = PALETTES[useTheme().mode];
  const analysis = useQuery({ queryKey: ["analysis", sessionId], queryFn: () => loadAnalysis(sessionId) });
  const base = useQuery({
    queryKey: ["analysis", baseId],
    queryFn: () => loadAnalysis(baseId),
    enabled: baseId !== "",
  });

  if (analysis.isPending) {
    return <Message title={tr("Analyzing…", "正在分析…")} />;
  }
  if (analysis.isError) {
    return <LoadError error={analysis.error} retry={() => analysis.refetch()} />;
  }
  const data = analysis.data;
  const compared = baseId === "" ? undefined : base.data;
  return (
    <div className="analysis">
      {baseId !== "" && base.isError && (
        <p className="analysis-note danger">{tr("Couldn't load the recording to compare", "读取对比的录制失败")}</p>
      )}
      {data.cores.length > 0 && <Facts data={data} />}
      <div className="cards">
        {data.gpu_errors.length > 0 && (
          <section className="card wide">
            <h2 title={GPU_ERRORS_HINT}>{GPU_ERRORS_TITLE}</h2>
            <GpuErrorList errors={data.gpu_errors} />
          </section>
        )}
        {data.cores.length > 0 ? (
          <>
            <Card title={tr("Clock distribution by core", "核心频率分布")}>
              <CoreBands sessionId={sessionId} data={data} palette={palette} />
            </Card>
            <Card title={tr("Power, current and temperature limits", "功耗、电流、温度上限")}>
              <Limits data={data} />
            </Card>
            <Card
              title={tr("Clock–voltage curve", "频率–电压曲线")}
              legend={compared && <CompareLegend palette={palette} />}
            >
              <Curve
                label={tr("How voltage changes with clock", "频率和电压的关系")}
                points={data.voltage_by_clock}
                base={compared?.voltage_by_clock}
                style={VOLTAGE_CURVE}
                palette={palette}
              />
            </Card>
            <Card
              title={tr("Power–temperature curve", "功耗–温度曲线")}
              legend={compared && <CompareLegend palette={palette} />}
            >
              <Curve
                label={tr("How temperature changes with power", "功耗和温度的关系")}
                points={data.temperature_by_power}
                base={compared?.temperature_by_power}
                style={TEMPERATURE_CURVE}
                palette={palette}
              />
            </Card>
          </>
        ) : (
          <p className="analysis-note muted">
            {tr("This recording has no hardware data, only app usage.", "这条录制没有硬件数据，只能看软件占用。")}
          </p>
        )}
        <Software sessionId={sessionId} data={data} bounds={bounds} palette={palette} />
      </div>
    </div>
  );
}

function Card({ title, legend, children }: { title: ReactNode; legend?: ReactNode; children: ReactNode }) {
  return (
    <section className="card">
      <div className="spread">
        <h2>{title}</h2>
        {legend}
      </div>
      {children}
    </section>
  );
}

function Facts({ data }: { data: RecordingAnalysis }) {
  const hasOffsets = showsOffsets(useCpuName(), data.cores);
  const facts: Array<{ title: string; value: string; note?: string }> = [
    {
      title: tr("Hardware errors", "硬件错误"),
      value: tr(String(data.hardware_error_count), `${data.hardware_error_count} 次`),
    },
    { title: tr("Cores used", "活跃过的核心"), value: `${countTestedCores(data)} / ${data.cores.length}` },
    { title: tr("All cores loaded", "全核满载"), value: formatSeconds(data.all_core_seconds) },
    {
      title: tr("Data length", "数据时长"),
      value: formatSeconds(data.sampled_seconds),
      note: hasOffsets ? describeOffsets(data) : undefined,
    },
  ];
  return (
    <dl className="facts">
      {facts.map((fact) => (
        <div key={fact.title}>
          <dt className="muted">{fact.title}</dt>
          <dd>
            <strong>{fact.value}</strong>
            {fact.note && <small className="muted">{fact.note}</small>}
          </dd>
        </div>
      ))}
    </dl>
  );
}

function CoreBands({ sessionId, data, palette }: { sessionId: string; data: RecordingAnalysis; palette: Palette }) {
  const [selected, setSelected] = useState<SelectedBand | null>(null);
  const hasOffsets = showsOffsets(useCpuName(), data.cores);
  const bands = describeBands(data.band_edges_mhz);
  const isNewGroup = (core: CoreActivity, index: number) =>
    index > 0 && formatCoreGroup(core) !== formatCoreGroup(data.cores[index - 1]);
  return (
    <>
      <table className="bands">
        <thead>
          <tr>
            <th>{tr("Core", "核心")}</th>
            {hasOffsets && <th className="number">{tr("CO", "CO 降压")}</th>}
            {bands.map((band) => (
              <th key={band}>{band}</th>
            ))}
            <th
              title={tr(
                "How often the core jumped straight from idle to a high clock. Sampled once a second, so the real number is higher.",
                "从空闲直接冲到高频的次数。每秒只记录一次，实际会更多",
              )}
            >
              {tr("Boosts", "升频次数")}
            </th>
          </tr>
        </thead>
        <tbody>
          {data.cores.map((core, index) => (
            <tr key={core.core_index} className={isNewGroup(core, index) ? "new-ccd" : undefined}>
              <td
                title={
                  core.max_clock_mhz === null
                    ? undefined
                    : `${tr("Highest", "最高")} ${formatNumber(core.max_clock_mhz)} MHz`
                }
              >
                {tr("Core", "核心")} {core.core_index}
                {core.core_type && <small className="muted"> {formatCoreGroup(core)}</small>}
                {core.hardware_error_count > 0 && (
                  <b className="danger">
                    {" "}
                    {tr(plural(core.hardware_error_count, "error"), `报错 ${core.hardware_error_count} 次`)}
                  </b>
                )}
              </td>
              {hasOffsets && <td className="number muted">{core.bios_offset ?? "–"}</td>}
              {core.band_seconds.map((seconds, band) => (
                <BandCell
                  key={bands[band]}
                  label={`${tr("Core", "核心")} ${core.core_index}${CLAUSE_SEPARATOR}${bands[band]}`}
                  seconds={seconds}
                  palette={palette}
                  onClick={() => setSelected({ core: core.core_index, band, label: bands[band], seconds })}
                />
              ))}
              <td>{tr(String(core.jump_count), `${core.jump_count} 次`)}</td>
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
  const background = palette.ramp[heatStep(seconds)];
  return (
    <td>
      <button
        type="button"
        aria-label={`${label}${CLAUSE_SEPARATOR}${formatSeconds(seconds)}`}
        style={{ background, color: readableInk(background) }}
        onClick={onClick}
      >
        {formatSeconds(seconds)}
      </button>
    </td>
  );
}

function Limits({ data }: { data: RecordingAnalysis }) {
  const highest = [...new Set(data.cores.map(formatCoreGroup))].flatMap((group) => {
    const clocks = data.cores
      .filter((core) => formatCoreGroup(core) === group)
      .flatMap((core) => core.max_clock_mhz ?? []);
    return clocks.length > 0 ? [`${group && `${group} `}${formatNumber(Math.max(...clocks))} MHz`] : [];
  });
  return (
    <div className="limits">
      {data.limits.map((item) => (
        <Limit key={item.kind} item={item} />
      ))}
      <p className="muted hint">
        {tr("Highest clock", "最高频率")} {highest.join(CLAUSE_SEPARATOR)}
        {data.max_clock_limit_mhz !== null &&
          tr(
            ` (limit ${formatNumber(data.max_clock_limit_mhz)} MHz)`,
            `（上限 ${formatNumber(data.max_clock_limit_mhz)} MHz）`,
          )}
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
          {tr("Highest", "最高")} {formatNumber(item.max)}
          {item.limit === null
            ? ` ${unit} · ${tr("limit not recorded", "没有记录上限")}`
            : ` / ${formatNumber(item.limit)} ${unit}`}
          {isReached && (
            <b className="danger">
              {" "}
              · {tr("at limit for about", "碰到约")} {formatSeconds(Math.max(1, item.reached_seconds))}
            </b>
          )}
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
        {tr("This one", "这次")}
      </span>
      <span>
        <i style={{ background: palette.inkMuted }} />
        {tr("Compared (dashed)", "对比（虚线）")}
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
    <NotEnough>{tr("Not enough data. Record for 20 minutes or more.", "数据不够，建议录 20 分钟以上。")}</NotEnough>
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
        title={tr("CPU usage by app", "CPU 软件占用")}
        legend={<UsageLegend layers={layers} hidden={hidden} onToggle={toggle} />}
      >
        {usage.isError ? (
          <NotEnough>{tr("Couldn't load", "读取失败")}</NotEnough>
        ) : !option || apps.length === 0 ? (
          <NotEnough>{usage.isPending ? tr("Loading…", "正在读取…") : tr("No app data", "没有软件数据")}</NotEnough>
        ) : (
          <Chart label={tr("CPU usage by app", "CPU 软件占用")} option={option} height={CHART_HEIGHT} />
        )}
      </Card>
      <Card
        title={tab === "switches" ? tr("Effect of switching apps", "软件切换影响") : tr("Average usage", "平均占用")}
        legend={
          <Segmented
            label={tr("App statistics", "软件统计")}
            options={[
              { value: "switches", label: tr("Switching", "切换") },
              { value: "average", label: tr("Average usage", "平均占用") },
            ]}
            value={tab}
            onChange={setChosen}
          />
        }
      >
        {tab === "switches" ? (
          <Switches items={switches} />
        ) : (
          <Averages apps={apps} layers={layers} palette={palette} />
        )}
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
            title={isShown ? tr("Click to hide", "点击隐藏") : tr("Click to show", "点击显示")}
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
    return <p className="muted">{tr("No data", "没有数据")}</p>;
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
    return <p className="muted">{tr("No app switches during this time.", "这段时间没有切换过软件。")}</p>;
  }
  return (
    <div className="switches">
      <table>
        <thead>
          <tr>
            <th>{tr("App", "软件")}</th>
            <th className="number">{tr("Time used", "使用时长")}</th>
            <th className="number">{tr("Switches", "切换")}</th>
            <th
              className="number"
              title={tr(
                "Difference between the highest values in the 5 seconds before and after the switch",
                "切换前后各 5 秒的最高值之差",
              )}
            >
              {tr("Power change", "功耗变化")}
            </th>
            <th
              className="number"
              title={tr(
                "Difference between the highest values in the 5 seconds before and after the switch",
                "切换前后各 5 秒的最高值之差",
              )}
            >
              {tr("Temp change", "温度变化")}
            </th>
            <th className="number">{tr("Average", "平均")}</th>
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
        <td className="number">{tr(String(item.switches.length), `${item.switches.length} 次`)}</td>
        <td className={className} title={`${tr("Clock", "频率")} ${formatChange(item.clock)} MHz`}>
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
                ? tr("No clear change in the background", "后台没有明显变化")
                : tr("Also got busier: ", "同时变忙：") +
                  change.other_increases
                    .map((other) => `${formatApp(other.app)} ${describeExtraCores(other.increase_percent)}`)
                    .join(CLAUSE_SEPARATOR)}
            </td>
          </tr>
        ))}
    </>
  );
}
