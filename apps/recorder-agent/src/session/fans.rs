use std::collections::BTreeMap;

use rusqlite::Connection;
use serde::Serialize;

use crate::session::{
    metric_series::{load_metric_series, MetricFilter, MetricSeriesSet},
    models::ReviewTimeRange,
    readings::{find_first, CONTROL_PREFIX, CPU_POWER_KEYS, FAN_PREFIX},
    review::{timestamp_ms, CPU_TEMPERATURE_KEYS, GPU_TEMPERATURE_KEY},
};

const GPU_POWER_KEY: &str = "gpu.package.power";
const TEMPERATURE_STEP: f64 = 5.0;
const DUTY_STEP: f64 = 5.0;
/// 样本太少的分组没有代表性。
const MIN_SAMPLES: usize = 5;
/// 达到最高功耗的这个比例，算作重负载。
const HEAVY_POWER_RATIO: f64 = 0.9;
/// 重负载刚开始时温度还在上升，过了这么久才统计。
const SETTLE_MS: i64 = 60_000;
/// 跑分每轮之间会停顿一下，温度变化不大，不算负载结束。
const MAX_PAUSE_MS: i64 = 10_000;
const MAX_SAMPLE_GAP_MS: i64 = 3_000;

/// 某一组时刻的中间值。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FanGroup {
    pub seconds: usize,
    pub temperature_c: f64,
    pub duty_percent: Option<f64>,
    pub rpm: f64,
    pub power_watts: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FanBehavior {
    pub name: String,
    /// 对照的是哪个温度和功耗：`cpu` 或 `gpu`。
    pub compared_with: &'static str,
    /// 温度每 5°C 一组，反映现在的风扇曲线。
    pub by_temperature: Vec<FanGroup>,
    /// 重负载稳定后，按风扇百分比分组，反映加转速能降多少温度。
    pub at_steady_heavy_load: Vec<FanGroup>,
    /// 平均每分钟转速百分比一共变化了多少，越大说明忽快忽慢越明显。
    pub duty_change_per_minute: Option<f64>,
}

/// 只包含能读到转速的风扇；没有接或不报告转速的接口一直是 0。
pub fn load_fan_behavior(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<Vec<FanBehavior>> {
    let keys = ["raw.fan.*", "raw.control.*", GPU_TEMPERATURE_KEY, GPU_POWER_KEY]
        .into_iter()
        .chain(CPU_TEMPERATURE_KEYS)
        .chain(CPU_POWER_KEYS)
        .collect::<Vec<_>>()
        .join(",");
    let metrics = load_metric_series(conn, session_id, range, &MetricFilter::parse(Some(&keys)))?;
    let times_ms = metrics.timestamps().iter().map(|value| timestamp_ms(value)).collect::<Vec<_>>();
    Ok(metrics
        .series()
        .iter()
        .filter(|series| series.points.iter().any(|(_, rpm)| *rpm > 0.0))
        .filter_map(|series| describe_fan(&metrics, &times_ms, series.key.strip_prefix(FAN_PREFIX)?))
        .collect())
}

struct Moment {
    at_ms: i64,
    temperature: f64,
    duty: Option<f64>,
    rpm: f64,
    power: Option<f64>,
}

fn describe_fan(metrics: &MetricSeriesSet, times_ms: &[i64], name: &str) -> Option<FanBehavior> {
    let is_gpu = name.contains("gpu");
    let read = |keys: &[&str]| {
        find_first(metrics, keys)
            .map(|series| series.points.iter().copied().collect::<BTreeMap<u32, f64>>())
            .unwrap_or_default()
    };
    let temperature = if is_gpu { read(&[GPU_TEMPERATURE_KEY]) } else { read(&CPU_TEMPERATURE_KEYS) };
    if temperature.is_empty() {
        return None;
    }
    let duty = read(&[&format!("{CONTROL_PREFIX}{name}")]);
    let power = if is_gpu { read(&[GPU_POWER_KEY]) } else { read(&CPU_POWER_KEYS) };
    let moments = read(&[&format!("{FAN_PREFIX}{name}")])
        .into_iter()
        .filter_map(|(index, rpm)| {
            Some(Moment {
                at_ms: times_ms[index as usize],
                temperature: *temperature.get(&index)?,
                duty: duty.get(&index).copied(),
                rpm,
                power: power.get(&index).copied(),
            })
        })
        .collect::<Vec<_>>();

    Some(FanBehavior {
        name: name.to_string(),
        compared_with: if is_gpu { "gpu" } else { "cpu" },
        by_temperature: group(moments.iter(), TEMPERATURE_STEP, |moment| Some(moment.temperature)),
        at_steady_heavy_load: group(steady_heavy_load(&moments).into_iter(), DUTY_STEP, |moment| moment.duty),
        duty_change_per_minute: duty_change_per_minute(&moments),
    })
}

fn steady_heavy_load(moments: &[Moment]) -> Vec<&Moment> {
    let Some(highest) = moments.iter().filter_map(|moment| moment.power).reduce(f64::max) else {
        return Vec::new();
    };
    let mut steady = Vec::new();
    // 这段重负载的开始时间，以及最近一次重负载的时间。
    let mut load: Option<(i64, i64)> = None;
    let heavy = moments.iter().filter(|moment| moment.power.is_some_and(|power| power >= highest * HEAVY_POWER_RATIO));
    for moment in heavy {
        let start = match load {
            Some((start, last)) if moment.at_ms - last <= MAX_PAUSE_MS => start,
            _ => moment.at_ms,
        };
        load = Some((start, moment.at_ms));
        if moment.at_ms - start >= SETTLE_MS {
            steady.push(moment);
        }
    }
    steady
}

fn group<'a>(
    moments: impl Iterator<Item = &'a Moment>,
    step: f64,
    read: impl Fn(&Moment) -> Option<f64>,
) -> Vec<FanGroup> {
    let mut groups = BTreeMap::<i64, Vec<&Moment>>::new();
    for moment in moments {
        if let Some(value) = read(moment) {
            groups.entry((value / step).round() as i64).or_default().push(moment);
        }
    }
    groups
        .into_values()
        .filter(|moments| moments.len() >= MIN_SAMPLES)
        .filter_map(|moments| {
            Some(FanGroup {
                seconds: moments.len(),
                temperature_c: median(moments.iter().map(|moment| moment.temperature))?,
                duty_percent: median(moments.iter().filter_map(|moment| moment.duty)),
                rpm: median(moments.iter().map(|moment| moment.rpm))?,
                power_watts: median(moments.iter().filter_map(|moment| moment.power)),
            })
        })
        .collect()
}

fn duty_change_per_minute(moments: &[Moment]) -> Option<f64> {
    let (mut change, mut elapsed_ms) = (0.0, 0);
    for pair in moments.windows(2) {
        let gap = pair[1].at_ms - pair[0].at_ms;
        if let (Some(before), Some(after)) = (pair[0].duty, pair[1].duty) {
            if gap <= MAX_SAMPLE_GAP_MS {
                change += (after - before).abs();
                elapsed_ms += gap;
            }
        }
    }
    (elapsed_ms >= 60_000).then(|| round(change / (elapsed_ms as f64 / 60_000.0)))
}

fn median(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut values = values.collect::<Vec<_>>();
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().map(round)
}

fn round(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}
