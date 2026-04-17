use pcuc_contracts::EventRecord;
use rusqlite::{params, Connection, OptionalExtension};

use crate::session::models::{
    make_session_summary,
    parse_event_type,
    PersistedMetricSample,
    SessionTimeline,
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

pub fn insert_metric_sample(
    conn: &Connection,
    session_id: &str,
    timestamp_utc: &str,
    metric_key: &str,
    metric_value: f64,
    unit: &str,
    quality_flag: &str,
) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO metric_samples(session_id, timestamp_utc, metric_key, metric_value, unit, quality_flag)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![session_id, timestamp_utc, metric_key, metric_value, unit, quality_flag],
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

    let mut metric_statement = conn.prepare(
        "SELECT timestamp_utc, metric_key, metric_value, unit, quality_flag
         FROM metric_samples
         WHERE session_id = ?1
         ORDER BY timestamp_utc ASC, id ASC",
    )?;
    let metric_samples = metric_statement
        .query_map(params![session_id], |row| {
            Ok(PersistedMetricSample {
                timestamp_utc: row.get(0)?,
                metric_key: row.get(1)?,
                metric_value: row.get(2)?,
                unit: row.get(3)?,
                quality_flag: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    Ok(Some(SessionTimeline {
        session_id,
        probe_status,
        end_reason,
        events,
        metric_samples,
    }))
}
