use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

const INIT_MIGRATION: &str = include_str!("../migrations/0001_init.sql");

pub fn open_database(path: &Path) -> anyhow::Result<Connection> {
    let conn = Connection::open(path)?;
    configure_connection(&conn, false)?;
    conn.execute_batch(INIT_MIGRATION)?;
    ensure_session_columns(&conn)?;
    ensure_raw_tables(&conn)?;
    migrate_legacy_raw_tables(&conn)?;
    Ok(conn)
}

pub fn open_existing_database(path: &Path) -> anyhow::Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    configure_connection(&conn, true)?;
    Ok(conn)
}

fn configure_connection(conn: &Connection, read_only: bool) -> anyhow::Result<()> {
    conn.busy_timeout(Duration::from_secs(5))?;

    if !read_only {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
    }

    Ok(())
}

fn ensure_session_columns(conn: &Connection) -> anyhow::Result<()> {
    ensure_column(
        conn,
        "sessions",
        "probe_status",
        "probe_status TEXT NOT NULL DEFAULT 'unknown'",
    )?;
    ensure_column(
        conn,
        "sessions",
        "end_reason",
        "end_reason TEXT NOT NULL DEFAULT 'running'",
    )?;
    Ok(())
}

fn ensure_raw_tables(conn: &Connection) -> anyhow::Result<()> {
    ensure_telemetry_table(conn)?;
    ensure_process_samples_table(conn)?;
    Ok(())
}

fn ensure_telemetry_table(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS telemetry (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          session_id TEXT NOT NULL,
          timestamp_utc TEXT NOT NULL,
          key TEXT NOT NULL,
          value REAL NOT NULL,
          unit TEXT NOT NULL,
          quality_flag TEXT NOT NULL DEFAULT 'valid'
        );
        ",
    )?;

    ensure_column(
        conn,
        "telemetry",
        "quality_flag",
        "quality_flag TEXT NOT NULL DEFAULT 'valid'",
    )?;

    Ok(())
}

fn ensure_process_samples_table(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS process_samples (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          session_id TEXT NOT NULL,
          timestamp_utc TEXT NOT NULL,
          process_name TEXT NOT NULL,
          pid INTEGER NOT NULL,
          exe_path TEXT,
          parent_pid INTEGER,
          has_window INTEGER,
          cpu_percent REAL NOT NULL,
          rss_bytes INTEGER NOT NULL,
          sample_reason TEXT NOT NULL,
          app_group_key TEXT,
          app_group_label TEXT
        );
        ",
    )?;

    ensure_column(conn, "process_samples", "exe_path", "exe_path TEXT")?;
    ensure_column(conn, "process_samples", "parent_pid", "parent_pid INTEGER")?;
    ensure_column(conn, "process_samples", "has_window", "has_window INTEGER")?;
    ensure_column(conn, "process_samples", "app_group_key", "app_group_key TEXT")?;
    ensure_column(conn, "process_samples", "app_group_label", "app_group_label TEXT")?;

    Ok(())
}

fn migrate_legacy_raw_tables(conn: &Connection) -> anyhow::Result<()> {
    migrate_legacy_telemetry_table(conn)?;
    migrate_legacy_process_samples_table(conn)?;
    Ok(())
}

fn migrate_legacy_telemetry_table(conn: &Connection) -> anyhow::Result<()> {
    if !table_exists(conn, "metric_samples")? {
        return Ok(());
    }

    ensure_column(
        conn,
        "metric_samples",
        "quality_flag",
        "quality_flag TEXT NOT NULL DEFAULT 'valid'",
    )?;

    conn.execute_batch(
        "
        INSERT INTO telemetry(session_id, timestamp_utc, key, value, unit, quality_flag)
        SELECT legacy.session_id,
               legacy.timestamp_utc,
               legacy.metric_key,
               legacy.metric_value,
               legacy.unit,
               legacy.quality_flag
        FROM metric_samples AS legacy
        WHERE NOT EXISTS (
          SELECT 1
          FROM telemetry AS current
          WHERE current.session_id = legacy.session_id
            AND current.timestamp_utc = legacy.timestamp_utc
            AND current.key = legacy.metric_key
            AND current.value = legacy.metric_value
            AND current.unit = legacy.unit
            AND current.quality_flag = legacy.quality_flag
        );

        DROP TABLE metric_samples;
        ",
    )?;

    Ok(())
}

fn migrate_legacy_process_samples_table(conn: &Connection) -> anyhow::Result<()> {
    if !table_exists(conn, "process_resource_samples")? {
        return Ok(());
    }

    ensure_column(conn, "process_resource_samples", "exe_path", "exe_path TEXT")?;
    ensure_column(conn, "process_resource_samples", "parent_pid", "parent_pid INTEGER")?;
    ensure_column(conn, "process_resource_samples", "has_window", "has_window INTEGER")?;

    conn.execute_batch(
        "
        INSERT INTO process_samples(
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
        )
        SELECT legacy.session_id,
               legacy.timestamp_utc,
               legacy.process_name,
               legacy.pid,
               legacy.exe_path,
               legacy.parent_pid,
               legacy.has_window,
               legacy.cpu_percent,
               legacy.rss_bytes,
               legacy.sample_reason,
               NULL,
               NULL
        FROM process_resource_samples AS legacy
        WHERE NOT EXISTS (
          SELECT 1
          FROM process_samples AS current
          WHERE current.session_id = legacy.session_id
            AND current.timestamp_utc = legacy.timestamp_utc
            AND current.process_name = legacy.process_name
            AND current.pid = legacy.pid
            AND current.exe_path IS legacy.exe_path
            AND current.parent_pid IS legacy.parent_pid
            AND current.has_window IS legacy.has_window
            AND current.cpu_percent = legacy.cpu_percent
            AND current.rss_bytes = legacy.rss_bytes
            AND current.sample_reason = legacy.sample_reason
        );

        DROP TABLE process_resource_samples;
        ",
    )?;

    Ok(())
}

fn ensure_column(conn: &Connection, table: &str, column: &str, definition: &str) -> anyhow::Result<()> {
    let pragma = format!("PRAGMA table_info({table})");
    let mut statement = conn.prepare(&pragma)?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    if columns.iter().any(|existing| existing == column) {
        return Ok(());
    }

    let alter = format!("ALTER TABLE {table} ADD COLUMN {definition}");
    conn.execute(&alter, [])?;
    Ok(())
}

fn table_exists(conn: &Connection, table: &str) -> anyhow::Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |row| row.get(0),
    )?)
}
