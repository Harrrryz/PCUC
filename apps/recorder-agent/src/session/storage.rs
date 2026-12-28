use pcuc_contracts::{EventRecord, MetricSample};
use rusqlite::{params, Connection, OptionalExtension};

use crate::{db::column_exists, events::process_watcher::AppSample};

use crate::session::models::{
    AppLaneCollection,
    ForegroundActivity,
    RankingPanel,
    PersistedProcessSample,
    PersistedTelemetrySample,
    ReviewOverview,
    ReviewTimeBounds,
    ReviewTimeRange,
    ReviewWindow,
    make_session_summary,
    parse_event_type,
    SessionTimeline,
};
use crate::session::live::LIVE_SESSION_ID;
use crate::session::metric_series::{load_metric_series, MetricFilter};
use crate::session::review::{
    assemble_review_overview,
    assemble_review_window,
    build_app_lane_collection,
    build_ranking_panel,
    find_usage_increases,
    summarize_session_activity,
    usage_sample_range,
    CPU_TEMPERATURE_KEYS,
    GPU_TEMPERATURE_KEY,
};

pub fn insert_session(conn: &Connection, session_id: &str, started_at_utc: &str) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO sessions(session_id, started_at_utc) VALUES (?1, ?2)",
        params![session_id, started_at_utc],
    )?;
    Ok(())
}

pub fn update_session_probe_status(conn: &Connection, session_id: &str, probe_status: &str) -> anyhow::Result<()> {
    conn.execute(
        "UPDATE sessions
         SET probe_status = ?2
         WHERE session_id = ?1",
        params![session_id, probe_status],
    )?;
    Ok(())
}

pub fn insert_event(
    conn: &Connection,
    session_id: &str,
    timestamp_utc: &str,
    event_type: &str,
    process_name: &str,
    pid: u32,
    details: &str,
) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO events(session_id, timestamp_utc, event_type, process_name, pid, details)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![session_id, timestamp_utc, event_type, process_name, pid, details],
    )?;
    Ok(())
}

pub fn insert_telemetry_sample(
    conn: &Connection,
    session_id: &str,
    timestamp_utc: &str,
    metric_key: &str,
    metric_value: f64,
    unit: &str,
    quality_flag: &str,
) -> anyhow::Result<()> {
    let batch_id = resolve_batch_id(conn, session_id, timestamp_utc)?;
    insert_telemetry_value(conn, batch_id, metric_key, metric_value, unit, quality_flag)
}

/// 在一个事务里写入同一时刻的全部指标。
pub fn insert_telemetry_batch(
    conn: &Connection,
    session_id: &str,
    timestamp_utc: &str,
    samples: &[MetricSample],
) -> anyhow::Result<()> {
    let transaction = conn.unchecked_transaction()?;
    let batch_id = resolve_batch_id(&transaction, session_id, timestamp_utc)?;
    for sample in samples {
        insert_telemetry_value(
            &transaction,
            batch_id,
            &sample.key,
            sample.value,
            &sample.unit,
            &sample.quality_flag,
        )?;
    }
    transaction.commit()?;
    Ok(())
}

fn insert_telemetry_value(
    conn: &Connection,
    batch_id: i64,
    key: &str,
    value: f64,
    unit: &str,
    quality_flag: &str,
) -> anyhow::Result<()> {
    conn.prepare_cached("INSERT OR IGNORE INTO metrics(key, unit) VALUES (?1, ?2)")?
        .execute([key, unit])?;
    let metric_id = conn
        .prepare_cached("SELECT id FROM metrics WHERE key = ?1 AND unit = ?2")?
        .query_row([key, unit], |row| row.get::<_, i64>(0))?;
    let quality_id = resolve_label_id(conn, quality_flag)?;
    conn.prepare_cached(
        "INSERT INTO telemetry_values(batch_id, metric_id, occurrence, value, quality_id)
         SELECT ?1, ?2, COALESCE(MAX(occurrence) + 1, 0), ?3, ?4
         FROM telemetry_values WHERE batch_id = ?1 AND metric_id = ?2",
    )?
    .execute(params![batch_id, metric_id, value, quality_id])?;
    Ok(())
}

