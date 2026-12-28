use std::collections::BTreeMap;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::session::{
    analysis::Samples,
    app_usage::{load_app_names, visit_process_values},
    metric_series::{load_metric_series, MetricFilter},
    models::{ForegroundActivity, ReviewTimeRange},
    review::{logical_processor_count, timestamp_ms},
    storage::load_session_activity,
};

/// 频率每秒读一次，软件占用每半秒读一次，相差半秒以内算同一时刻。
const SAME_MOMENT_MS: i64 = 500;
const MAX_APPS: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppLoad {
    pub app: String,
    /// 占整颗 CPU 的百分比。
    pub average_percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ForegroundTime {
    pub app: String,
    pub seconds: f64,
}

/// 某个核心停在某个频率段时，电脑上在运行什么。
/// 没有记录软件具体在哪个核心上运行，只能给出同一时刻的占用。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BandSoftware {
    pub seconds: f64,
    pub apps: Vec<AppLoad>,
    pub foreground: Vec<ForegroundTime>,
}

pub fn load_band_software(
    conn: &Connection,
    session_id: &str,
    core_index: u32,
    band: usize,
) -> anyhow::Result<Option<BandSoftware>> {
    let range = ReviewTimeRange::default();
    let Some((bounds, activities)) = load_session_activity(conn, session_id, &range)? else {
        return Ok(None);
    };
    let filter = MetricFilter::parse(Some("cpu.core.*.clock,cpu.core.*.c0_residency"));
    let samples = Samples::new(&load_metric_series(conn, session_id, &range, &filter)?);
    let Some(core) = samples.cores.get(&core_index) else {
        return Ok(None);
    };
    let band_edges = samples.band_edges();
    let moments = (0..samples.times_ms.len())
        .filter(|index| core.busy_band(*index, &band_edges) == Some(band))
        .map(|index| (samples.times_ms[index], samples.seconds[index]))
        .collect::<Vec<_>>();

    let names = load_app_names(conn)?;
    let mut sample_count = 0u32;
    let mut totals = BTreeMap::<&str, f64>::new();
    visit_process_values(conn, session_id, &bounds, |value| {
        if !is_near(&moments, value.at_ms) {
            return;
        }
        sample_count += u32::from(value.is_new_sample);
        if let Some(name) = names.get(&value.process_id) {
            *totals.entry(name).or_default() += value.cpu_percent;
        }
    })?;
    let divisor = f64::from(sample_count.max(1)) * logical_processor_count() as f64;
    let mut apps = totals
        .into_iter()
        .map(|(app, total)| AppLoad { app: app.to_string(), average_percent: total / divisor })
        .collect::<Vec<_>>();
    apps.sort_by(|left, right| right.average_percent.total_cmp(&left.average_percent));
    apps.truncate(MAX_APPS);

    Ok(Some(BandSoftware {
        seconds: moments.iter().fold(0.0, |total, (_, seconds)| total + seconds),
        apps,
        foreground: sum_foreground(&moments, &activities),
    }))
}

fn is_near(moments: &[(i64, f64)], at_ms: i64) -> bool {
    let next = moments.partition_point(|(ms, _)| *ms < at_ms - SAME_MOMENT_MS);
    moments.get(next).is_some_and(|(ms, _)| *ms <= at_ms + SAME_MOMENT_MS)
}

fn sum_foreground(moments: &[(i64, f64)], activities: &[ForegroundActivity]) -> Vec<ForegroundTime> {
    let mut totals = BTreeMap::<&str, f64>::new();
    for activity in activities {
        let (start_ms, end_ms) = (timestamp_ms(&activity.start_at_utc), timestamp_ms(&activity.end_at_utc));
        let start = moments.partition_point(|(ms, _)| *ms < start_ms);
        let seconds = moments[start..]
            .iter()
            .take_while(|(ms, _)| *ms < end_ms)
            .fold(0.0, |total, (_, seconds)| total + seconds);
        if seconds > 0.0 {
            *totals.entry(&activity.app).or_default() += seconds;
        }
    }
    let mut foreground = totals
        .into_iter()
        .map(|(app, seconds)| ForegroundTime { app: app.to_string(), seconds })
        .collect::<Vec<_>>();
    foreground.sort_by(|left, right| right.seconds.total_cmp(&left.seconds));
    foreground
}