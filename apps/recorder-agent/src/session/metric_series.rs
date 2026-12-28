use std::collections::{BTreeMap, HashMap};

use rusqlite::{params, Connection};

use crate::session::{
    models::{ReviewMetricPoint, ReviewMetricSeries, ReviewTimeRange},
    review::{is_reviewable_metric_value, normalize_metric_unit},
};

/// 指标筛选条件：完整名称，或带一个 `*` 的模式，例如 `cpu.core.*.temp`；为空表示全部。
#[derive(Debug, Clone, Default)]
pub struct MetricFilter(Vec<String>);

impl MetricFilter {
    pub fn parse(value: Option<&str>) -> Self {
        Self(
            value
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|pattern| !pattern.is_empty())
                .map(str::to_string)
                .collect(),
        )
    }

    fn matches(&self, key: &str) -> bool {
        self.0.is_empty()
            || self.0.iter().any(|pattern| match pattern.split_once('*') {
                Some((prefix, suffix)) => {
                    key.len() >= prefix.len() + suffix.len()
                        && key.starts_with(prefix)
                        && key.ends_with(suffix)
                }
                None => key == pattern,
            })
    }
}

/// 时间戳只保存一份，各曲线用下标引用，避免长时间录制占用大量内存。
#[derive(Debug, Default)]
pub struct MetricSeriesSet {
    timestamps: Vec<String>,
    series: Vec<CompactSeries>,
}

#[derive(Debug)]
pub struct CompactSeries {
    pub key: String,
    pub unit: String,
    pub points: Vec<(u32, f64)>,
}

impl MetricSeriesSet {
    pub fn timestamps(&self) -> &[String] {
        &self.timestamps
    }

    pub fn series(&self) -> &[CompactSeries] {
        &self.series
    }

    pub fn find(&self, key: &str) -> Option<&CompactSeries> {
        self.series.iter().find(|series| series.key == key)
    }

    pub fn to_review_series(&self, series: &CompactSeries, max_points: usize) -> ReviewMetricSeries {
        ReviewMetricSeries {
            key: series.key.clone(),
            unit: series.unit.clone(),
            points: downsample(&series.points, max_points)
                .into_iter()
                .map(|(index, value)| ReviewMetricPoint {
                    timestamp_utc: self.timestamps[index as usize].clone(),
                    value,
                })
                .collect(),
        }
    }
}

pub fn load_metric_series(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
    filter: &MetricFilter,
) -> anyhow::Result<MetricSeriesSet> {
    let metrics = conn
        .prepare("SELECT id, key, unit FROM metrics")?
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, (row.get(1)?, row.get(2)?))))?
        .collect::<rusqlite::Result<HashMap<i64, (String, String)>>>()?;
    let labels = conn
        .prepare("SELECT id, name FROM labels")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<HashMap<i64, String>>>()?;
    let selected = metrics
        .iter()
        .filter(|(_, (key, _))| filter.matches(key))
        .map(|(id, metric)| (*id, metric))
        .collect::<HashMap<_, _>>();

    // 只要少数指标时直接按主键查找，避免读取整段的全部数值。
    let metric_condition = if filter.0.is_empty() {
        String::new()
    } else {
        let ids = selected.keys().map(i64::to_string).collect::<Vec<_>>().join(",");
        format!("AND v.metric_id IN ({ids})")
    };
    let mut statement = conn.prepare(&format!(
        "SELECT b.id, b.timestamp_utc, v.metric_id, v.value, v.quality_id
         FROM sample_batches AS b
         CROSS JOIN telemetry_values AS v ON v.batch_id = b.id {metric_condition}
         WHERE b.session_id = ?1 AND b.timestamp_utc >= ?2 AND b.timestamp_utc <= ?3
         ORDER BY b.timestamp_utc, v.metric_id, v.occurrence"
    ))?;
    let mut rows = statement.query(params![
        session_id,
        range.start_at_utc.as_deref().unwrap_or(""),
        range.end_at_utc.as_deref().unwrap_or("9999-12-31T23:59:59Z"),
    ])?;

    let mut timestamps = Vec::<String>::new();
    let mut current_batch = None;
    let mut grouped = BTreeMap::<&str, CompactSeries>::new();
    while let Some(row) = rows.next()? {
        let Some((key, unit)) = selected.get(&row.get::<_, i64>(2)?) else {
            continue;
        };
        let value = row.get::<_, f64>(3)?;
        let quality = labels.get(&row.get::<_, i64>(4)?).map_or("", String::as_str);
        if !is_reviewable_metric_value(key, value, quality) {
            continue;
        }

        let batch_id = row.get::<_, i64>(0)?;
        if current_batch != Some(batch_id) {
            current_batch = Some(batch_id);
            timestamps.push(row.get(1)?);
        }
        grouped
            .entry(key.as_str())
            .or_insert_with(|| CompactSeries {
                key: key.clone(),
                unit: normalize_metric_unit(key, unit),
                points: Vec::new(),
            })
            .points
            .push((timestamps.len() as u32 - 1, value));
    }

    Ok(MetricSeriesSet { timestamps, series: grouped.into_values().collect() })
}

/// 每个时间桶保留最小值和最大值，并保留首尾两点，短暂的尖峰不会丢失。
fn downsample(points: &[(u32, f64)], max_points: usize) -> Vec<(u32, f64)> {
    if points.len() <= max_points.max(4) {
        return points.to_vec();
    }

    let interior = &points[1..points.len() - 1];
    let bucket_count = (max_points.max(4) - 2) / 2;
    let mut sampled = Vec::with_capacity(bucket_count * 2 + 2);
    sampled.push(points[0]);
    for bucket in 0..bucket_count {
        let start = bucket * interior.len() / bucket_count;
        let end = (bucket + 1) * interior.len() / bucket_count;
        let bucket_points = &interior[start..end];
        let Some(lowest) = bucket_points.iter().min_by(|a, b| a.1.total_cmp(&b.1)) else {
            continue;
        };
        let highest = bucket_points
            .iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .expect("bucket is not empty");
        let (first, second) = if lowest.0 <= highest.0 { (lowest, highest) } else { (highest, lowest) };
        sampled.push(*first);
        if first != second {
            sampled.push(*second);
        }
    }
    sampled.push(points[points.len() - 1]);
    sampled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downsampling_keeps_spikes_and_endpoints() {
        let mut points = (0..10_000).map(|index| (index, 50.0)).collect::<Vec<_>>();
        points[4_321].1 = 95.0;
        points[7_000].1 = 10.0;

        let sampled = downsample(&points, 100);

        assert!(sampled.len() <= 100);
        assert_eq!((sampled[0], sampled[sampled.len() - 1]), (points[0], points[9_999]));
        assert!(sampled.contains(&(4_321, 95.0)) && sampled.contains(&(7_000, 10.0)));
        assert!(sampled.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert_eq!(downsample(&points[..50], 100), points[..50]);
    }

    #[test]
    fn filter_matches_exact_names_and_prefixes() {
        let filter = MetricFilter::parse(Some("cpu.package.temp, cpu.core.*"));

        assert!(filter.matches("cpu.package.temp") && filter.matches("cpu.core.3.temp"));
        assert!(!filter.matches("cpu.package.temperature"));
        assert!(MetricFilter::parse(None).matches("anything"));

        let per_core = MetricFilter::parse(Some("cpu.core.*.temp"));
        assert!(per_core.matches("cpu.core.11.temp"));
        assert!(!per_core.matches("cpu.core.11.power"));
    }
}