fn resolve_batch_id(conn: &Connection, session_id: &str, timestamp_utc: &str) -> anyhow::Result<i64> {
    conn.prepare_cached("INSERT OR IGNORE INTO sample_batches(session_id, timestamp_utc) VALUES (?1, ?2)")?
        .execute([session_id, timestamp_utc])?;
    Ok(conn
        .prepare_cached("SELECT id FROM sample_batches WHERE session_id = ?1 AND timestamp_utc = ?2")?
        .query_row([session_id, timestamp_utc], |row| row.get(0))?)
}

fn resolve_label_id(conn: &Connection, name: &str) -> anyhow::Result<i64> {
    conn.prepare_cached("INSERT OR IGNORE INTO labels(name) VALUES (?1)")?.execute([name])?;
    Ok(conn
        .prepare_cached("SELECT id FROM labels WHERE name = ?1")?
        .query_row([name], |row| row.get(0))?)
}
pub fn insert_process_sample(
    conn: &Connection,
    session_id: &str,
    timestamp_utc: &str,
    process_name: &str,
    pid: u32,
    exe_path: Option<&str>,
    parent_pid: Option<u32>,
    has_window: Option<bool>,
    cpu_percent: f64,
    rss_bytes: u64,
    sample_reason: &str,
) -> anyhow::Result<()> {
    insert_process_sample_with_app_group(
        conn,
        session_id,
        timestamp_utc,
        process_name,
        pid,
        exe_path,
        parent_pid,
        has_window,
        cpu_percent,
        rss_bytes,
        sample_reason,
        None,
        None,
    )
}

pub fn insert_process_sample_with_app_group(
    conn: &Connection,
    session_id: &str,
    timestamp_utc: &str,
    process_name: &str,
    pid: u32,
    exe_path: Option<&str>,
    parent_pid: Option<u32>,
    has_window: Option<bool>,
    cpu_percent: f64,
    rss_bytes: u64,
    sample_reason: &str,
    app_group_key: Option<&str>,
    app_group_label: Option<&str>,
) -> anyhow::Result<()> {
    insert_app_sample(
        conn,
        session_id,
        timestamp_utc,
        &AppSample {
            process_name: process_name.to_string(),
            pid,
            exe_path: exe_path.map(str::to_string),
            parent_pid,
            has_window,
            cpu_percent,
            rss_bytes,
            sample_reason: sample_reason.to_string(),
            app_group_key: app_group_key.map(str::to_string),
            app_group_label: app_group_label.map(str::to_string),
            process_count: None,
            gpu_percent: None,
            gpu_engine: None,
            gpu_memory_bytes: None,
        },
    )
}

pub fn insert_app_sample(
    conn: &Connection,
    session_id: &str,
    timestamp_utc: &str,
    sample: &AppSample,
) -> anyhow::Result<()> {
    let batch_id = resolve_batch_id(conn, session_id, timestamp_utc)?;
    let reason_id = resolve_label_id(conn, &sample.sample_reason)?;
    let gpu_engine_id =
        sample.gpu_engine.as_deref().map(|engine| resolve_label_id(conn, engine)).transpose()?;
    let identity = params![
        sample.process_name,
        sample.pid,
        sample.exe_path,
        sample.parent_pid,
        sample.app_group_key,
        sample.app_group_label
    ];
    let existing_id = conn
        .prepare_cached(
            "SELECT id FROM processes
             WHERE process_name = ?1 AND pid = ?2 AND exe_path IS ?3 AND parent_pid IS ?4
               AND app_group_key IS ?5 AND app_group_label IS ?6",
        )?
        .query_row(identity, |row| row.get::<_, i64>(0))
        .optional()?;
    let process_id = match existing_id {
        Some(process_id) => process_id,
        None => {
            conn.prepare_cached(
                "INSERT INTO processes(process_name, pid, exe_path, parent_pid, app_group_key, app_group_label)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(identity)?;
            conn.last_insert_rowid()
        }
    };

    conn.prepare_cached(
        "INSERT INTO process_values(batch_id, process_id, occurrence, has_window, cpu_percent, rss_bytes, reason_id, process_count,
                                    gpu_percent, gpu_engine_id, gpu_memory_bytes)
         SELECT ?1, ?2, COALESCE(MAX(occurrence) + 1, 0), ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10
         FROM process_values WHERE batch_id = ?1 AND process_id = ?2",
    )?
    .execute(params![
        batch_id,
        process_id,
        sample.has_window,
        sample.cpu_percent,
        sample.rss_bytes,
        reason_id,
        sample.process_count,
        sample.gpu_percent,
        gpu_engine_id,
        sample.gpu_memory_bytes
    ])?;
    Ok(())
}
pub fn mark_session_ended(
    conn: &Connection,
    session_id: &str,
    ended_at_utc: &str,
    end_reason: &str,
) -> anyhow::Result<()> {
    conn.execute(
        "UPDATE sessions
         SET ended_at_utc = ?2,
             end_reason = ?3
         WHERE session_id = ?1",
        params![session_id, ended_at_utc, end_reason],
    )?;
    Ok(())
}

