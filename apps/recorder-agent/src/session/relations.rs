//! 把同一时刻的几项数据对齐后分组比较，例如功耗相同时，忙的核心数不同，温度差多少。

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::session::{
    analysis::align,
    metric_series::{load_metric_series, MetricFilter},
    models::ReviewTimeRange,
    readings::{
        core_load_keys, count_busy_cores, find_first, list_fans, select_cpu_fan, CONTROL_PREFIX, CPU_POWER_KEYS,
        FAN_PREFIX,
    },
    review::{timestamp_ms, CPU_TEMPERATURE_KEYS},
    storage::load_session_activity,
    tuning::BOARD_VCORE_KEY,
    usage_profile::load_stress_seconds,
};

const CLOCK_KEYS: &str = "cpu.core.*.clock";
const POWER_STEP: f64 = 10.0;
const DUTY_STEP: f64 = 10.0;
const CLOCK_STEP: f64 = 200.0;
const GPU_POWER_KEY: &str = "gpu.package.power";
const GPU_POWER_STEP: f64 = 50.0;
/// 温度要几秒才跟上负载，所以按最近几秒的平均情况分组。
const WINDOW: usize = 5;
/// 这几秒里功耗变化太大，说明负载正在切换，不统计。
const MAX_POWER_CHANGE_RATIO: f64 = 0.25;
const MAX_SAMPLE_GAP_MS: i64 = 3_000;
const MIN_SECONDS: usize = 5;
const RELIABLE_SECONDS: usize = 60;
const MAX_GROUPS: usize = 40;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Dimension {
    BusyCores,
    Power,
    FanDuty,
    HighestClock,
    ForegroundApp,
    /// 显卡和 CPU 常常共用机箱里的空气，显卡忙时 CPU 也会变热。
    GpuPower,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Situation {
    #[default]
    Everyday,
    /// 跑分和压力测试期间。
    Tests,
}

/// 各项都是中间值，读不到时为空。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RelationGroup {
    pub group: Vec<String>,
    pub seconds: usize,
    /// 数据不到 1 分钟时，差别可能只是巧合。
    pub is_reliable: bool,
    pub temperature_c: Option<f64>,
    /// 10% 的时间比这个更热。
    pub temperature_p90_c: Option<f64>,
    pub power_watts: Option<f64>,
    pub fan_duty_percent: Option<f64>,
    pub fan_rpm: Option<f64>,
    pub highest_core_clock_mhz: Option<f64>,
    pub board_vcore_volts: Option<f64>,
    pub gpu_power_watts: Option<f64>,
}

#[derive(Default)]
struct Group {
    order: Vec<i64>,
    indexes: Vec<usize>,
}

