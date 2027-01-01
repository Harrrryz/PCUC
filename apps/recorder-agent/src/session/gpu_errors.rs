use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{
    hardware::whea::HardwareError,
    session::{
        analysis::utc_text,
        metric_series::{load_metric_series, MetricFilter},
        models::ReviewTimeRange,
        review::{is_placeholder_foreground_process_name, timestamp_ms, GPU_TEMPERATURE_KEY},
        tuning_storage::load_hardware_errors,
    },
};

const CLOCK_KEY: &str = "gpu.core.clock";
const VOLTAGE_KEY: &str = "raw.voltage.gpu_core_voltage";
const POWER_KEY: &str = "gpu.package.power";
/// 一次故障往往连着记录好几条，间隔这么近的算同一次。
const SAME_ERROR_MS: i64 = 5_000;
/// 只看报错前这么久的读数；报错以后显卡可能已经重置，读数没有意义。
const LOOK_BACK_MS: i64 = 5_000;
const MIN_GPU_PERCENT: f64 = 5.0;

/// 一次显卡驱动报错，以及报错前一刻的情况。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GpuError {
    pub at_utc: String,
    /// Windows 事件编号，按记录的先后，不重复。
    pub event_ids: Vec<u32>,
    /// 锁屏等看不出是哪个软件时为空。
    pub foreground_app: Option<String>,
    /// 占用显卡最多的软件；都不怎么用显卡时为空。
    pub gpu_app: Option<String>,
    pub clock_mhz: Option<f64>,
    pub voltage: Option<f64>,
    pub temperature_c: Option<f64>,
    pub power_watts: Option<f64>,
}

pub fn load_gpu_errors(conn: &Connection, session_id: &str) -> anyhow::Result<Vec<GpuError>> {
    let mut errors = load_hardware_errors(conn, session_id)?;
    errors.retain(HardwareError::is_gpu);
    describe_gpu_errors(conn, session_id, &errors)
}

/// `errors` 要按时间排序。
pub(super) fn describe_gpu_errors(
    conn: &Connection,
    session_id: &str,
    errors: &[HardwareError],
) -> anyhow::Result<Vec<GpuError>> {
    errors
        .chunk_by(|left, right| timestamp_ms(&right.timestamp_utc) - timestamp_ms(&left.timestamp_utc) <= SAME_ERROR_MS)
        .map(|group| describe(conn, session_id, group))
        .collect()
}

fn describe(conn: &Connection, session_id: &str, group: &[HardwareError]) -> anyhow::Result<GpuError> {
    let at_ms = timestamp_ms(&group[0].timestamp_utc);
    let (start, end) = (utc_text(at_ms - LOOK_BACK_MS), utc_text(at_ms));
    let range = ReviewTimeRange { start_at_utc: Some(start.clone()), end_at_utc: Some(end.clone()) };
    let keys = [CLOCK_KEY, VOLTAGE_KEY, GPU_TEMPERATURE_KEY, POWER_KEY].join(",");
    let metrics = load_metric_series(conn, session_id, &range, &MetricFilter::parse(Some(&keys)))?;
    let last = |key: &str| Some(metrics.find(key)?.points.last()?.1);

    let mut event_ids = Vec::new();
    for error in group {
        if !event_ids.contains(&error.event_id) {
            event_ids.push(error.event_id);
        }
    }
    let foreground_app = conn
        .query_row(
            "SELECT process_name FROM events
             WHERE session_id = ?1 AND event_type = 'ForegroundWindowChanged' AND timestamp_utc <= ?2
             ORDER BY timestamp_utc DESC, id DESC LIMIT 1",
            params![session_id, end],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .filter(|name| !is_placeholder_foreground_process_name(name));
    let gpu_app = conn
        .query_row(
            "SELECT COALESCE(app_group_label, process_name) FROM process_samples
             WHERE session_id = ?1 AND timestamp_utc >= ?2 AND timestamp_utc <= ?3 AND gpu_percent >= ?4
             ORDER BY gpu_percent DESC LIMIT 1",
            params![session_id, start, end, MIN_GPU_PERCENT],
            |row| row.get(0),
        )
        .optional()?;
    Ok(GpuError {
        at_utc: group[0].timestamp_utc.clone(),
        event_ids,
        foreground_app,
        gpu_app,
        clock_mhz: last(CLOCK_KEY),
        voltage: last(VOLTAGE_KEY),
        temperature_c: last(GPU_TEMPERATURE_KEY),
        power_watts: last(POWER_KEY),
    })
}