/// 异常中断的录制以最后一次采样或事件的时间作为结束时间。
pub fn recover_incomplete_sessions(conn: &Connection) -> anyhow::Result<usize> {
    let updated = conn.execute(
        "UPDATE sessions
         SET end_reason = 'recovered_after_crash',
             ended_at_utc = MAX(
               started_at_utc,
               COALESCE((SELECT MAX(timestamp_utc) FROM sample_batches
                         WHERE session_id = sessions.session_id), ''),
               COALESCE((SELECT MAX(timestamp_utc) FROM events
                         WHERE session_id = sessions.session_id), ''))
         WHERE ended_at_utc IS NULL AND session_id != ?1",
        [LIVE_SESSION_ID],
    )?;
    Ok(updated)
}

/// 删除一次录制的全部数据并归还磁盘空间，录制不存在时返回 `false`。
pub fn delete_session(conn: &Connection, session_id: &str) -> anyhow::Result<bool> {
    let transaction = conn.unchecked_transaction()?;
    for table in ["telemetry_values", "process_values"] {
        transaction.execute(
            &format!(
                "DELETE FROM {table} WHERE batch_id IN (SELECT id FROM sample_batches WHERE session_id = ?1)"
            ),
            [session_id],
        )?;
    }
    for table in [
        "sample_batches",
        "events",
        "session_cpu_cores",
        "hardware_errors",
        "session_tuning_profiles",
    ] {
        transaction.execute(&format!("DELETE FROM {table} WHERE session_id = ?1"), [session_id])?;
    }
    transaction.execute(
        "DELETE FROM processes WHERE id NOT IN (SELECT process_id FROM process_values)",
        [],
    )?;
    let deleted = transaction.execute("DELETE FROM sessions WHERE session_id = ?1", [session_id])? > 0;
    transaction.commit()?;

    let mut reclaim = conn.prepare("PRAGMA incremental_vacuum")?;
    let mut rows = reclaim.query([])?;
    while rows.next()?.is_some() {}
    Ok(deleted)
}

