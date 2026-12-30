use anyhow::Context;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    hardware::topology::CpuCore,
    session::{
        storage::{insert_event, load_session_summary},
        tuning_storage::insert_cpu_cores,
    },
};

/// 一直在滚动的实时数据，只保留最近一段时间；录制是从中复制出来的独立会话。
pub const LIVE_SESSION_ID: &str = "live";
pub const LIVE_RETENTION_HOURS: i64 = 24;
pub const LIVE_MAX_BYTES: i64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveState {
    pub recording_since_utc: Option<String>,
    pub is_paused: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LiveStatus {
    /// 只看不录模式下为 `false`。
    pub is_running: bool,
    pub is_paused: bool,
    /// 硬件探针状态；`degraded` 通常是因为没有管理员权限。
    pub probe_status: String,
    pub recording_since_utc: Option<String>,
    pub start_at_utc: Option<String>,
    pub end_at_utc: Option<String>,
    pub used_bytes: i64,
    pub max_bytes: i64,
    pub retention_hours: i64,
}

/// 准备实时会话；上次没有正常停止时，把未完成的录制保存下来并返回其编号。
pub fn prepare_live_session(
    conn: &Connection,
    now_utc: &str,
    cores: &[CpuCore],
) -> anyhow::Result<Option<String>> {
    let recovered = finish_recording(conn, None, "recovered_after_crash")?;
    if let (_, Some(last_sample_at_utc)) = live_bounds(conn)? {
        end_foreground_activity(conn, &last_sample_at_utc)?;
    }
    conn.execute(
        "INSERT OR IGNORE INTO sessions(session_id, started_at_utc, end_reason) VALUES (?1, ?2, 'live')",
        [LIVE_SESSION_ID, now_utc],
    )?;
    insert_cpu_cores(conn, LIVE_SESSION_ID, cores)?;
    Ok(recovered)
}

/// 记录中断（暂停、停止、死机）时结束当前的前台活动，避免它一直延续到恢复之后。
pub fn end_foreground_activity(conn: &Connection, at_utc: &str) -> anyhow::Result<()> {
    insert_event(
        conn,
        LIVE_SESSION_ID,
        at_utc,
        "ForegroundWindowChanged",
        "foreground-window",
        0,
        "unknown",
    )
}

pub fn load_live_state(conn: &Connection) -> anyhow::Result<LiveState> {
    Ok(conn
        .prepare_cached("SELECT recording_since_utc, is_paused FROM live_state WHERE id = 1")?
        .query_row([], |row| {
            Ok(LiveState { recording_since_utc: row.get(0)?, is_paused: row.get(1)? })
        })?)
}

pub fn set_paused(conn: &Connection, is_paused: bool) -> anyhow::Result<()> {
    conn.execute("UPDATE live_state SET is_paused = ?1", [is_paused])?;
    Ok(())
}

pub fn load_live_status(conn: &Connection, is_running: bool, used_bytes: i64) -> anyhow::Result<LiveStatus> {
    let state = load_live_state(conn)?;
    let (start_at_utc, end_at_utc) = live_bounds(conn)?;
    Ok(LiveStatus {
        is_running,
        is_paused: state.is_paused,
        probe_status: load_session_summary(conn, LIVE_SESSION_ID)?
            .map_or_else(|| "unknown".to_string(), |session| session.probe_status),
        recording_since_utc: state.recording_since_utc,
        start_at_utc,
        end_at_utc,
        used_bytes,
        max_bytes: LIVE_MAX_BYTES,
        retention_hours: LIVE_RETENTION_HOURS,
    })
}

/// 已经在录制时保持原来的开始时间。
pub fn start_recording(conn: &Connection, now_utc: &str) -> anyhow::Result<()> {
    conn.execute(
        "UPDATE live_state SET recording_since_utc = ?1 WHERE recording_since_utc IS NULL",
        [now_utc],
    )?;
    Ok(())
}

/// 把正在进行的录制保存为独立会话；没有在录制或没有数据时返回 `None`。
pub fn finish_recording(
    conn: &Connection,
    end_at_utc: Option<&str>,
    end_reason: &str,
) -> anyhow::Result<Option<String>> {
    let Some(start_at_utc) = load_live_state(conn)?.recording_since_utc else {
        return Ok(None);
    };
    let transaction = conn.unchecked_transaction()?;
    let session_id = copy_live_range(
        &transaction,
        &start_at_utc,
        end_at_utc.unwrap_or("9999-12-31T23:59:59Z"),
        end_reason,
    )?;
    transaction.execute("UPDATE live_state SET recording_since_utc = NULL", [])?;
    transaction.commit()?;
    Ok(session_id)
}

/// 把指定时间段的实时数据保存为录制，时间段内没有数据时返回 `None`。
pub fn save_live_range(
    conn: &Connection,
    start_at_utc: &str,
    end_at_utc: &str,
) -> anyhow::Result<Option<String>> {
    let transaction = conn.unchecked_transaction()?;
    let session_id = copy_live_range(&transaction, start_at_utc, end_at_utc, "completed")?;
    transaction.commit()?;
    Ok(session_id)
}

fn copy_live_range(
    conn: &Connection,
    start_at_utc: &str,
    end_at_utc: &str,
    end_reason: &str,
) -> anyhow::Result<Option<String>> {
    let (first, last) = conn.query_row(
        "SELECT MIN(timestamp_utc), MAX(timestamp_utc) FROM sample_batches
         WHERE session_id = ?1 AND timestamp_utc >= ?2 AND timestamp_utc <= ?3",
        [LIVE_SESSION_ID, start_at_utc, end_at_utc],
        |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?)),
    )?;
    let (Some(first), Some(last)) = (first, last) else {
        return Ok(None);
    };
    let live = load_session_summary(conn, LIVE_SESSION_ID)?.context("live session is missing")?;

    let session_id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO sessions(session_id, started_at_utc, ended_at_utc, probe_status, end_reason)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![session_id, first, last, live.probe_status, end_reason],
    )?;
    let copy = [LIVE_SESSION_ID, first.as_str(), last.as_str(), session_id.as_str()];
    conn.execute(
        "INSERT INTO sample_batches(session_id, timestamp_utc)
         SELECT ?4, timestamp_utc FROM sample_batches
         WHERE session_id = ?1 AND timestamp_utc >= ?2 AND timestamp_utc <= ?3
         ORDER BY timestamp_utc",
        copy,
    )?;
    for (table, columns) in [
        ("telemetry_values", "metric_id, occurrence, value, quality_id"),
        (
            "process_values",
            "process_id, occurrence, has_window, cpu_percent, rss_bytes, reason_id, process_count, gpu_percent, gpu_engine_id, gpu_memory_bytes",
        ),
    ] {
        conn.execute(
            &format!(
                "INSERT INTO {table}(batch_id, {columns})
                 SELECT target.id, {columns}
                 FROM sample_batches AS source
                 JOIN sample_batches AS target
                   ON target.session_id = ?4 AND target.timestamp_utc = source.timestamp_utc
                 JOIN {table} ON batch_id = source.id
                 WHERE source.session_id = ?1 AND source.timestamp_utc >= ?2 AND source.timestamp_utc <= ?3"
            ),
            copy,
        )?;
    }
    // 开始录制前就在使用的软件，记为从录制开始时使用。
    conn.execute(
        "INSERT INTO events(session_id, timestamp_utc, event_type, process_name, pid, details)
         SELECT ?3, ?2, event_type, process_name, pid, details FROM events
         WHERE id = (SELECT id FROM events
                     WHERE session_id = ?1 AND timestamp_utc < ?2 AND event_type = 'ForegroundWindowChanged'
                     ORDER BY timestamp_utc DESC, id DESC LIMIT 1)",
        [LIVE_SESSION_ID, first.as_str(), session_id.as_str()],
    )?;
    conn.execute(
        "INSERT INTO events(session_id, timestamp_utc, event_type, process_name, pid, details)
         SELECT ?4, timestamp_utc, event_type, process_name, pid, details FROM events
         WHERE session_id = ?1 AND timestamp_utc >= ?2 AND timestamp_utc <= ?3
         ORDER BY timestamp_utc, id",
        copy,
    )?;
    conn.execute(
        "INSERT INTO hardware_errors(session_id, record_id, timestamp_utc, event_id, severity, component, error_type, apic_id, core_index)
         SELECT ?4, record_id, timestamp_utc, event_id, severity, component, error_type, apic_id, core_index
         FROM hardware_errors WHERE session_id = ?1 AND timestamp_utc >= ?2 AND timestamp_utc <= ?3",
        copy,
    )?;
    conn.execute(
        "INSERT INTO session_cpu_cores(session_id, core_index, ccd_index, apic_core_id, core_type)
         SELECT ?2, core_index, ccd_index, apic_core_id, core_type FROM session_cpu_cores WHERE session_id = ?1",
        [LIVE_SESSION_ID, session_id.as_str()],
    )?;
    conn.execute(
        "INSERT INTO session_tuning_profiles(session_id, profile_json)
         SELECT ?2, profile_json FROM session_tuning_profiles WHERE session_id = ?1",
        [LIVE_SESSION_ID, session_id.as_str()],
    )?;
    Ok(Some(session_id))
}

