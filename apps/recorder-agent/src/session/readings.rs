//! 不同 CPU 和主板给出的指标名称不一样，在这里统一选出能用的那一个。

use std::collections::{BTreeMap, HashSet};

use rusqlite::Connection;

use crate::session::metric_series::{CompactSeries, MetricSeriesSet};

pub const FAN_PREFIX: &str = "raw.fan.";
pub const CONTROL_PREFIX: &str = "raw.control.";
/// AMD 有 PPT 读数，其他 CPU 只有封装功耗。
pub const CPU_POWER_KEYS: [&str; 3] = ["cpu.ppt.power", "cpu.package.power", "raw.power.package"];
/// 用来判断核心忙不忙的指标，从最准的开始。
const CORE_LOAD_KEYS: [&str; 3] = ["cpu.core.*.c0_residency", "cpu.core.*.load", "raw.load.*"];
const BUSY_PERCENT: f64 = 50.0;

pub fn find_first<'a>(metrics: &'a MetricSeriesSet, keys: &[&str]) -> Option<&'a CompactSeries> {
    keys.iter().find_map(|key| metrics.find(key))
}

/// 这台电脑能用的核心负载指标；只选一种，避免读取大量用不上的数据。
pub fn core_load_keys(conn: &Connection) -> anyhow::Result<Option<&'static str>> {
    for keys in CORE_LOAD_KEYS {
        let exists = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM metrics WHERE key LIKE ?1)",
            [keys.replace('*', "%")],
            |row| row.get::<_, bool>(0),
        )?;
        if exists {
            return Ok(Some(keys));
        }
    }
    Ok(None)
}

/// 每个时刻同时忙的核心数；读不到核心负载时返回 `None`。
pub fn count_busy_cores(metrics: &MetricSeriesSet) -> Option<Vec<usize>> {
    let mut sources = BTreeMap::<u8, Vec<(&str, &CompactSeries)>>::new();
    for series in metrics.series() {
        if let Some((priority, core)) = parse_core_load(&series.key) {
            sources.entry(priority).or_default().push((core, series));
        }
    }
    // 几种来源统计的是同样的核心，只用最准的一种。
    let source = sources.into_values().next()?;
    let mut busy = vec![HashSet::new(); metrics.timestamps().len()];
    for (core, series) in source {
        for (index, _) in series.points.iter().filter(|(_, percent)| *percent >= BUSY_PERCENT) {
            busy[*index as usize].insert(core);
        }
    }
    Some(busy.into_iter().map(|cores| cores.len()).collect())
}

/// 返回来源的优先级和核心名称；同一核心的两个线程名称相同。
fn parse_core_load(key: &str) -> Option<(u8, &str)> {
    if let Some((core, metric)) = key.strip_prefix("cpu.core.").and_then(|rest| rest.split_once('.')) {
        return match metric {
            "c0_residency" => Some((0, core)),
            _ if metric.starts_with("thread.") && metric.ends_with(".load") => Some((1, core)),
            _ => None,
        };
    }
    // 例如 cpu_core_#3_thread_#1、p_core_#3、e_core_#1。
    let name = key.strip_prefix("raw.load.")?;
    let number_start = name.find("core_#")? + "core_#".len();
    let digits = name[number_start..].bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0).then(|| (2, &name[..number_start + digits]))
}

/// 能读到转速的机箱内风扇，不含显卡自带的。
pub fn list_fans(metrics: &MetricSeriesSet) -> Vec<&str> {
    metrics
        .series()
        .iter()
        .filter(|series| series.points.iter().any(|(_, rpm)| *rpm > 0.0))
        .filter_map(|series| series.key.strip_prefix(FAN_PREFIX))
        .filter(|name| !name.contains("gpu"))
        .collect()
}

/// 指定了名称就用指定的；否则选名称里带 cpu 的，或者唯一的一个。分不清时返回 `None`，不猜。
pub fn select_cpu_fan<'a>(fans: &[&'a str], requested: Option<&str>) -> Option<&'a str> {
    if let Some(requested) = requested {
        return fans.iter().copied().find(|fan| *fan == requested);
    }
    let named = fans.iter().copied().filter(|fan| fan.contains("cpu") && !fan.contains("pump"));
    // “CPU Fan”比“CPU Optional Fan”更可能是主风扇。
    named.min_by_key(|fan| fan.len()).or_else(|| match fans {
        [only] => Some(only),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_core_loads_of_different_vendors() {
        for (key, expected) in [
            ("cpu.core.3.c0_residency", Some((0, "3"))),
            ("cpu.core.3.thread.1.load", Some((1, "3"))),
            ("cpu.core.3.clock", None),
            ("raw.load.cpu_core_#3_thread_#1", Some((2, "cpu_core_#3"))),
            ("raw.load.cpu_core_#13", Some((2, "cpu_core_#13"))),
            ("raw.load.p_core_#1", Some((2, "p_core_#1"))),
            ("raw.load.e_core_#1", Some((2, "e_core_#1"))),
            ("raw.load.cpu_core_max", None),
            ("raw.load.cpu_total", None),
        ] {
            assert_eq!(parse_core_load(key), expected, "{key}");
        }
    }

    #[test]
    fn never_guesses_between_unnamed_fans() {
        assert_eq!(select_cpu_fan(&["chassis_fan", "cpu_optional_fan", "cpu_fan"], None), Some("cpu_fan"));
        assert_eq!(select_cpu_fan(&["fan_#2"], None), Some("fan_#2"));
        assert_eq!(select_cpu_fan(&["fan_#1", "fan_#2"], None), None);
        assert_eq!(select_cpu_fan(&["fan_#1", "fan_#2"], Some("fan_#2")), Some("fan_#2"));
        assert_eq!(select_cpu_fan(&["fan_#1"], Some("fan_#9")), None);
        assert_eq!(select_cpu_fan(&[], None), None);
    }
}
