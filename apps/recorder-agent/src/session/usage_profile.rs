//! 平时怎么用电脑，以及换一条风扇曲线会怎样。都不计入跑分和压力测试的时间。

use std::collections::HashSet;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::support::language::tr;
use crate::tr_format;
use crate::session::{
    metric_series::{load_metric_series, MetricFilter, MetricSeriesSet},
    models::ReviewTimeRange,
    readings::{
        core_load_keys, count_busy_cores, find_first, list_fans, select_cpu_fan, CONTROL_PREFIX, CPU_POWER_KEYS,
        FAN_PREFIX,
    },
    review::{timestamp_ms, CPU_TEMPERATURE_KEYS},
};

/// 按同时忙的核心数分：单核跑满时功耗不高，温度却可能和全核满载一样，不能按功耗分。
const LOADS: [(&str, usize); 4] = [("idle", 0), ("1-2 cores", 1), ("3-5 cores", 3), ("6+ cores", 6)];
/// 名称里带这些字的程序在跑时，不是平时的使用情况。
pub const STRESS_PROGRAMS: [&str; 5] = ["cinebench", "prime95", "y-cruncher", "occt", "linpack"];
const STRESS_CPU_PERCENT: f64 = 50.0;
/// 测试程序启动和结束前后也算测试。
const STRESS_MARGIN_SECONDS: i64 = 3;
const MAX_SAMPLE_GAP_MS: i64 = 3_000;
/// 3 秒内升高 5°C 以上算一次突然升温。
const SPIKE_WINDOW_MS: i64 = 3_000;
const SPIKE_RISE: f64 = 5.0;
/// 降到只比开始时高这么多，这次升温就结束了。
const SPIKE_END_RISE: f64 = 2.0;
const MAX_SPIKE_MS: i64 = 60_000;
/// 5 秒内风扇升高 10 个百分点以上，人能明显听出来。
const SURGE_WINDOW_MS: i64 = 5_000;
const SURGE_RISE: f64 = 10.0;
const RPM_BIN: f64 = 2.0;
const CURVE_BIN: f64 = 2.0;
const MIN_BIN_SAMPLES: usize = 10;
const MIN_SECONDS: usize = 300;

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Spread {
    pub p10: f64,
    pub median: f64,
    pub p90: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LoadBand {
    /// 同时忙的核心数，见 `LOADS`。
    pub load: &'static str,
    pub share_percent: f64,
    pub power_watts: Option<Spread>,
    pub temperature_c: Spread,
    pub fan_duty_percent: Option<Spread>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Spikes {
    pub per_hour: f64,
    pub median_start_c: f64,
    pub median_peak_c: f64,
    pub p90_peak_c: f64,
    /// 从开始升温到基本降回来的秒数。
    pub median_seconds: f64,
}

/// 风扇有多吵、多不稳定。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FanNoise {
    pub duty_percent: Spread,
    pub duty_change_per_minute: f64,
    /// 每小时突然加速的次数。
    pub surges_per_hour: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UsageProfile {
    /// 去掉测试后，实际统计了多少小时。
    pub hours: f64,
    pub excluded_test_hours: f64,
    pub load_bands: Vec<LoadBand>,
    /// 跑分和压力测试期间，用来看单核和全核跑满时的情况。
    pub during_tests: Vec<LoadBand>,
    pub temperature_spikes: Option<Spikes>,
    /// 统计的是哪个风扇；分不清时为空，由用户从 `available_fans` 里选。
    pub fan_name: Option<String>,
    pub available_fans: Vec<String>,
    pub fan: Option<FanNoise>,
    /// 读不到核心负载时，所有时间都会算成一组。
    pub can_read_core_load: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct CurvePoint {
    pub temperature_c: f64,
    pub duty_percent: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FanCurve {
    #[serde(default)]
    pub fan_name: Option<String>,
    pub points: Vec<CurvePoint>,
    /// 风扇跟上升温和降温的快慢。
    pub step_up_seconds: f64,
    pub step_down_seconds: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BandDuty {
    pub load: &'static str,
    pub median_temperature_c: f64,
    pub actual_median_duty: f64,
    pub simulated_median_duty: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CurvePointRpm {
    pub temperature_c: f64,
    pub duty_percent: f64,
    /// 按实际记录过的转速推算，没记录过这个百分比时为空。
    pub estimated_rpm: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FanSimulation {
    pub fan_name: String,
    pub hours: f64,
    pub actual: FanNoise,
    pub simulated: FanNoise,
    pub by_load: Vec<BandDuty>,
    /// 跑分和压力测试期间，单核和全核跑满时各是多少。
    pub during_tests: Vec<BandDuty>,
    pub curve: Vec<CurvePointRpm>,
    /// 现在的风扇在各个温度下实际转多快。
    pub current_curve: Vec<CurvePoint>,
    /// 平时八成的时间在这个温度范围里。
    pub usual_temperature_c: [f64; 2],
    pub notes: Vec<String>,
}

struct Moment {
    at_ms: i64,
    temperature: f64,
    power: Option<f64>,
    busy_cores: usize,
    duty: Option<f64>,
}

struct Usage {
    moments: Vec<Moment>,
    test_moments: Vec<Moment>,
    can_read_core_load: bool,
    fan_name: Option<String>,
    available_fans: Vec<String>,
    /// 每个百分比对应的转速；包含跑分的时间，这样高转速也有数据。
    measured_rpm: Vec<(f64, f64)>,
}

impl Usage {
    fn hours(&self) -> f64 {
        self.moments.len() as f64 / 3_600.0
    }
}

impl Moment {
    fn load(&self) -> &'static str {
        LOADS.iter().rev().find(|(_, least)| self.busy_cores >= *least).map_or(LOADS[0].0, |(name, _)| *name)
    }
}

fn load_bands(moments: &[Moment]) -> Vec<LoadBand> {
    LOADS
        .into_iter()
        .filter_map(|(load, _)| {
            let of_load = moments.iter().filter(|moment| moment.load() == load).collect::<Vec<_>>();
            Some(LoadBand {
                load,
                share_percent: of_load.len() as f64 / moments.len() as f64 * 100.0,
                power_watts: spread(of_load.iter().filter_map(|moment| moment.power)),
                temperature_c: spread(of_load.iter().map(|moment| moment.temperature))?,
                fan_duty_percent: spread(of_load.iter().filter_map(|moment| moment.duty)),
            })
        })
        .collect()
}

/// 数据不到 5 分钟时返回 `None`。
pub fn load_usage_profile(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<Option<UsageProfile>> {
    let Some(usage) = load_usage(conn, session_id, range, None)? else {
        return Ok(None);
    };
    Ok(Some(UsageProfile {
        hours: usage.hours(),
        excluded_test_hours: usage.test_moments.len() as f64 / 3_600.0,
        load_bands: load_bands(&usage.moments),
        during_tests: load_bands(&usage.test_moments),
        temperature_spikes: find_spikes(&usage),
        fan: fan_noise(&usage.moments, usage.moments.iter().map(|moment| moment.duty)),
        fan_name: usage.fan_name,
        available_fans: usage.available_fans,
        can_read_core_load: usage.can_read_core_load,
    }))
}

/// 用记录下来的温度，推算换成这条曲线后风扇会怎么转。内层错误说明曲线哪里不对。
pub fn simulate_fan_curve(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
    curve: &FanCurve,
) -> anyhow::Result<Result<FanSimulation, String>> {
    if let Err(message) = curve.validate() {
        return Ok(Err(message.to_string()));
    }
    let Some(usage) = load_usage(conn, session_id, range, curve.fan_name.as_deref())? else {
        return Ok(Err(tr("Less than 5 minutes of data, can't simulate", "数据不到 5 分钟，没法模拟").to_string()));
    };
    let Some(fan_name) = usage.fan_name.clone() else {
        return Ok(Err(match usage.available_fans.as_slice() {
            [] => tr("This PC's fan speeds can't be read, can't simulate", "这台电脑读不到风扇转速，没法模拟").to_string(),
            fans => tr_format!("Can't tell which one is the CPU fan. Ask the user, then set fan_name to one of: {}", "分不清哪个是 CPU 风扇，请问用户后填写 fan_name，可选：{}", fans.join("、")),
        }));
    };
    let simulated = curve.follow(&usage.moments);
    let (Some(actual), Some(simulation)) = (
        fan_noise(&usage.moments, usage.moments.iter().map(|moment| moment.duty)),
        fan_noise(&usage.moments, simulated.iter().copied().map(Some)),
    ) else {
        return Ok(Err(tr_format!("{fan_name} reports only RPM, not a percentage, can't simulate", "{fan_name} 只有转速，没有百分比，没法模拟")));
    };
    let by_load = compare_duty(&usage.moments, &simulated);
    let during_tests = compare_duty(&usage.test_moments, &curve.follow(&usage.test_moments));

    let points = curve
        .points
        .iter()
        .map(|point| CurvePointRpm {
            temperature_c: point.temperature_c,
            duty_percent: point.duty_percent,
            estimated_rpm: interpolate(&usage.measured_rpm, point.duty_percent),
        })
        .collect::<Vec<_>>();
    let mut notes = vec![
        "这是按原来的温度推算的，没有计入转速变化对温度的影响：转速比原来低，温度会比记录的高，风扇也会比模拟的再快一些。".to_string(),
        "step_up_seconds 和 step_down_seconds 按平滑跟随计算，和各家主板的算法不完全一样，只适合比较不同曲线。".to_string(),
    ];
    if by_load.iter().chain(&during_tests).any(|band| band.simulated_median_duty < band.actual_median_duty - 3.0) {
        notes.push("有的负载下转速比现在低，温度会升多少没有数据，不能给出具体度数，必须改完实测。".to_string());
    }
    if points.iter().any(|point| point.estimated_rpm.is_none()) {
        notes.push("有的百分比从来没记录过，没有对应的转速。".to_string());
    }
    Ok(Ok(FanSimulation {
        fan_name,
        hours: usage.hours(),
        actual,
        simulated: simulation,
        by_load,
        during_tests,
        curve: points,
        current_curve: measure_current_curve(&usage),
        usual_temperature_c: spread(usage.moments.iter().map(|moment| moment.temperature))
            .map_or([0.0, 0.0], |temperature| [temperature.p10, temperature.p90]),
        notes,
    }))
}

/// 包含跑分的时间，这样高温时也有数据；用中间值去掉风扇还没跟上的瞬间。
fn measure_current_curve(usage: &Usage) -> Vec<CurvePoint> {
    let mut bins = std::collections::BTreeMap::<i64, Vec<f64>>::new();
    for moment in usage.moments.iter().chain(&usage.test_moments) {
        if let Some(duty) = moment.duty {
            bins.entry((moment.temperature / CURVE_BIN).round() as i64).or_default().push(duty);
        }
    }
    bins.into_iter()
        .filter(|(_, duties)| duties.len() >= MIN_BIN_SAMPLES)
        .filter_map(|(bin, duties)| {
            Some(CurvePoint { temperature_c: bin as f64 * CURVE_BIN, duty_percent: spread(duties.into_iter())?.median })
        })
        .collect()
}

fn compare_duty(moments: &[Moment], simulated: &[f64]) -> Vec<BandDuty> {
    LOADS
        .into_iter()
        .filter_map(|(load, _)| {
            let of_load = || moments.iter().zip(simulated).filter(|(moment, _)| moment.load() == load);
            Some(BandDuty {
                load,
                median_temperature_c: spread(of_load().map(|(moment, _)| moment.temperature))?.median,
                actual_median_duty: spread(of_load().filter_map(|(moment, _)| moment.duty))?.median,
                simulated_median_duty: spread(of_load().map(|(_, duty)| *duty))?.median,
            })
        })
        .collect()
}

impl FanCurve {
    fn validate(&self) -> Result<(), &'static str> {
        let is_rising = self
            .points
            .windows(2)
            .all(|pair| pair[0].temperature_c < pair[1].temperature_c && pair[0].duty_percent <= pair[1].duty_percent);
        if self.points.len() < 2 || !is_rising {
            return Err(tr("At least two points are needed, with temperatures rising and speeds never falling", "至少要两个点，温度要从低到高，转速不能随温度升高而降低"));
        }
        if self.points.iter().any(|point| !(0.0..=100.0).contains(&point.duty_percent)) {
            return Err(tr("Fan percentages must be between 0 and 100", "转速百分比要在 0 到 100 之间"));
        }
        if ![self.step_up_seconds, self.step_down_seconds].iter().all(|seconds| (0.0..=60.0).contains(seconds)) {
            return Err(tr("Step-up and step-down times must be between 0 and 60 seconds", "升速和降速时间要在 0 到 60 秒之间"));
        }
        Ok(())
    }

    fn duty_at(&self, temperature: f64) -> f64 {
        let points = self.points.iter().map(|point| (point.temperature_c, point.duty_percent)).collect::<Vec<_>>();
        let (first, last) = (points[0], points[points.len() - 1]);
        interpolate(&points, temperature.clamp(first.0, last.0)).unwrap_or(last.1)
    }

    fn follow(&self, moments: &[Moment]) -> Vec<f64> {
        let mut previous: Option<(i64, f64)> = None;
        moments
            .iter()
            .map(|moment| {
                let target = self.duty_at(moment.temperature);
                let duty = match previous {
                    Some((at_ms, duty)) if moment.at_ms - at_ms <= MAX_SAMPLE_GAP_MS => {
                        let seconds = if target > duty { self.step_up_seconds } else { self.step_down_seconds };
                        let elapsed = (moment.at_ms - at_ms) as f64 / 1_000.0;
                        if seconds == 0.0 { target } else { duty + (target - duty) * (1.0 - (-elapsed / seconds).exp()) }
                    }
                    _ => target,
                };
                previous = Some((moment.at_ms, duty));
                duty
            })
            .collect()
    }
}

fn load_usage(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
    fan_name: Option<&str>,
) -> anyhow::Result<Option<Usage>> {
    let keys = ["raw.fan.*", "raw.control.*"]
        .into_iter()
        .chain(CPU_TEMPERATURE_KEYS)
        .chain(CPU_POWER_KEYS)
        .chain(core_load_keys(conn)?)
        .collect::<Vec<_>>();
    let metrics = load_metric_series(conn, session_id, range, &MetricFilter::parse(Some(&keys.join(","))))?;
    let read = |keys: &[&str]| {
        let mut values = vec![None; metrics.timestamps().len()];
        for (index, value) in find_first(&metrics, keys).map(|series| series.points.as_slice()).unwrap_or_default() {
            values[*index as usize] = Some(*value);
        }
        values
    };
    let fans = list_fans(&metrics);
    let fan_name = select_cpu_fan(&fans, fan_name);
    let duty_key = format!("{CONTROL_PREFIX}{}", fan_name.unwrap_or_default());
    let rpm_key = format!("{FAN_PREFIX}{}", fan_name.unwrap_or_default());
    let (temperature, power, duty) = (read(&CPU_TEMPERATURE_KEYS), read(&CPU_POWER_KEYS), read(&[&duty_key]));
    let busy_cores = count_busy_cores(&metrics);
    let stress_seconds = load_stress_seconds(conn, session_id, range)?;
    let (mut moments, mut test_moments) = (Vec::new(), Vec::new());
    for (index, timestamp) in metrics.timestamps().iter().enumerate() {
        let Some(temperature) = temperature[index] else {
            continue;
        };
        let at_ms = timestamp_ms(timestamp);
        let moment = Moment {
            at_ms,
            temperature,
            power: power[index],
            busy_cores: busy_cores.as_ref().map_or(0, |counts| counts[index]),
            duty: duty[index],
        };
        if stress_seconds.contains(&(at_ms / 1_000)) {
            // 换核心或两轮之间的停顿不算跑满。
            if moment.busy_cores > 0 || busy_cores.is_none() {
                test_moments.push(moment);
            }
        } else {
            moments.push(moment);
        }
    }
    Ok((moments.len() >= MIN_SECONDS).then(|| Usage {
        moments,
        test_moments,
        can_read_core_load: busy_cores.is_some(),
        fan_name: fan_name.map(str::to_string),
        available_fans: fans.into_iter().map(str::to_string).collect(),
        measured_rpm: measure_rpm(&metrics, &duty_key, &rpm_key),
    }))
}

/// 正在跑分或压力测试的时刻，以秒为单位。
pub(super) fn load_stress_seconds(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<HashSet<i64>> {
    let is_stress = STRESS_PROGRAMS.map(|name| format!("lower(process_name) LIKE '%{name}%'")).join(" OR ");
    let mut statement = conn.prepare(&format!(
        "SELECT DISTINCT substr(b.timestamp_utc, 1, 19)
         FROM sample_batches AS b
         CROSS JOIN process_values AS v ON v.batch_id = b.id
           AND v.process_id IN (SELECT id FROM processes WHERE {is_stress})
         WHERE b.session_id = ?1 AND b.timestamp_utc >= ?2 AND b.timestamp_utc <= ?3 AND v.cpu_percent >= ?4"
    ))?;
    let seconds = statement
        .query_map(
            params![
                session_id,
                range.start_at_utc.as_deref().unwrap_or(""),
                range.end_at_utc.as_deref().unwrap_or("9999-12-31T23:59:59Z"),
                STRESS_CPU_PERCENT,
            ],
            |row| row.get::<_, String>(0),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(seconds
        .iter()
        .map(|second| timestamp_ms(&format!("{second}+00:00")) / 1_000)
        .flat_map(|second| second - STRESS_MARGIN_SECONDS..=second + STRESS_MARGIN_SECONDS)
        .collect())
}

fn measure_rpm(metrics: &MetricSeriesSet, duty_key: &str, rpm_key: &str) -> Vec<(f64, f64)> {
    let (Some(duty), Some(rpm)) = (metrics.find(duty_key), metrics.find(rpm_key)) else {
        return Vec::new();
    };
    let rpm = rpm.points.iter().copied().collect::<std::collections::HashMap<_, _>>();
    let mut bins = std::collections::BTreeMap::<i64, Vec<f64>>::new();
    for (index, duty) in &duty.points {
        if let Some(rpm) = rpm.get(index).filter(|rpm| **rpm > 0.0) {
            bins.entry((duty / RPM_BIN).round() as i64).or_default().push(*rpm);
        }
    }
    bins.into_iter()
        .filter(|(_, values)| values.len() >= MIN_BIN_SAMPLES)
        .filter_map(|(bin, values)| Some((bin as f64 * RPM_BIN, spread(values.into_iter())?.median)))
        .collect()
}

fn find_spikes(usage: &Usage) -> Option<Spikes> {
    let moments = &usage.moments;
    let mut found = Vec::<(f64, f64, f64)>::new();
    let mut index = 0;
    while index < moments.len() {
        let current = &moments[index];
        let start = moments[..index]
            .iter()
            .rev()
            .take_while(|earlier| current.at_ms - earlier.at_ms <= SPIKE_WINDOW_MS)
            .min_by(|left, right| left.temperature.total_cmp(&right.temperature));
        let Some(start) = start.filter(|start| current.temperature - start.temperature >= SPIKE_RISE) else {
            index += 1;
            continue;
        };
        let mut peak = current.temperature;
        let mut end_ms = current.at_ms;
        while index < moments.len() {
            let moment = &moments[index];
            if moment.at_ms - end_ms > MAX_SAMPLE_GAP_MS || moment.at_ms - start.at_ms > MAX_SPIKE_MS {
                break;
            }
            end_ms = moment.at_ms;
            peak = peak.max(moment.temperature);
            index += 1;
            if moment.temperature <= start.temperature + SPIKE_END_RISE {
                break;
            }
        }
        found.push((start.temperature, peak, (end_ms - start.at_ms) as f64 / 1_000.0));
        // 至少前进一步，避免停在原地。
        index = index.max(1);
    }
    let peaks = spread(found.iter().map(|spike| spike.1))?;
    Some(Spikes {
        per_hour: found.len() as f64 / usage.hours(),
        median_start_c: spread(found.iter().map(|spike| spike.0))?.median,
        median_peak_c: peaks.median,
        p90_peak_c: peaks.p90,
        median_seconds: spread(found.iter().map(|spike| spike.2))?.median,
    })
}

fn fan_noise(moments: &[Moment], duties: impl Iterator<Item = Option<f64>>) -> Option<FanNoise> {
    let duties = moments
        .iter()
        .zip(duties)
        .filter_map(|(moment, duty)| Some((moment.at_ms, duty?)))
        .collect::<Vec<_>>();
    let (mut change, mut surges, mut window_start) = (0.0, 0, 0);
    let mut quiet_until_ms = i64::MIN;
    for (index, (at_ms, duty)) in duties.iter().enumerate() {
        if index > 0 && at_ms - duties[index - 1].0 <= MAX_SAMPLE_GAP_MS {
            change += (duty - duties[index - 1].1).abs();
        }
        while at_ms - duties[window_start].0 > SURGE_WINDOW_MS {
            window_start += 1;
        }
        let lowest = duties[window_start..=index].iter().map(|(_, duty)| *duty).fold(f64::INFINITY, f64::min);
        if duty - lowest >= SURGE_RISE && *at_ms >= quiet_until_ms {
            surges += 1;
            // 同一次加速只算一次。
            quiet_until_ms = at_ms + 2 * SURGE_WINDOW_MS;
        }
    }
    let hours = duties.len() as f64 / 3_600.0;
    Some(FanNoise {
        duty_percent: spread(duties.iter().map(|(_, duty)| *duty))?,
        duty_change_per_minute: change / (hours * 60.0),
        surges_per_hour: f64::from(surges) / hours,
    })
}

/// `points` 按横坐标从小到大；超出范围时返回 `None`。
fn interpolate(points: &[(f64, f64)], x: f64) -> Option<f64> {
    if let Some(point) = points.iter().find(|point| (point.0 - x).abs() <= RPM_BIN / 2.0 && points.len() == 1) {
        return Some(point.1);
    }
    points.windows(2).find(|pair| (pair[0].0..=pair[1].0).contains(&x)).map(|pair| {
        let ratio = (x - pair[0].0) / (pair[1].0 - pair[0].0);
        pair[0].1 + (pair[1].1 - pair[0].1) * ratio
    })
}

fn spread(values: impl Iterator<Item = f64>) -> Option<Spread> {
    let mut values = values.collect::<Vec<_>>();
    values.sort_by(f64::total_cmp);
    let last = values.len().checked_sub(1)?;
    let at = |ratio: f64| values[(last as f64 * ratio).round() as usize];
    Some(Spread { p10: at(0.1), median: at(0.5), p90: at(0.9), max: values[last] })
}
