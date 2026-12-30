use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use rusqlite::{Connection, OpenFlags};

use crate::support::logging::{log_info, log_warn};

const INIT_MIGRATION: &str = include_str!("../migrations/0001_init.sql");
const COMPACT_SAMPLES_MIGRATION: &str = include_str!("../migrations/0002_compact_samples.sql");
const COPY_LEGACY_SAMPLES: &str = include_str!("../migrations/0002_copy_legacy_samples.sql");
const SCHEMA_VERSION: i64 = 5;
/// 版本 2 之后陆续增加的列；旧数据中保持为空。
const ADDED_PROCESS_COLUMNS: [(&str, &str); 4] = [
    ("process_count", "INTEGER"),
    ("gpu_percent", "REAL"),
    ("gpu_engine_id", "INTEGER"),
    ("gpu_memory_bytes", "INTEGER"),
];
const LEGACY_SAMPLE_TABLES: [&str; 4] =
    ["telemetry", "process_samples", "metric_samples", "process_resource_samples"];

pub fn open_database(path: &Path) -> anyhow::Result<Connection> {
    let conn = Connection::open(path)?;
    let is_new = conn.query_row("PRAGMA page_count", [], |row| row.get::<_, i64>(0))? == 0;
    if is_new {
        // 必须在建表之前设置，删除录制后才能归还磁盘空间。
        conn.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
    }
    configure_connection(&conn, false)?;

    let version = conn.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?;
    if version > SCHEMA_VERSION {
        anyhow::bail!("database version {version} is newer than the supported {SCHEMA_VERSION}; please update PCUC");
    }

    let mut legacy_tables = Vec::new();
    for table in LEGACY_SAMPLE_TABLES {
        if table_exists(&conn, table)? {
            legacy_tables.push(table);
        }
    }
    if legacy_tables.is_empty() {
        let transaction = conn.unchecked_transaction()?;
        create_current_schema(&transaction)?;
        transaction.commit()?;
    } else {
        migrate_to_compact_samples(&conn, path, &legacy_tables)?;
    }

    Ok(conn)
}

fn create_current_schema(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(INIT_MIGRATION)?;
    ensure_session_columns(conn)?;
    ensure_column(conn, "session_cpu_cores", "core_type", "core_type TEXT")?;
    conn.execute_batch(COMPACT_SAMPLES_MIGRATION)?;
    let mut has_new_columns = false;
    for (column, column_type) in ADDED_PROCESS_COLUMNS {
        if !column_exists(conn, "process_values", column)? {
            conn.execute(&format!("ALTER TABLE process_values ADD COLUMN {column} {column_type}"), [])?;
            has_new_columns = true;
        }
    }
    if has_new_columns {
        // 视图需要重建才能包含新列。
        conn.execute_batch("DROP VIEW process_samples;")?;
        conn.execute_batch(COMPACT_SAMPLES_MIGRATION)?;
    }
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

/// 先完整备份，再在单个事务里转换；行数对不上时整体回滚，原数据不变。
fn migrate_to_compact_samples(
    conn: &Connection,
    path: &Path,
    legacy_tables: &[&str],
) -> anyhow::Result<()> {
    let mut has_rows = false;
    for table in legacy_tables {
        has_rows |= conn.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {table})"), [], |row| {
            row.get::<_, bool>(0)
        })?;
    }
    if has_rows {
        let backup_path = available_backup_path(path);
        conn.execute("VACUUM INTO ?1", [backup_path.to_string_lossy()])
            .context("backup before the database upgrade failed; nothing was changed")?;
        log_info("db", &format!("database backed up before the upgrade: {}", backup_path.display()));
    }

    let transaction = conn.unchecked_transaction()?;
    transaction.execute_batch(INIT_MIGRATION)?;
    ensure_session_columns(&transaction)?;
    ensure_raw_tables(&transaction)?;
    migrate_legacy_raw_tables(&transaction)?;
    transaction.execute_batch(
        "ALTER TABLE telemetry RENAME TO legacy_telemetry;
         ALTER TABLE process_samples RENAME TO legacy_process_samples;",
    )?;
    create_current_schema(&transaction)?;
    transaction.execute_batch(COPY_LEGACY_SAMPLES)?;
    verify_row_count(&transaction, "legacy_telemetry", "telemetry")?;
    verify_row_count(&transaction, "legacy_process_samples", "process_samples")?;
    transaction.execute_batch("DROP TABLE legacy_telemetry; DROP TABLE legacy_process_samples;")?;
    transaction.commit()?;

    let compacted = conn
        .pragma_update(None, "auto_vacuum", "INCREMENTAL")
        .and_then(|_| conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);"));
    if let Err(error) = compacted {
        log_warn("db", &format!("database upgraded, but freeing disk space failed: {error}"));
    }
    Ok(())
}

fn verify_row_count(conn: &Connection, legacy: &str, current: &str) -> anyhow::Result<()> {
    let count = |name: &str| {
        conn.query_row(&format!("SELECT COUNT(*) FROM {name}"), [], |row| row.get::<_, i64>(0))
    };
    let (expected, actual) = (count(legacy)?, count(current)?);
    if expected != actual {
        anyhow::bail!("database upgrade check failed ({current}: {actual}/{expected}); rolled back");
    }
    Ok(())
}

fn available_backup_path(path: &Path) -> PathBuf {
    let candidate = |suffix: String| PathBuf::from(format!("{}.v1-backup{suffix}", path.display()));
    (1..)
        .map(|index| candidate(if index == 1 { String::new() } else { format!("-{index}") }))
        .find(|candidate| !candidate.exists())
        .expect("an unused backup name exists")
}
pub fn open_existing_database(path: &Path) -> anyhow::Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    configure_connection(&conn, true)?;
    Ok(conn)
}

/// 供 API 写入已有数据库，不创建文件也不执行迁移。
pub fn open_existing_database_for_write(path: &Path) -> anyhow::Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    configure_connection(&conn, false)?;
    Ok(conn)
}

fn configure_connection(conn: &Connection, read_only: bool) -> anyhow::Result<()> {
    // 保存较长的录制时会占用写锁几秒，采集需要等它完成。
    conn.busy_timeout(Duration::from_secs(30))?;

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
    if !column_exists(conn, table, column)? {
        conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {definition}"), [])?;
    }
    Ok(())
}

pub fn column_exists(conn: &Connection, table: &str, column: &str) -> anyhow::Result<bool> {
    let mut statement = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(columns.iter().any(|existing| existing == column))
}
fn table_exists(conn: &Connection, table: &str) -> anyhow::Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |row| row.get(0),
    )?)
}