pub fn compare_related(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
    dimensions: &[Dimension],
    situation: Situation,
) -> anyhow::Result<Vec<RelationGroup>> {
    let keys = ["raw.fan.*", "raw.control.*", CLOCK_KEYS, BOARD_VCORE_KEY, GPU_POWER_KEY]
        .into_iter()
        .chain(CPU_TEMPERATURE_KEYS)
        .chain(CPU_POWER_KEYS)
        .chain(core_load_keys(conn)?)
        .collect::<Vec<_>>();
    let metrics = load_metric_series(conn, session_id, range, &MetricFilter::parse(Some(&keys.join(","))))?;
    let times_ms = metrics.timestamps().iter().map(|value| timestamp_ms(value)).collect::<Vec<_>>();
    let read = |keys: &[&str]| align(&metrics, find_first(&metrics, keys).map_or("", |series| series.key.as_str()));
    let fan = select_cpu_fan(&list_fans(&metrics), None).unwrap_or_default().to_string();
    let temperature = read(&CPU_TEMPERATURE_KEYS);
    let power = read(&CPU_POWER_KEYS);
    let duty = read(&[&format!("{CONTROL_PREFIX}{fan}")]);
    let rpm = read(&[&format!("{FAN_PREFIX}{fan}")]);
    let vcore = read(&[BOARD_VCORE_KEY]);
    let gpu_power = read(&[GPU_POWER_KEY]);
    let busy_cores = count_busy_cores(&metrics)
        .map_or_else(|| vec![None; times_ms.len()], |counts| counts.into_iter().map(|count| Some(count as f64)).collect());
    let mut clock = vec![None::<f64>; times_ms.len()];
    let is_core_clock = |key: &str| key.starts_with("cpu.core.") && key.ends_with(".clock");
    for series in metrics.series().iter().filter(|series| is_core_clock(&series.key)) {
        for (index, value) in &series.points {
            let highest = &mut clock[*index as usize];
            *highest = Some(highest.map_or(*value, |highest| highest.max(*value)));
        }
    }
    let apps = if dimensions.contains(&Dimension::ForegroundApp) {
        foreground_apps(conn, session_id, range, &times_ms)?
    } else {
        Vec::new()
    };

    let window = |index: usize| index + 1 - WINDOW..index + 1;
    let average = |values: &[Option<f64>], index: usize| {
        let sum = values[window(index)].iter().copied().sum::<Option<f64>>()?;
        Some(sum / WINDOW as f64)
    };
    // 每个时刻所在的组；缺少其中任何一项就不参与比较。
    let label = |index: usize| -> Option<Vec<(i64, String)>> {
        dimensions
            .iter()
            .map(|dimension| match dimension {
                Dimension::BusyCores => average(&busy_cores, index).map(|count| describe_busy(count.round() as usize)),
                Dimension::Power => average(&power, index).map(|value| bucket(value, POWER_STEP, "W")),
                Dimension::FanDuty => average(&duty, index).map(|value| bucket(value, DUTY_STEP, "%")),
                Dimension::HighestClock => average(&clock, index).map(|value| bucket(value, CLOCK_STEP, "MHz")),
                Dimension::GpuPower => {
                    average(&gpu_power, index).map(|value| bucket(value, GPU_POWER_STEP, "W GPU"))
                }
                Dimension::ForegroundApp => {
                    let is_same = apps[window(index)].iter().all(|app| *app == apps[index]);
                    apps[index].clone().filter(|_| is_same).map(|app| (0, app))
                }
            })
            .collect()
    };
    let stress_seconds = load_stress_seconds(conn, session_id, range)?;
    let mut groups = BTreeMap::<Vec<String>, Group>::new();
    for index in WINDOW - 1..times_ms.len() {
        let moments = &times_ms[window(index)];
        let is_continuous = moments.windows(2).all(|pair| pair[1] - pair[0] <= MAX_SAMPLE_GAP_MS);
        let is_right_situation = moments
            .iter()
            .all(|ms| stress_seconds.contains(&(ms / 1_000)) == (situation == Situation::Tests));
        if !is_continuous || !is_right_situation || is_changing(&power[window(index)]) {
            continue;
        }
        if let Some(labels) = label(index) {
            let group = groups.entry(labels.iter().map(|(_, name)| name.clone()).collect()).or_default();
            group.order = labels.iter().map(|(order, _)| *order).collect();
            group.indexes.push(index);
        }
    }
    let mut groups = groups.into_iter().filter(|(_, group)| group.indexes.len() >= MIN_SECONDS).collect::<Vec<_>>();
    groups.sort_by_key(|(_, group)| std::cmp::Reverse(group.indexes.len()));
    groups.truncate(MAX_GROUPS);
    groups.sort_by(|left, right| left.1.order.cmp(&right.1.order));
    Ok(groups
        .into_iter()
        .map(|(names, Group { indexes, .. })| {
            let at = |values: &[Option<f64>], ratio: f64| {
                let mut values = indexes.iter().filter_map(|index| values[*index]).collect::<Vec<_>>();
                values.sort_by(f64::total_cmp);
                let last = values.len().checked_sub(1)?;
                Some(values[(last as f64 * ratio).round() as usize])
            };
            RelationGroup {
                group: names,
                seconds: indexes.len(),
                is_reliable: indexes.len() >= RELIABLE_SECONDS,
                temperature_c: at(&temperature, 0.5),
                temperature_p90_c: at(&temperature, 0.9),
                power_watts: at(&power, 0.5),
                fan_duty_percent: at(&duty, 0.5),
                fan_rpm: at(&rpm, 0.5),
                highest_core_clock_mhz: at(&clock, 0.5),
                board_vcore_volts: at(&vcore, 0.5),
                gpu_power_watts: at(&gpu_power, 0.5),
            }
        })
        .collect())
}

fn is_changing(power: &[Option<f64>]) -> bool {
    let highest = power.iter().flatten().copied().fold(0.0, f64::max);
    let lowest = power.iter().flatten().copied().fold(f64::INFINITY, f64::min);
    highest - lowest > highest * MAX_POWER_CHANGE_RATIO
}

/// 返回排序用的数值和显示的名称。
fn bucket(value: f64, step: f64, unit: &str) -> (i64, String) {
    let start = (value / step).floor() * step;
    (start as i64, format!("{start}-{} {unit}", start + step))
}

fn describe_busy(count: usize) -> (i64, String) {
    let (order, name) = match count {
        0..=2 => (count, format!("{count} busy cores")),
        3..=5 => (3, "3-5 busy cores".to_string()),
        _ => (6, "6+ busy cores".to_string()),
    };
    (order as i64, name)
}

fn foreground_apps(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
    times_ms: &[i64],
) -> anyhow::Result<Vec<Option<String>>> {
    let mut apps = vec![None; times_ms.len()];
    let activities = load_session_activity(conn, session_id, range)?.map(|(_, activities)| activities);
    for activity in activities.unwrap_or_default() {
        let start = times_ms.partition_point(|ms| *ms < timestamp_ms(&activity.start_at_utc));
        let end = times_ms.partition_point(|ms| *ms < timestamp_ms(&activity.end_at_utc)).max(start);
        apps[start..end].fill(Some(activity.app));
    }
    Ok(apps)
}
