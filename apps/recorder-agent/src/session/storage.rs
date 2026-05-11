use pcuc_contracts::EventRecord;
use rusqlite::{params, Connection, OptionalExtension};

use crate::session::models::{
    AppLaneCollection,
    RankingPanel,
    PersistedProcessSample,
    PersistedTelemetrySample,
    ReviewOverview,
    ReviewTimeRange,
    ReviewWindow,
    make_session_summary,
    parse_event_type,
    SessionTimeline,
};
use crate::session::review::{
    build_app_lane_collection,
    build_ranking_panel,
    build_review_overview,
    build_review_window,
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
    conn.execute(
        "INSERT INTO telemetry(session_id, timestamp_utc, key, value, unit, quality_flag)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![session_id, timestamp_utc, metric_key, metric_value, unit, quality_flag],
    )?;
    Ok(())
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
    conn.execute(
        "INSERT INTO process_samples(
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
            app_group_key,
            app_group_label
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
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
            app_group_key,
            app_group_label
        ],
    )?;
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

pub fn recover_incomplete_sessions(conn: &Connection, recovered_at_utc: &str) -> anyhow::Result<usize> {
    let updated = conn.execute(
        "UPDATE sessions
         SET ended_at_utc = ?1,
             end_reason = 'recovered_after_crash'
         WHERE ended_at_utc IS NULL",
        params![recovered_at_utc],
    )?;
    Ok(updated)
}

pub fn list_sessions(conn: &Connection) -> anyhow::Result<Vec<pcuc_contracts::SessionSummary>> {
    let mut statement = conn.prepare(
        "SELECT session_id, started_at_utc, ended_at_utc, probe_status, end_reason
         FROM sessions
         ORDER BY started_at_utc DESC",
    )?;

    let sessions = statement
        .query_map([], |row| {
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
    let session_row = conn
        .query_row(
            "SELECT session_id, probe_status, end_reason
             FROM sessions
             WHERE session_id = ?1",
            params![session_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;

    let Some((session_id, probe_status, end_reason)) = session_row else {
        return Ok(None);
    };

    let mut event_statement = conn.prepare(
        "SELECT timestamp_utc, event_type, process_name, pid, details
         FROM events
         WHERE session_id = ?1
         ORDER BY timestamp_utc ASC, id ASC",
    )?;
    let events = event_statement
        .query_map(params![session_id], |row| {
            Ok(EventRecord {
                timestamp_utc: row.get(0)?,
                event_type: parse_event_type(&row.get::<_, String>(1)?),
                process_name: row.get(2)?,
                pid: row.get(3)?,
                details: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let telemetry = load_telemetry_samples(conn, &session_id, None, None)?;

    Ok(Some(SessionTimeline {
        session_id,
        probe_status,
        end_reason,
        events,
        telemetry,
    }))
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
    let Some(timeline) = load_session_timeline(conn, session_id)? else {
        return Ok(None);
    };

    Ok(Some(build_review_overview(&session, &timeline)))
}

pub fn load_review_window(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<Option<ReviewWindow>> {
    let Some(session) = load_session_summary(conn, session_id)? else {
        return Ok(None);
    };
    let Some(timeline) = load_session_timeline(conn, session_id)? else {
        return Ok(None);
    };

    Ok(Some(build_review_window(&session, &timeline, range)))
}

pub fn load_app_lane_collection(
    conn: &Connection,
    session_id: &str,
    range: &ReviewTimeRange,
) -> anyhow::Result<Option<AppLaneCollection>> {
    let Some(session) = load_session_summary(conn, session_id)? else {
        return Ok(None);
    };
    let Some(timeline) = load_session_timeline(conn, session_id)? else {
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
    let Some(session) = load_session_summary(conn, session_id)? else {
        return Ok(None);
    };
    let Some(timeline) = load_session_timeline(conn, session_id)? else {
        return Ok(None);
    };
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
        "SELECT timestamp_utc, process_name, pid, exe_path, parent_pid, has_window, cpu_percent, rss_bytes, sample_reason, {app_group_key}, {app_group_label}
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
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    Ok(samples)
}

fn table_exists(conn: &Connection, table: &str) -> anyhow::Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |row| row.get(0),
    )?)
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> anyhow::Result<bool> {
    let pragma = format!("PRAGMA table_info({table})");
    let mut statement = conn.prepare(&pragma)?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    Ok(columns.iter().any(|existing| existing == column))
}