/// 删除超出保留时间或容量上限的实时数据；正在录制的部分不会被删除。
pub fn prune_live_session(conn: &Connection, cutoff_utc: &str, max_bytes: i64) -> anyhow::Result<()> {
    let mut cutoff = cutoff_utc.to_string();
    let used_bytes = estimate_live_bytes(conn)?;
    if used_bytes > max_bytes {
        // 多删一成，避免每次都贴着上限清理。
        let excess = 1.0 - max_bytes as f64 * 0.9 / used_bytes as f64;
        let size_cutoff = conn
            .query_row(
                "SELECT timestamp_utc FROM sample_batches WHERE session_id = ?1 ORDER BY timestamp_utc
                 LIMIT 1 OFFSET (SELECT CAST(COUNT(*) * ?2 AS INTEGER) FROM sample_batches WHERE session_id = ?1)",
                params![LIVE_SESSION_ID, excess],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        cutoff = cutoff.max(size_cutoff.unwrap_or_default());
    }
    if let Some(recording_since_utc) = load_live_state(conn)?.recording_since_utc {
        cutoff = cutoff.min(recording_since_utc);
    }

    let transaction = conn.unchecked_transaction()?;
    let expired = [LIVE_SESSION_ID, cutoff.as_str()];
    for table in ["telemetry_values", "process_values"] {
        transaction.execute(
            &format!(
                "DELETE FROM {table} WHERE batch_id IN (
                   SELECT id FROM sample_batches WHERE session_id = ?1 AND timestamp_utc < ?2)"
            ),
            expired,
        )?;
    }
    for table in ["sample_batches", "events", "hardware_errors"] {
        transaction.execute(
            &format!("DELETE FROM {table} WHERE session_id = ?1 AND timestamp_utc < ?2"),
            expired,
        )?;
    }
    transaction.execute(
        "UPDATE sessions SET started_at_utc = MAX(started_at_utc, ?2) WHERE session_id = ?1",
        expired,
    )?;
    transaction.commit()?;
    Ok(())
}

fn live_bounds(conn: &Connection) -> anyhow::Result<(Option<String>, Option<String>)> {
    Ok(conn.query_row(
        "SELECT (SELECT MIN(timestamp_utc) FROM sample_batches WHERE session_id = ?1),
                (SELECT MAX(timestamp_utc) FROM sample_batches WHERE session_id = ?1)",
        [LIVE_SESSION_ID],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?)
}

/// 按采样批次占比估算，逐行统计实际大小太慢。
pub fn estimate_live_bytes(conn: &Connection) -> anyhow::Result<i64> {
    let pragma = |name: &str| conn.query_row(&format!("PRAGMA {name}"), [], |row| row.get::<_, i64>(0));
    let used = (pragma("page_count")? - pragma("freelist_count")?) * pragma("page_size")?;
    let (live, total) = conn.query_row(
        "SELECT (SELECT COUNT(*) FROM sample_batches WHERE session_id = ?1), (SELECT COUNT(*) FROM sample_batches)",
        [LIVE_SESSION_ID],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
    )?;
    Ok(if total == 0 { 0 } else { (used as f64 * live as f64 / total as f64) as i64 })
}
