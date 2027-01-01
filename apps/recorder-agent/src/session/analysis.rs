use std::collections::BTreeMap;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::hardware::{topology::CoreType, whea::HardwareError};
use crate::session::{
    gpu_errors::{describe_gpu_errors, GpuError},
    metric_series::{load_metric_series, MetricFilter, MetricSeriesSet},
    models::{ForegroundActivity, PersistedProcessSample, ReviewTimeRange},
    readings::CPU_POWER_KEYS,
    review::{timestamp_ms, CPU_TEMPERATURE_KEYS},
    storage::{load_process_samples, load_session_activity},
    tuning::{parse_core_key, LimitKind, BOARD_VCORE_KEY, CLOCK_LIMIT_KEY, LIMIT_KEYS, LIMIT_REACHED_RATIO},
    tuning_storage::{load_cpu_cores, load_hardware_errors, load_tuning_profile},
};

const BUSY_PERCENT: f64 = 50.0;
const LOADED_PERCENT: f64 = 80.0;
const IDLE_PERCENT: f64 = 30.0;
/// 离该核心最高频率这么近，算作冲到了高频。
const BOOST_MARGIN_MHZ: f64 = 100.0;
const BAND_WIDTH_MHZ: f64 = 200.0;
const BAND_EDGE_COUNT: usize = 5;
/// 两次采样间隔更长时，不能当作连续的变化。
const MAX_SAMPLE_GAP_MS: i64 = 3_000;
/// 负载很高时偶尔会漏读几秒，这段时间按漏读前的状态计算；更长就当作没有数据。
const MAX_MISSED_MS: i64 = 10_000;
/// 同时忙的核心不多时，共用的主板电压才接近这个频率需要的电压。
const MAX_BUSY_CORES_FOR_VOLTAGE: usize = 2;
const CLOCK_STEP_MHZ: f64 = 100.0;
const POWER_STEP_WATTS: f64 = 5.0;
const MIN_CURVE_SAMPLES: usize = 10;
const SWITCH_WINDOW_MS: i64 = 5_000;
const MIN_SWITCH_SAMPLES: usize = 3;
const MIN_USAGE_INCREASE_PERCENT: f64 = 10.0;
const MAX_OTHER_INCREASES: usize = 3;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CoreActivity {
    pub core_index: u32,
    pub ccd_index: Option<u32>,
    pub core_type: Option<CoreType>,
    pub bios_offset: Option<i32>,
    pub hardware_error_count: usize,
    pub busy_seconds: f64,
    /// 忙碌时在每个频率段停留的秒数，比 `band_edges_mhz` 多一段。
    pub band_seconds: Vec<f64>,
    pub max_clock_mhz: Option<f64>,
    /// 从空闲直接冲到高频的次数；每秒只采样一次，实际会更多。
    pub jump_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LimitPeak {
    pub kind: LimitKind,
    pub max: f64,
    /// 旧录制没有记录上限。
    pub limit: Option<f64>,
    pub reached_seconds: f64,
}

/// 某个区间内的中间值，以及 10% 到 90% 的范围。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CurvePoint {
    pub x: f64,
    pub sample_count: usize,
    pub low: f64,
    pub median: f64,
    pub high: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageIncrease {
    pub app: String,
    pub increase_percent: f64,
}

/// 切换后 5 秒内的最高值，减去切换前 5 秒内的最高值。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppSwitch {
    pub at_utc: String,
    pub from_app: String,
    pub power_change_watts: Option<f64>,
    pub temperature_change_c: Option<f64>,
    pub clock_change_mhz: Option<f64>,
    /// 同一时间占用明显变高的其他软件。
    pub other_increases: Vec<UsageIncrease>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ForegroundApp {
    pub app: String,
    pub foreground_seconds: f64,
    pub average_power_watts: Option<f64>,
    pub average_temperature_c: Option<f64>,
    pub switches: Vec<AppSwitch>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecordingAnalysis {
    pub sampled_seconds: f64,
    /// 不含显卡驱动报错。
    pub hardware_error_count: usize,
    pub gpu_errors: Vec<GpuError>,
    /// 全部核心同时满载的秒数。
    pub all_core_seconds: f64,
    pub max_clock_limit_mhz: Option<f64>,
    pub band_edges_mhz: Vec<f64>,
    pub cores: Vec<CoreActivity>,
    pub limits: Vec<LimitPeak>,
    pub voltage_by_clock: Vec<CurvePoint>,
    pub temperature_by_power: Vec<CurvePoint>,
    /// 按前台时长从长到短。
    pub foreground_apps: Vec<ForegroundApp>,
}

pub fn load_recording_analysis(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<Option<RecordingAnalysis>> {
    let Some((bounds, activities)) = load_session_activity(conn, session_id, range)? else {
        return Ok(None);
    };
    let keys = LIMIT_KEYS
        .iter()
        .flat_map(|(_, value_key, limit_key)| [*value_key, *limit_key])
        .chain(CPU_TEMPERATURE_KEYS)
        .chain(CPU_POWER_KEYS)
        .chain([BOARD_VCORE_KEY, CLOCK_LIMIT_KEY, "cpu.core.*.clock", "cpu.core.*.c0_residency"])
        .collect::<Vec<_>>()
        .join(",");
    let metrics = load_metric_series(conn, session_id, range, &MetricFilter::parse(Some(&keys)))?;
    let samples = Samples::new(&metrics);

    let mut foreground_apps = summarize_foreground_apps(&samples, &activities);
    for (app, switch) in foreground_apps
        .iter_mut()
        .flat_map(|item| item.switches.iter_mut().map(|switch| (item.app.as_str(), switch)))
    {
        let at_ms = timestamp_ms(&switch.at_utc);
        let processes = load_process_samples(
            conn,
            session_id,
            Some(&utc_text(at_ms - SWITCH_WINDOW_MS)),
            Some(&utc_text(at_ms + SWITCH_WINDOW_MS)),
        )?;
        switch.other_increases = find_other_increases(app, at_ms, &processes);
    }

    let (gpu_errors, errors) = load_hardware_errors(conn, session_id)?
        .into_iter()
        .filter(|error| {
            let at_ms = timestamp_ms(&error.timestamp_utc);
            at_ms >= timestamp_ms(&bounds.start_at_utc) && at_ms <= timestamp_ms(&bounds.end_at_utc)
        })
        .partition::<Vec<_>, _>(HardwareError::is_gpu);
    let topology = load_cpu_cores(conn, session_id)?
        .into_iter()
        .map(|core| (core.core_index, core))
        .collect::<BTreeMap<_, _>>();
    let offsets = load_tuning_profile(conn, session_id)?.core_offsets;
    let band_edges_mhz = samples.band_edges();
    let mut cores = samples.summarize_cores(&band_edges_mhz);
    for core in &mut cores {
        if let Some(known) = topology.get(&core.core_index) {
            core.ccd_index = known.ccd_index;
            core.core_type = known.core_type;
        }
        core.bios_offset = offsets.get(&core.core_index).copied();
        core.hardware_error_count =
            errors.iter().filter(|error| error.core_index == Some(core.core_index)).count();
    }

    Ok(Some(RecordingAnalysis {
        sampled_seconds: total(samples.seconds.iter().copied()),
        hardware_error_count: errors.len(),
        gpu_errors: describe_gpu_errors(conn, session_id, &gpu_errors)?,
        all_core_seconds: samples.all_core_seconds(),
        max_clock_limit_mhz: metrics.find(CLOCK_LIMIT_KEY).and_then(|series| Some(series.points.last()?.1)),
        band_edges_mhz,
        cores,
        limits: samples.summarize_limits(&metrics),
        voltage_by_clock: samples.voltage_by_clock(&metrics),
        temperature_by_power: build_curve(
            samples.power.iter().zip(&samples.temperature).filter_map(|(x, y)| Some(((*x)?, (*y)?))),
            POWER_STEP_WATTS,
        ),
        foreground_apps,
    }))
}

pub(super) struct CoreSamples {
    clock: Vec<Option<f64>>,
    active_percent: Vec<Option<f64>>,
}

impl CoreSamples {
    /// 忙碌时所在的频率段；空闲或没有频率时为空。
    pub(super) fn busy_band(&self, index: usize, band_edges: &[f64]) -> Option<usize> {
        let clock = self.clock[index].filter(|_| self.is_active(index, BUSY_PERCENT))?;
        Some(band_edges.iter().filter(|edge| clock >= **edge).count())
    }

    fn is_active(&self, index: usize, percent: f64) -> bool {
        self.active_percent[index].is_some_and(|value| value >= percent)
    }
}

/// 按采样时刻对齐的数值，同一下标是同一时刻。
pub(super) struct Samples {
    pub(super) times_ms: Vec<i64>,
    /// 每次采样代表的时长。
    pub(super) seconds: Vec<f64>,
    pub(super) cores: BTreeMap<u32, CoreSamples>,
    power: Vec<Option<f64>>,
    temperature: Vec<Option<f64>>,
    /// 当时最忙的核心的频率。
    busiest_clock: Vec<Option<f64>>,
}

impl Samples {
    pub(super) fn new(metrics: &MetricSeriesSet) -> Self {
        let times_ms = metrics.timestamps().iter().map(|value| timestamp_ms(value)).collect::<Vec<_>>();
        let seconds = (0..times_ms.len())
            .map(|index| match times_ms.get(index + 1) {
                Some(next) if next - times_ms[index] <= MAX_MISSED_MS => (next - times_ms[index]) as f64 / 1_000.0,
                _ => 1.0,
            })
            .collect();
        let core_indexes = metrics
            .series()
            .iter()
            .filter_map(|series| parse_core_key(&series.key))
            .map(|(core_index, _)| core_index);
        let cores = core_indexes
            .map(|core_index| {
                let read = |metric: &str| align(metrics, &format!("cpu.core.{core_index}.{metric}"));
                (core_index, CoreSamples { clock: read("clock"), active_percent: read("c0_residency") })
            })
            .collect::<BTreeMap<_, _>>();
        let busiest_clock = (0..times_ms.len())
            .map(|index| {
                cores
                    .values()
                    .filter_map(|core| Some((core.active_percent[index]?, core.clock[index]?)))
                    .max_by(|left, right| left.0.total_cmp(&right.0))
                    .map(|(_, clock)| clock)
            })
            .collect();
        let align_first = |keys: &[&str]| {
            align(metrics, keys.iter().find(|key| metrics.find(key).is_some()).unwrap_or(&keys[0]))
        };
        Self {
            power: align_first(&CPU_POWER_KEYS),
            temperature: align_first(&CPU_TEMPERATURE_KEYS),
            times_ms,
            seconds,
            cores,
            busiest_clock,
        }
    }

    /// 频率段的分界：从最高频率往下，每 200 MHz 一段。
    pub(super) fn band_edges(&self) -> Vec<f64> {
        let Some(highest) = maximum(self.cores.values().flat_map(|core| core.clock.iter().flatten().copied())) else {
            return Vec::new();
        };
        let top = (highest / BAND_WIDTH_MHZ).floor() * BAND_WIDTH_MHZ;
        (0..BAND_EDGE_COUNT).rev().map(|step| top - step as f64 * BAND_WIDTH_MHZ).collect()
    }

    fn summarize_cores(&self, band_edges: &[f64]) -> Vec<CoreActivity> {
        self.cores
            .iter()
            .filter(|(_, core)| core.active_percent.iter().any(Option::is_some))
            .map(|(core_index, core)| {
                let max_clock_mhz = maximum(core.clock.iter().flatten().copied());
                let mut activity = CoreActivity {
                    core_index: *core_index,
                    ccd_index: None,
                    core_type: None,
                    bios_offset: None,
                    hardware_error_count: 0,
                    busy_seconds: 0.0,
                    band_seconds: vec![0.0; band_edges.len() + 1],
                    max_clock_mhz,
                    jump_count: 0,
                };
                for index in 0..self.times_ms.len() {
                    if !core.is_active(index, BUSY_PERCENT) {
                        continue;
                    }
                    activity.busy_seconds += self.seconds[index];
                    let (Some(clock), Some(band)) = (core.clock[index], core.busy_band(index, band_edges)) else {
                        continue;
                    };
                    activity.band_seconds[band] += self.seconds[index];
                    let was_idle = index > 0
                        && self.times_ms[index] - self.times_ms[index - 1] <= MAX_SAMPLE_GAP_MS
                        && core.active_percent[index - 1].is_some_and(|percent| percent < IDLE_PERCENT);
                    if was_idle && max_clock_mhz.is_some_and(|highest| clock >= highest - BOOST_MARGIN_MHZ) {
                        activity.jump_count += 1;
                    }
                }
                activity
            })
            .collect()
    }

    fn all_core_seconds(&self) -> f64 {
        if self.cores.is_empty() {
            return 0.0;
        }
        total(
            (0..self.times_ms.len())
                .filter(|index| self.cores.values().all(|core| core.is_active(*index, LOADED_PERCENT)))
                .map(|index| self.seconds[index]),
        )
    }

    fn summarize_limits(&self, metrics: &MetricSeriesSet) -> Vec<LimitPeak> {
        LIMIT_KEYS
            .into_iter()
            .filter_map(|(kind, value_key, limit_key)| {
                let values = align(metrics, value_key);
                let limits = align(metrics, limit_key);
                Some(LimitPeak {
                    kind,
                    max: maximum(values.iter().flatten().copied())?,
                    limit: limits.iter().rev().flatten().next().copied(),
                    reached_seconds: total(
                        values
                            .iter()
                            .zip(&limits)
                            .zip(&self.seconds)
                            .filter(|((value, limit), _)| {
                                value.zip(**limit).is_some_and(|(value, limit)| value >= limit * LIMIT_REACHED_RATIO)
                            })
                            .map(|(_, seconds)| *seconds),
                    ),
                })
            })
            .collect()
    }

    fn voltage_by_clock(&self, metrics: &MetricSeriesSet) -> Vec<CurvePoint> {
        let voltage = align(metrics, BOARD_VCORE_KEY);
        let points = (0..self.times_ms.len()).filter_map(|index| {
            let busy = self.cores.values().filter(|core| core.is_active(index, BUSY_PERCENT)).collect::<Vec<_>>();
            if busy.len() > MAX_BUSY_CORES_FOR_VOLTAGE {
                return None;
            }
            Some((maximum(busy.iter().filter_map(|core| core.clock[index]))?, voltage[index]?))
        });
        build_curve(points, CLOCK_STEP_MHZ)
    }

    fn indexes(&self, start_ms: i64, end_ms: i64) -> std::ops::Range<usize> {
        let start = self.times_ms.partition_point(|ms| *ms < start_ms);
        start..self.times_ms.partition_point(|ms| *ms < end_ms).max(start)
    }

    /// 前后都有足够的采样才比较。
    fn peak_change(&self, values: &[Option<f64>], at_ms: i64) -> Option<f64> {
        let peak = |range: std::ops::Range<usize>| {
            let values = values[range].iter().flatten().copied().collect::<Vec<_>>();
            (values.len() >= MIN_SWITCH_SAMPLES).then(|| maximum(values.into_iter()))?
        };
        Some(peak(self.indexes(at_ms, at_ms + SWITCH_WINDOW_MS))? - peak(self.indexes(at_ms - SWITCH_WINDOW_MS, at_ms))?)
    }
}

fn summarize_foreground_apps(samples: &Samples, activities: &[ForegroundActivity]) -> Vec<ForegroundApp> {
    let mut apps = BTreeMap::<&str, (ForegroundApp, Vec<f64>, Vec<f64>)>::new();
    let mut previous: Option<&str> = None;
    for activity in activities {
        let (start_ms, end_ms) = (timestamp_ms(&activity.start_at_utc), timestamp_ms(&activity.end_at_utc));
        let (item, power, temperature) = apps.entry(&activity.app).or_insert_with(|| {
            let item = ForegroundApp {
                app: activity.app.clone(),
                foreground_seconds: 0.0,
                average_power_watts: None,
                average_temperature_c: None,
                switches: Vec::new(),
            };
            (item, Vec::new(), Vec::new())
        });
        item.foreground_seconds += (end_ms - start_ms) as f64 / 1_000.0;
        let range = samples.indexes(start_ms, end_ms);
        power.extend(samples.power[range.clone()].iter().flatten());
        temperature.extend(samples.temperature[range].iter().flatten());
        // 只换了标题不算切换软件。
        if let Some(from_app) = previous.filter(|app| *app != activity.app) {
            item.switches.push(AppSwitch {
                at_utc: activity.start_at_utc.clone(),
                from_app: from_app.to_string(),
                power_change_watts: samples.peak_change(&samples.power, start_ms),
                temperature_change_c: samples.peak_change(&samples.temperature, start_ms),
                clock_change_mhz: samples.peak_change(&samples.busiest_clock, start_ms),
                other_increases: Vec::new(),
            });
        }
        previous = Some(&activity.app);
    }

    let mut apps = apps
        .into_values()
        .map(|(item, power, temperature)| ForegroundApp {
            average_power_watts: average(&power),
            average_temperature_c: average(&temperature),
            ..item
        })
        .collect::<Vec<_>>();
    apps.sort_by(|left, right| right.foreground_seconds.total_cmp(&left.foreground_seconds));
    apps
}

fn find_other_increases(app: &str, at_ms: i64, processes: &[PersistedProcessSample]) -> Vec<UsageIncrease> {
    let mut times = [Vec::new(), Vec::new()];
    let mut totals = BTreeMap::<&str, [f64; 2]>::new();
    for sample in processes {
        let side = usize::from(timestamp_ms(&sample.timestamp_utc) >= at_ms);
        if times[side].last() != Some(&&sample.timestamp_utc) {
            times[side].push(&sample.timestamp_utc);
        }
        if sample.process_name != app {
            let name = sample.app_group_label.as_deref().unwrap_or(&sample.process_name);
            totals.entry(name).or_default()[side] += sample.cpu_percent;
        }
    }
    if times.iter().any(Vec::is_empty) {
        return Vec::new();
    }
    let mut increases = totals
        .into_iter()
        .map(|(app, [before, after])| UsageIncrease {
            app: app.to_string(),
            increase_percent: after / times[1].len() as f64 - before / times[0].len() as f64,
        })
        .filter(|increase| increase.increase_percent >= MIN_USAGE_INCREASE_PERCENT)
        .collect::<Vec<_>>();
    increases.sort_by(|left, right| right.increase_percent.total_cmp(&left.increase_percent));
    increases.truncate(MAX_OTHER_INCREASES);
    increases
}

pub(super) fn align(metrics: &MetricSeriesSet, key: &str) -> Vec<Option<f64>> {
    let mut values = vec![None; metrics.timestamps().len()];
    if let Some(series) = metrics.find(key) {
        for (index, value) in &series.points {
            values[*index as usize] = Some(*value);
        }
    }
    values
}

fn build_curve(points: impl Iterator<Item = (f64, f64)>, step: f64) -> Vec<CurvePoint> {
    let mut buckets = BTreeMap::<i64, Vec<f64>>::new();
    for (x, y) in points {
        buckets.entry((x / step).floor() as i64).or_default().push(y);
    }
    buckets
        .into_iter()
        .filter(|(_, values)| values.len() >= MIN_CURVE_SAMPLES)
        .map(|(bucket, mut values)| {
            values.sort_by(f64::total_cmp);
            let at = |ratio: f64| values[((values.len() - 1) as f64 * ratio).round() as usize];
            CurvePoint {
                x: (bucket as f64 + 0.5) * step,
                sample_count: values.len(),
                low: at(0.1),
                median: at(0.5),
                high: at(0.9),
            }
        })
        .collect()
}

fn average(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

/// 空的 `sum` 会得到 -0，这里从 0 开始累加。
fn total(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(0.0, |sum, value| sum + value)
}

fn maximum(values: impl Iterator<Item = f64>) -> Option<f64> {
    values.reduce(f64::max)
}

pub(super) fn utc_text(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default().to_rfc3339()
}
