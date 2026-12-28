use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::session::{
    models::{ReviewTimeBounds, ReviewTimeRange},
    review::timestamp_ms,
    storage::load_session_activity,
};

const MIN_BUCKET_MS: i64 = 1_000;
const MAX_BUCKETS: i64 = 300;
/// 平均占用和瞬时占用各取前几名，其余合并成“其他”。
const TOP_APPS: usize = 8;

/// 100% 等于占满一个核心；某个时间格没有数据时为空。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppUsage {
    pub app: String,
    pub average_percent: f64,
    pub values: Vec<Option<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppUsageReport {
    pub start_ms: i64,
    pub bucket_ms: i64,
    /// 按平均占用从高到低。
    pub apps: Vec<AppUsage>,
    pub others: Vec<Option<f64>>,
}

/// 每个软件的 CPU 占用随时间的变化。
pub fn load_app_usage(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<Option<AppUsageReport>> {
    let Some((bounds, _)) = load_session_activity(conn, session_id, range)? else {
        return Ok(None);
    };
    let grid = TimeGrid::new(&bounds);
    let names = conn
        .prepare("SELECT id, COALESCE(app_group_label, process_name) FROM processes")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<HashMap<i64, String>>>()?;

    // 旧数据里同一进程可能重复出现，只取第一条。
    let mut statement = conn.prepare(
        "SELECT b.id, b.timestamp_utc, v.process_id, v.cpu_percent
         FROM sample_batches AS b
         CROSS JOIN process_values AS v ON v.batch_id = b.id AND v.occurrence = 0
         WHERE b.session_id = ?1 AND b.timestamp_utc >= ?2 AND b.timestamp_utc <= ?3
         ORDER BY b.timestamp_utc",
    )?;
    let mut rows = statement.query(params![session_id, bounds.start_at_utc, bounds.end_at_utc])?;
    let mut sample_counts = vec![0u32; grid.bucket_count];
    let mut totals = BTreeMap::<&str, Vec<f64>>::new();
    let mut current = None;
    while let Some(row) = rows.next()? {
        let batch_id = row.get::<_, i64>(0)?;
        let bucket = match current {
            Some((id, bucket)) if id == batch_id => bucket,
            _ => {
                let bucket = grid.bucket_at(timestamp_ms(&row.get::<_, String>(1)?));
                sample_counts[bucket] += 1;
                current = Some((batch_id, bucket));
                bucket
            }
        };
        let Some(name) = names.get(&row.get::<_, i64>(2)?) else {
            continue;
        };
        totals.entry(name).or_insert_with(|| vec![0.0; grid.bucket_count])[bucket] += row.get::<_, f64>(3)?;
    }
    Ok(Some(summarize_usage(&grid, &sample_counts, totals)))
}

/// 时间格对齐到固定时刻，实时刷新时已有的格子不会变。
struct TimeGrid {
    start_ms: i64,
    bucket_ms: i64,
    bucket_count: usize,
}

impl TimeGrid {
    fn new(bounds: &ReviewTimeBounds) -> Self {
        let start_ms = timestamp_ms(&bounds.start_at_utc);
        let end_ms = timestamp_ms(&bounds.end_at_utc).max(start_ms);
        // 向上取整到整秒，避免范围略有抖动时格子大小跟着变。
        let seconds = (end_ms - start_ms + MAX_BUCKETS * 1_000 - 1) / (MAX_BUCKETS * 1_000);
        let bucket_ms = (seconds * 1_000).max(MIN_BUCKET_MS);
        let start_ms = start_ms.div_euclid(bucket_ms) * bucket_ms;
        Self { start_ms, bucket_ms, bucket_count: ((end_ms - start_ms) / bucket_ms) as usize + 1 }
    }

    fn bucket_at(&self, ms: i64) -> usize {
        (((ms - self.start_ms) / self.bucket_ms).max(0) as usize).min(self.bucket_count - 1)
    }
}


/// 每次采样只记录占用靠前的软件，没有记录到的按 0 计算。
fn summarize_usage(grid: &TimeGrid, sample_counts: &[u32], totals: BTreeMap<&str, Vec<f64>>) -> AppUsageReport {
    let sample_count = sample_counts.iter().sum::<u32>().max(1) as f64;
    let mut apps = totals
        .into_iter()
        .map(|(app, sums)| AppUsage {
            app: app.to_string(),
            average_percent: sums.iter().sum::<f64>() / sample_count,
            values: sums
                .iter()
                .zip(sample_counts)
                .map(|(sum, count)| (*count > 0).then(|| sum / f64::from(*count)))
                .collect(),
        })
        .collect::<Vec<_>>();
    apps.sort_by(|left, right| right.average_percent.total_cmp(&left.average_percent));

    let peak = |usage: &AppUsage| usage.values.iter().flatten().copied().fold(0.0, f64::max);
    let mut by_peak = (0..apps.len()).collect::<Vec<_>>();
    by_peak.sort_by(|left, right| peak(&apps[*right]).total_cmp(&peak(&apps[*left])));
    let selected = (0..apps.len().min(TOP_APPS))
        .chain(by_peak.into_iter().take(TOP_APPS))
        .collect::<BTreeSet<_>>();

    let mut others = sample_counts.iter().map(|count| (*count > 0).then_some(0.0)).collect::<Vec<Option<f64>>>();
    let mut shown = Vec::with_capacity(selected.len());
    for (index, usage) in apps.into_iter().enumerate() {
        if selected.contains(&index) {
            shown.push(usage);
            continue;
        }
        for (other, value) in others.iter_mut().zip(&usage.values) {
            if let (Some(other), Some(value)) = (other, value) {
                *other += value;
            }
        }
    }
    AppUsageReport { start_ms: grid.start_ms, bucket_ms: grid.bucket_ms, apps: shown, others }
}
