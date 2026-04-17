use std::path::Path;

use rusqlite::Connection;

const INIT_MIGRATION: &str = include_str!("../migrations/0001_init.sql");

pub fn open_database(path: &Path) -> anyhow::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(INIT_MIGRATION)?;
    ensure_session_columns(&conn)?;
    Ok(conn)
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
