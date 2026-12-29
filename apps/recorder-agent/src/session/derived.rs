//! 几项数据合在一起才能看出来的信息；只算数值，怎么解读写在给 AI 的资料里。

use std::collections::{BTreeMap, HashMap};

use rusqlite::Connection;
use serde::Serialize;

use crate::session::{
    analysis::align,
    metric_series::{load_metric_series, MetricFilter, MetricSeriesSet},
    models::ReviewTimeRange,
    readings::{core_load_keys, count_busy_cores, find_first, CPU_POWER_KEYS},
    review::{timestamp_ms, CPU_TEMPERATURE_KEYS},
    tuning::parse_core_key,
};

/// 核心几乎全程在干活时，两种频率才能互相比较。
const FULL_ACTIVITY_PERCENT: f64 = 97.0;
const MIN_SECONDS: usize = 20;
const MAX_SAMPLE_GAP_MS: i64 = 3_000;
/// 用负载开始前这么多秒作为基准。
const BASELINE_SECONDS: usize = 10;
/// 功耗爬升需要几秒。
const RAMP_SECONDS: usize = 5;
const SUSTAINED_SECONDS: usize = 60;
const MAX_FOLLOW_SECONDS: usize = 600;
const MIN_POWER_RISE_WATTS: f64 = 15.0;
const MIN_POWER_RISE_RATIO: f64 = 0.3;
const MAX_LOAD_STEPS: usize = 8;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CoreClockCheck {
    pub core_index: u32,
    pub seconds: usize,
    /// 实际在干活的频率除以标称频率。
    pub effective_to_clock_ratio: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PowerSplit {
    pub busy_cores: &'static str,
    pub seconds: usize,
    pub total_watts: f64,
    pub cores_watts: f64,
    /// 内存控制器、缓存、互连等核心以外的部分。
    pub outside_cores_watts: f64,
}

/// 持续负载开始后温度怎样上升。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LoadStep {
    pub at_utc: String,
    pub busy_cores: usize,
    pub power_before_watts: f64,
    pub power_after_watts: f64,
    pub temperature_before_c: f64,
    /// 负载上来后几秒内的温度。
    pub temperature_after_seconds_c: f64,
    pub temperature_after_one_minute_c: f64,
    pub temperature_at_end_c: f64,
    pub followed_seconds: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DerivedSignals {
    pub core_clock_check: Vec<CoreClockCheck>,
    pub power_split: Vec<PowerSplit>,
    pub load_steps: Vec<LoadStep>,
}

pub fn load_derived_signals(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<DerivedSignals> {
    let keys = ["cpu.core.*.clock", "cpu.core.*.effective_clock", "cpu.core.*.c0_residency", "cpu.core.*.power"]
        .into_iter()
        .chain(CPU_TEMPERATURE_KEYS)
        .chain(CPU_POWER_KEYS)
        .chain(core_load_keys(conn)?)
        .collect::<Vec<_>>();
    let metrics = load_metric_series(conn, session_id, range, &MetricFilter::parse(Some(&keys.join(","))))?;
    let read = |keys: &[&str]| align(&metrics, find_first(&metrics, keys).map_or("", |series| series.key.as_str()));
    let (temperature, power) = (read(&CPU_TEMPERATURE_KEYS), read(&CPU_POWER_KEYS));
    let busy = count_busy_cores(&metrics);
    Ok(DerivedSignals {
        core_clock_check: check_core_clocks(&metrics),
        power_split: busy.as_ref().map(|busy| split_power(&metrics, &power, busy)).unwrap_or_default(),
        load_steps: find_load_steps(metrics.timestamps(), &temperature, &power, busy.as_deref().unwrap_or_default()),
    })
}

fn check_core_clocks(metrics: &MetricSeriesSet) -> Vec<CoreClockCheck> {
    let cores = metrics
        .series()
        .iter()
        .filter_map(|series| parse_core_key(&series.key))
        .filter(|(_, metric)| *metric == "effective_clock")
        .map(|(core, _)| core)
        .collect::<std::collections::BTreeSet<_>>();
    cores
        .into_iter()
        .filter_map(|core_index| {
            let read = |metric: &str| {
                metrics
                    .find(&format!("cpu.core.{core_index}.{metric}"))
                    .map(|series| series.points.iter().copied().collect::<HashMap<_, _>>())
            };
            let (clock, activity) = (read("clock")?, read("c0_residency")?);
            let mut ratios = metrics
                .find(&format!("cpu.core.{core_index}.effective_clock"))?
                .points
                .iter()
                .filter(|(index, _)| activity.get(index).is_some_and(|percent| *percent >= FULL_ACTIVITY_PERCENT))
                .filter_map(|(index, effective)| clock.get(index).filter(|clock| **clock > 0.0).map(|clock| effective / clock))
                .collect::<Vec<_>>();
            (ratios.len() >= MIN_SECONDS).then(|| CoreClockCheck {
                core_index,
                seconds: ratios.len(),
                effective_to_clock_ratio: median(&mut ratios),
            })
        })
        .collect()
}

fn split_power(metrics: &MetricSeriesSet, power: &[Option<f64>], busy: &[usize]) -> Vec<PowerSplit> {
    let mut cores_power = vec![None::<f64>; power.len()];
    for series in metrics.series() {
        if parse_core_key(&series.key).is_some_and(|(_, metric)| metric == "power") {
            for (index, watts) in &series.points {
                *cores_power[*index as usize].get_or_insert(0.0) += watts;
            }
        }
    }
    let mut groups = BTreeMap::<u8, (Vec<f64>, Vec<f64>)>::new();
    for index in 0..power.len() {
        if let (Some(total), Some(cores)) = (power[index], cores_power[index]) {
            let group = groups.entry(match busy[index] { 0 => 0, 1..=2 => 1, 3..=5 => 2, _ => 3 }).or_default();
            group.0.push(total);
            group.1.push(cores);
        }
    }
    groups
        .into_iter()
        .filter(|(_, (totals, _))| totals.len() >= MIN_SECONDS)
        .map(|(group, (mut totals, mut cores))| {
            let (seconds, total_watts, cores_watts) = (totals.len(), median(&mut totals), median(&mut cores));
            PowerSplit {
                busy_cores: ["none", "1-2", "3-5", "6+"][group as usize],
                seconds,
                total_watts,
                cores_watts,
                outside_cores_watts: total_watts - cores_watts,
            }
        })
        .collect()
}

fn find_load_steps(
    timestamps: &[String],
    temperature: &[Option<f64>],
    power: &[Option<f64>],
    busy: &[usize],
) -> Vec<LoadStep> {
    let times_ms = timestamps.iter().map(|value| timestamp_ms(value)).collect::<Vec<_>>();
    let middle = |values: &[Option<f64>], range: std::ops::Range<usize>| {
        let mut values = values.get(range)?.iter().flatten().copied().collect::<Vec<_>>();
        (!values.is_empty()).then(|| median(&mut values))
    };
    let mut steps = Vec::new();
    let mut index = BASELINE_SECONDS;
    while index + SUSTAINED_SECONDS < times_ms.len() {
        let step = (|| {
            let before = index - BASELINE_SECONDS..index;
            let power_before = middle(power, before.clone())?;
            let power_after = middle(power, index + RAMP_SECONDS..index + SUSTAINED_SECONDS)?;
            let rise = power_after - power_before;
            if rise < MIN_POWER_RISE_WATTS.max(power_before * MIN_POWER_RISE_RATIO) {
                return None;
            }
            // 从功耗基本到位的那一刻算起，之前必须一直是低负载。
            let is_high = |at: usize| power[at].is_some_and(|watts| watts >= power_before + rise * 0.8);
            if !is_high(index) || before.clone().filter(|at| is_high(*at)).count() > 1 {
                return None;
            }
            // 中途断开或负载停下就结束；跑分两轮之间的短暂停顿不算。
            let mut end = index;
            let mut last_high = index;
            while end + 1 < times_ms.len()
                && end - index < MAX_FOLLOW_SECONDS
                && times_ms[end + 1] - times_ms[end] <= MAX_SAMPLE_GAP_MS
                && end - last_high <= RAMP_SECONDS
            {
                end += 1;
                if is_high(end) {
                    last_high = end;
                }
            }
            if last_high - index < SUSTAINED_SECONDS {
                return None;
            }
            let mut busy_after = busy.get(index..last_high).unwrap_or_default().to_vec();
            busy_after.sort_unstable();
            let step = LoadStep {
                at_utc: timestamps[index].clone(),
                busy_cores: busy_after.get(busy_after.len() / 2).copied().unwrap_or_default(),
                power_before_watts: power_before,
                power_after_watts: power_after,
                temperature_before_c: middle(temperature, before)?,
                temperature_after_seconds_c: middle(temperature, index + 1..index + 4)?,
                temperature_after_one_minute_c: middle(temperature, index + SUSTAINED_SECONDS - 5..index + SUSTAINED_SECONDS)?,
                temperature_at_end_c: middle(temperature, last_high - 5..last_high)?,
                followed_seconds: last_high - index,
            };
            Some((step, last_high))
        })();
        index = match step {
            Some((step, last_high)) => {
                steps.push(step);
                last_high + BASELINE_SECONDS
            }
            None => index + 1,
        };
    }
    steps.sort_by(|left, right| right.followed_seconds.cmp(&left.followed_seconds));
    steps.truncate(MAX_LOAD_STEPS);
    steps
}

/// 调用方保证不为空。
fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}
