use std::path::Path;

use rusqlite::Connection;

const INIT_MIGRATION: &str = include_str!("../migrations/0001_init.sql");

pub fn open_database(path: &Path) -> anyhow::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(INIT_MIGRATION)?;
    Ok(conn)
}