pub fn delete_sessions_ended_before(conn: &Connection, cutoff_utc: &str) -> anyhow::Result<usize> {
    let session_ids = conn
        .prepare("SELECT session_id FROM sessions WHERE ended_at_utc < ?1")?
        .query_map([cutoff_utc], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for session_id in &session_ids {
        delete_session(conn, session_id)?;
    }
    Ok(session_ids.len())
}
pub fn list_sessions(conn: &Connection) -> anyhow::Result<Vec<pcuc_contracts::SessionSummary>> {
    let mut statement = conn.prepare(
        "SELECT session_id, started_at_utc, ended_at_utc, probe_status, end_reason
         FROM sessions
         WHERE session_id != ?1
         ORDER BY started_at_utc DESC",
    )?;

    let sessions = statement
        .query_map([LIVE_SESSION_ID], |row| {
            Ok(make_session_summary(
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    Ok(sessions)
}

pub fn load_session_summary(
    conn: &Connection,
    session_id: &str,
) -> anyhow::Result<Option<pcuc_contracts::SessionSummary>> {
    let session = conn
        .query_row(
            "SELECT session_id, started_at_utc, ended_at_utc, probe_status, end_reason
             FROM sessions
             WHERE session_id = ?1",
            params![session_id],
            |row| {
                Ok(make_session_summary(
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;

    Ok(session)
}

pub fn load_session_timeline(conn: &Connection, session_id: &str) -> anyhow::Result<Option<SessionTimeline>> {
    let Some(timeline) = load_session_events(conn, session_id, &ReviewTimeRange::default())? else {
        return Ok(None);
    };
    Ok(Some(SessionTimeline {
        telemetry: load_telemetry_samples(conn, session_id, None, None)?,
        ..timeline
    }))
}

/// 只读取会话信息和事件，`telemetry` 留空，由调用方按需加载。
fn load_session_events(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<Option<SessionTimeline>> {
    let Some(session) = load_session_summary(conn, session_id)? else {
        return Ok(None);
    };
    let events = if session_id == LIVE_SESSION_ID {
        load_live_events(conn, range)?
    } else {
        query_events(
            conn,
            "session_id = ?1
             -- 隐藏窗口的软件抢到前台不算切换；只有按软件合计的新录制才有可靠的窗口信息。
             AND NOT (event_type = 'ForegroundWindowChanged' AND process_name IN (
               SELECT process_name FROM process_samples
               WHERE session_id = ?1 AND process_count IS NOT NULL
               GROUP BY process_name HAVING MAX(has_window) = 0))",
            params![session_id],
        )?
    };

    Ok(Some(SessionTimeline {
        session_id: session.session_id,
        probe_status: session.probe_status,
        end_reason: session.end_reason,
        events,
        telemetry: vec![],
    }))
}

/// 实时数据会频繁刷新，只读取所选时间段，以及开始前最后一次前台切换。
fn load_live_events(conn: &Connection, range: &ReviewTimeRange) -> anyhow::Result<Vec<EventRecord>> {
    let start_at_utc = range.start_at_utc.as_deref().unwrap_or("");
    let end_at_utc = range.end_at_utc.as_deref().unwrap_or("9999-12-31T23:59:59Z");
    let mut events = query_events(
        conn,
        "id = (SELECT id FROM events
               WHERE session_id = ?1 AND timestamp_utc < ?2 AND event_type = 'ForegroundWindowChanged'
               ORDER BY timestamp_utc DESC, id DESC LIMIT 1)",
        params![LIVE_SESSION_ID, start_at_utc],
    )?;
    events.extend(query_events(
        conn,
        "session_id = ?1 AND timestamp_utc >= ?2 AND timestamp_utc <= ?3",
        params![LIVE_SESSION_ID, start_at_utc, end_at_utc],
    )?);
    Ok(events)
}

fn query_events(
    conn: &Connection,
    condition: &str,
    parameters: &[&dyn rusqlite::ToSql],
) -> anyhow::Result<Vec<EventRecord>> {
    let mut statement = conn.prepare(&format!(
        "SELECT timestamp_utc, event_type, process_name, pid, details
         FROM events
         WHERE {condition}
         ORDER BY timestamp_utc ASC, id ASC"
    ))?;
    let events = statement
        .query_map(parameters, |row| {
            Ok(EventRecord {
                timestamp_utc: row.get(0)?,
                event_type: parse_event_type(&row.get::<_, String>(1)?),
                process_name: row.get(2)?,
                pid: row.get(3)?,
                details: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(events)
}

/// 没有加载全部采样时，用最后一次采样时间补齐会话的结束边界。
fn load_bounded_session(
    conn: &Connection,
    session_id: &str,
) -> anyhow::Result<Option<pcuc_contracts::SessionSummary>> {
    let Some(mut session) = load_session_summary(conn, session_id)? else {
        return Ok(None);
    };
    let last_sample_at_utc = conn.query_row(
        "SELECT MAX(timestamp_utc) FROM sample_batches WHERE session_id = ?1",
        [session_id],
        |row| row.get::<_, Option<String>>(0),
    )?;
    session.ended_at_utc = session.ended_at_utc.max(last_sample_at_utc);
    Ok(Some(session))
}
pub fn load_telemetry_samples(
    conn: &Connection,
    session_id: &str,
    start_at_utc: Option<&str>,
    end_at_utc: Option<&str>,
) -> anyhow::Result<Vec<PersistedTelemetrySample>> {
    load_telemetry_samples_from_table(conn, session_id, start_at_utc, end_at_utc)
}

pub fn load_process_samples(
    conn: &Connection,
    session_id: &str,
    start_at_utc: Option<&str>,
    end_at_utc: Option<&str>,
) -> anyhow::Result<Vec<PersistedProcessSample>> {
    load_process_samples_from_table(conn, "process_samples", session_id, start_at_utc, end_at_utc)
}

pub fn load_review_overview(conn: &Connection, session_id: &str) -> anyhow::Result<Option<ReviewOverview>> {
    let Some(session) = load_session_summary(conn, session_id)? else {
        return Ok(None);
    };
    let Some(bounded_session) = load_bounded_session(conn, session_id)? else {
        return Ok(None);
    };
    let Some(timeline) = load_session_events(conn, session_id, &ReviewTimeRange::default())? else {
        return Ok(None);
    };
    let metrics = load_metric_series(conn, session_id, &ReviewTimeRange::default(), &MetricFilter::default())?;

    Ok(Some(assemble_review_overview(&session, &bounded_session, &timeline, &metrics)))
}

pub fn load_review_window(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
    filter: &MetricFilter,
    max_points: usize,
) -> anyhow::Result<Option<ReviewWindow>> {
    let Some(session) = load_bounded_session(conn, session_id)? else {
        return Ok(None);
    };
    let Some(timeline) = load_session_events(conn, session_id, range)? else {
        return Ok(None);
    };
    let metrics = load_metric_series(conn, session_id, range, filter)?;

    let mut window = assemble_review_window(&session, &timeline, range, &metrics, max_points);
    for span in &mut window.anomaly_spans {
        let sample_range = usage_sample_range(span);
        let samples = load_process_samples(
            conn,
            session_id,
            sample_range.start_at_utc.as_deref(),
            sample_range.end_at_utc.as_deref(),
        )?;
        span.usage_increases = find_usage_increases(span, &samples);
    }
    Ok(Some(window))
}

/// 时间段的起止，以及期间的前台软件。
pub fn load_session_activity(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<Option<(ReviewTimeBounds, Vec<ForegroundActivity>)>> {
    let Some(session) = load_bounded_session(conn, session_id)? else {
        return Ok(None);
    };
    let Some(timeline) = load_session_events(conn, session_id, range)? else {
        return Ok(None);
    };
    Ok(Some(summarize_session_activity(&session, &timeline, range)))
}

pub fn load_app_lane_collection(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<Option<AppLaneCollection>> {
    let Some(session) = load_bounded_session(conn, session_id)? else {
        return Ok(None);
    };
    let Some(timeline) = load_session_events(conn, session_id, range)? else {
        return Ok(None);
    };
    let process_samples = load_process_samples(
        conn,
        session_id,
        range.start_at_utc.as_deref(),
        range.end_at_utc.as_deref(),
    )?;

    Ok(Some(build_app_lane_collection(
        &session,
        &timeline,
        &process_samples,
        range,
    )))
}

pub fn load_ranking_panel(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<Option<RankingPanel>> {
    let Some(session) = load_bounded_session(conn, session_id)? else {
        return Ok(None);
    };
    let Some(mut timeline) = load_session_events(conn, session_id, range)? else {
        return Ok(None);
    };
    timeline.telemetry = load_telemetry_samples_for_keys(
        conn,
        session_id,
        range,
        &[CPU_TEMPERATURE_KEYS.as_slice(), &[GPU_TEMPERATURE_KEY]].concat(),
    )?;
    let process_samples = load_process_samples(
        conn,
        session_id,
        range.start_at_utc.as_deref(),
        range.end_at_utc.as_deref(),
    )?;

    Ok(Some(build_ranking_panel(
        &session,
        &timeline,
        &process_samples,
        range,
    )))
}

fn load_telemetry_samples_for_keys(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
    keys: &[&str],
) -> anyhow::Result<Vec<PersistedTelemetrySample>> {
    let mut samples = Vec::new();
    let mut statement = conn.prepare(
        "SELECT timestamp_utc, key, value, unit, quality_flag
         FROM telemetry
         WHERE session_id = ?1 AND timestamp_utc >= ?2 AND timestamp_utc <= ?3 AND key = ?4
         ORDER BY timestamp_utc ASC",
    )?;
    for key in keys {
        let rows = statement.query_map(
            params![
                session_id,
                range.start_at_utc.as_deref().unwrap_or(""),
                range.end_at_utc.as_deref().unwrap_or("9999-12-31T23:59:59Z"),
                key
            ],
            |row| {
                Ok(PersistedTelemetrySample {
                    timestamp_utc: row.get(0)?,
                    key: row.get(1)?,
                    value: row.get(2)?,
                    unit: row.get(3)?,
                    quality_flag: row.get(4)?,
                })
            },
        )?;
        for sample in rows {
            samples.push(sample?);
        }
    }
    Ok(samples)
}

fn load_telemetry_samples_from_table(
    conn: &Connection,
    session_id: &str,
    start_at_utc: Option<&str>,
    end_at_utc: Option<&str>,
) -> anyhow::Result<Vec<PersistedTelemetrySample>> {
    let start_at_utc = start_at_utc.unwrap_or("");
    let end_at_utc = end_at_utc.unwrap_or("9999-12-31T23:59:59Z");
    let mut statement = conn.prepare(
        "SELECT timestamp_utc, key, value, unit, quality_flag
         FROM telemetry
         WHERE session_id = ?1
           AND timestamp_utc >= ?2
           AND timestamp_utc <= ?3
         ORDER BY timestamp_utc ASC, id ASC",
    )?;
    let telemetry = statement
        .query_map(params![session_id, start_at_utc, end_at_utc], |row| {
            Ok(PersistedTelemetrySample {
                timestamp_utc: row.get(0)?,
                key: row.get(1)?,
                value: row.get(2)?,
                unit: row.get(3)?,
                quality_flag: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    Ok(telemetry)
}

fn load_process_samples_from_table(
    conn: &Connection,
    table: &str,
    session_id: &str,
    start_at_utc: Option<&str>,
    end_at_utc: Option<&str>,
) -> anyhow::Result<Vec<PersistedProcessSample>> {
    if !table_exists(conn, table)? {
        return Ok(vec![]);
    }

    let start_at_utc = start_at_utc.unwrap_or("");
    let end_at_utc = end_at_utc.unwrap_or("9999-12-31T23:59:59Z");
    let sql = format!(
        "SELECT timestamp_utc, process_name, pid, exe_path, parent_pid, has_window, cpu_percent, rss_bytes, sample_reason, {app_group_key}, {app_group_label}, {process_count}, {gpu_columns}
         FROM {table}
         WHERE session_id = ?1
           AND timestamp_utc >= ?2
           AND timestamp_utc <= ?3
         ORDER BY timestamp_utc ASC, id ASC"
        ,
        app_group_key = if column_exists(conn, table, "app_group_key")? {
            "app_group_key"
        } else {
            "NULL AS app_group_key"
        },
        app_group_label = if column_exists(conn, table, "app_group_label")? {
            "app_group_label"
        } else {
            "NULL AS app_group_label"
        },
        process_count = if column_exists(conn, table, "process_count")? {
            "process_count"
        } else {
            "NULL AS process_count"
        },
        gpu_columns = if column_exists(conn, table, "gpu_percent")? {
            "gpu_percent, gpu_engine, gpu_memory_bytes"
        } else {
            "NULL AS gpu_percent, NULL AS gpu_engine, NULL AS gpu_memory_bytes"
        }
    );
    let mut statement = conn.prepare(&sql)?;
    let samples = statement
        .query_map(params![session_id, start_at_utc, end_at_utc], |row| {
            Ok(PersistedProcessSample {
                timestamp_utc: row.get(0)?,
                process_name: row.get(1)?,
                pid: row.get(2)?,
                exe_path: row.get(3)?,
                parent_pid: row.get(4)?,
                has_window: row.get(5)?,
                cpu_percent: row.get(6)?,
                rss_bytes: row.get(7)?,
                sample_reason: row.get(8)?,
                app_group_key: row.get(9)?,
                app_group_label: row.get(10)?,
                process_count: row.get(11)?,
                gpu_percent: row.get(12)?,
                gpu_engine: row.get(13)?,
                gpu_memory_bytes: row.get(14)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    Ok(samples)
}

fn table_exists(conn: &Connection, table: &str) -> anyhow::Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type IN ('table', 'view') AND name = ?1)",
        [table],
        |row| row.get(0),
    )?)
}
