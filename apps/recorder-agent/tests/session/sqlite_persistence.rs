use recorder_agent::db::open_database;
use recorder_agent::events::process_watcher::AppSample;
use recorder_agent::session::storage::{
    insert_app_sample,
    insert_event,
    insert_process_sample,
    insert_process_sample_with_app_group,
    delete_session,
    delete_sessions_ended_before,
    insert_telemetry_sample,
    insert_session,
    list_sessions,
    load_process_samples,
    load_review_window,
    load_telemetry_samples,
    load_session_timeline,
    mark_session_ended,
    recover_incomplete_sessions,
    update_session_probe_status,
};
use recorder_agent::session::{metric_series::MetricFilter, models::ReviewTimeRange};
use rusqlite::Connection;
use serde_json::Value;
use tempfile::{tempdir, NamedTempFile};

#[test]
fn persists_session_event_and_telemetry_sample() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "notepad.exe",
        1234,
        "manual launch",
    )
    .unwrap();
    insert_telemetry_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "cpu.package.temp",
        67.5,
        "C",
        "valid",
    )
    .unwrap();
}

#[test]
fn persists_telemetry_row() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_telemetry_sample(&conn, "session-1", "2026-04-16T20:00:01Z", "cpu.package.temp", 67.5, "C", "valid").unwrap();

    let telemetry_row = conn
        .query_row(
            "SELECT key, value, unit, quality_flag
             FROM telemetry
             WHERE session_id = ?1",
            ["session-1"],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, f64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            },
        )
        .unwrap();

    assert_eq!(telemetry_row.0, "cpu.package.temp");
    assert_eq!(telemetry_row.1, 67.5);
    assert_eq!(telemetry_row.2, "C");
    assert_eq!(telemetry_row.3, "valid");
}

#[test]
fn loads_telemetry_samples_from_telemetry_table_when_present() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_telemetry_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "cpu.package.temp",
        67.5,
        "C",
        "valid",
    )
    .unwrap();

    let telemetry = load_telemetry_samples(&conn, "session-1", None, None).unwrap();

    assert_eq!(telemetry.len(), 1);
    assert_eq!(telemetry[0].key, "cpu.package.temp");
    assert_eq!(telemetry[0].value, 67.5);
    assert_eq!(telemetry[0].quality_flag, "valid");
}

#[test]
fn migrates_legacy_telemetry_table_into_current_schema() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("legacy.db");
    let legacy = Connection::open(&path).unwrap();
    legacy
        .execute_batch(
            "
            CREATE TABLE sessions (
              session_id TEXT PRIMARY KEY,
              started_at_utc TEXT NOT NULL,
              ended_at_utc TEXT
            );

            CREATE TABLE events (
              id INTEGER PRIMARY KEY AUTOINCREMENT,
              session_id TEXT NOT NULL,
              timestamp_utc TEXT NOT NULL,
              event_type TEXT NOT NULL,
              process_name TEXT NOT NULL,
              pid INTEGER NOT NULL,
              details TEXT NOT NULL
            );

            CREATE TABLE metric_samples (
              id INTEGER PRIMARY KEY AUTOINCREMENT,
              session_id TEXT NOT NULL,
              timestamp_utc TEXT NOT NULL,
              metric_key TEXT NOT NULL,
              metric_value REAL NOT NULL,
              unit TEXT NOT NULL,
              quality_flag TEXT NOT NULL DEFAULT 'valid'
            );

            INSERT INTO sessions(session_id, started_at_utc, ended_at_utc)
            VALUES ('session-1', '2026-04-16T20:00:00Z', '2026-04-16T20:05:00Z');

            INSERT INTO metric_samples(session_id, timestamp_utc, metric_key, metric_value, unit, quality_flag)
            VALUES ('session-1', '2026-04-16T20:00:01Z', 'cpu.package.temp', 67.5, 'C', 'fallback');
            ",
        )
        .unwrap();
    drop(legacy);

    let conn = open_database(&path).unwrap();

    let telemetry = load_telemetry_samples(&conn, "session-1", None, None).unwrap();
    let legacy_table_exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'metric_samples')",
            [],
            |row| row.get(0),
        )
        .unwrap();

    assert_eq!(telemetry.len(), 1);
    assert_eq!(telemetry[0].key, "cpu.package.temp");
    assert_eq!(telemetry[0].value, 67.5);
    assert_eq!(telemetry[0].quality_flag, "fallback");
    assert!(!legacy_table_exists);
}

#[test]
fn loads_session_timeline_by_session_id() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "notepad.exe",
        1234,
        "manual launch",
    )
    .unwrap();
    insert_telemetry_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "cpu.package.temp",
        67.5,
        "C",
        "fallback",
    )
    .unwrap();

    let sessions = list_sessions(&conn).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].session_id, "session-1");

    let timeline = load_session_timeline(&conn, "session-1").unwrap().unwrap();
    assert_eq!(timeline.events.len(), 1);
    assert_eq!(timeline.events[0].process_name, "notepad.exe");
    assert_eq!(timeline.telemetry.len(), 1);
    assert_eq!(timeline.telemetry[0].key, "cpu.package.temp");
    assert_eq!(timeline.telemetry[0].quality_flag, "fallback");
}

#[test]
fn loads_session_timeline_from_telemetry_table_when_present() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_telemetry_sample(&conn, "session-1", "2026-04-16T20:00:01Z", "cpu.package.temp", 67.5, "C", "valid").unwrap();

    let timeline = load_session_timeline(&conn, "session-1").unwrap().unwrap();

    assert_eq!(timeline.telemetry.len(), 1);
    assert_eq!(timeline.telemetry[0].key, "cpu.package.temp");
    assert_eq!(timeline.telemetry[0].quality_flag, "valid");
}

#[test]
fn persists_and_loads_process_samples() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "R23.exe",
        1001,
        Some("C:/Bench/R23.exe"),
        Some(500),
        Some(true),
        72.4,
        536_870_912,
        "top_cpu",
    )
    .unwrap();

    let samples = load_process_samples(&conn, "session-1", Some("2026-04-16T20:00:00Z"), Some("2026-04-16T20:01:00Z")).unwrap();

    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].process_name, "R23.exe");
    assert_eq!(samples[0].pid, 1001);
    assert_eq!(samples[0].cpu_percent, 72.4);
    assert_eq!(samples[0].rss_bytes, 536_870_912);
    assert_eq!(samples[0].sample_reason, "top_cpu");

    let payload: Value = serde_json::to_value(&samples[0]).unwrap();
    assert_eq!(payload["exe_path"], "C:/Bench/R23.exe");
    assert_eq!(payload["parent_pid"], 500);
    assert_eq!(payload["has_window"], true);
}

#[test]
fn persists_and_loads_process_samples_with_new_api() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "R23.exe",
        1001,
        Some("C:/Bench/R23.exe"),
        Some(500),
        Some(true),
        72.4,
        536_870_912,
        "top_cpu",
    )
    .unwrap();

    let samples = load_process_samples(
        &conn,
        "session-1",
        Some("2026-04-16T20:00:00Z"),
        Some("2026-04-16T20:01:00Z"),
    )
    .unwrap();

    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].process_name, "R23.exe");
    assert_eq!(samples[0].pid, 1001);
    assert_eq!(samples[0].exe_path.as_deref(), Some("C:/Bench/R23.exe"));
    assert_eq!(samples[0].parent_pid, Some(500));
    assert_eq!(samples[0].has_window, Some(true));
    assert_eq!(samples[0].sample_reason, "top_cpu");
}

#[test]
fn persists_internal_process_app_identity_without_changing_json_shape() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample_with_app_group(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "AMPLibraryAgent.exe",
        74140,
        Some("C:/Program Files/WindowsApps/AppleInc.AppleMusicWin_1.0.0.0_x64__nzyj5cx40ttqa/AMPLibraryAgent.exe"),
        Some(2028),
        Some(false),
        74.7,
        120_586_240,
        "top_cpu,top_memory",
        Some("pfn:AppleInc.AppleMusicWin_nzyj5cx40ttqa"),
        Some("Apple Music"),
    )
    .unwrap();

    let samples = load_process_samples(
        &conn,
        "session-1",
        Some("2026-04-16T20:00:00Z"),
        Some("2026-04-16T20:01:00Z"),
    )
    .unwrap();

    assert_eq!(samples.len(), 1);
    assert_eq!(
        samples[0].app_group_key.as_deref(),
        Some("pfn:AppleInc.AppleMusicWin_nzyj5cx40ttqa")
    );
    assert_eq!(samples[0].app_group_label.as_deref(), Some("Apple Music"));

    let payload: Value = serde_json::to_value(&samples[0]).unwrap();
    assert!(payload.get("app_group_key").is_none());
    assert!(payload.get("app_group_label").is_none());
}

#[test]
fn loads_process_samples_from_process_samples_table_when_present() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample(&conn, "session-1", "2026-04-16T20:00:01Z", "R23.exe", 1001, Some("C:/Bench/R23.exe"), Some(500), Some(true), 72.4, 536_870_912, "top_cpu").unwrap();

    let samples = load_process_samples(&conn, "session-1", Some("2026-04-16T20:00:00Z"), Some("2026-04-16T20:01:00Z")).unwrap();

    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].process_name, "R23.exe");
    assert_eq!(samples[0].pid, 1001);
    assert_eq!(samples[0].exe_path.as_deref(), Some("C:/Bench/R23.exe"));
    assert_eq!(samples[0].parent_pid, Some(500));
    assert_eq!(samples[0].has_window, Some(true));
}

#[test]
fn loads_process_samples_from_old_table_without_app_identity_columns() {
    let file = NamedTempFile::new().unwrap();
    let conn = Connection::open(file.path()).unwrap();
    conn.execute_batch(
        "
        CREATE TABLE process_samples (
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
          sample_reason TEXT NOT NULL
        );
        ",
    )
    .unwrap();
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
            sample_reason
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        (
            "session-1",
            "2026-04-16T20:00:01Z",
            "R23.exe",
            1001_u32,
            Some("C:/Bench/R23.exe"),
            Some(500_u32),
            Some(true),
            72.4_f64,
            536_870_912_u64,
            "top_cpu",
        ),
    )
    .unwrap();

    let samples = load_process_samples(&conn, "session-1", Some("2026-04-16T20:00:00Z"), Some("2026-04-16T20:01:00Z")).unwrap();

    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].process_name, "R23.exe");
    assert_eq!(samples[0].app_group_key, None);
    assert_eq!(samples[0].app_group_label, None);
}

#[test]
fn marks_session_as_ended() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    mark_session_ended(&conn, "session-1", "2026-04-16T20:05:00Z", "completed").unwrap();

    let sessions = list_sessions(&conn).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].ended_at_utc.as_deref(), Some("2026-04-16T20:05:00Z"));
    assert_eq!(sessions[0].end_reason, "completed");
}

#[test]
fn persists_probe_status_on_session_summary() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    update_session_probe_status(&conn, "session-1", "degraded").unwrap();

    let sessions = list_sessions(&conn).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].probe_status, "degraded");
    assert_eq!(sessions[0].end_reason, "running");
}

#[test]
fn recovers_incomplete_sessions_after_crash() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_telemetry_sample(&conn, "session-1", "2026-04-16T20:03:00Z", "cpu.package.temp", 60.0, "C", "valid").unwrap();

    let recovered = recover_incomplete_sessions(&conn).unwrap();

    assert_eq!(recovered, 1);

    let sessions = list_sessions(&conn).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].ended_at_utc.as_deref(), Some("2026-04-16T20:03:00Z"));
    assert_eq!(sessions[0].end_reason, "recovered_after_crash");
}

#[test]
fn upgrades_legacy_telemetry_table_without_quality_flag() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("legacy.db");
    let legacy = Connection::open(&path).unwrap();
    legacy
        .execute_batch(
            "
            CREATE TABLE sessions (
              session_id TEXT PRIMARY KEY,
              started_at_utc TEXT NOT NULL,
              ended_at_utc TEXT
            );

            CREATE TABLE events (
              id INTEGER PRIMARY KEY AUTOINCREMENT,
              session_id TEXT NOT NULL,
              timestamp_utc TEXT NOT NULL,
              event_type TEXT NOT NULL,
              process_name TEXT NOT NULL,
              pid INTEGER NOT NULL,
              details TEXT NOT NULL
            );

            CREATE TABLE metric_samples (
              id INTEGER PRIMARY KEY AUTOINCREMENT,
              session_id TEXT NOT NULL,
              timestamp_utc TEXT NOT NULL,
              metric_key TEXT NOT NULL,
              metric_value REAL NOT NULL,
              unit TEXT NOT NULL
            );

            INSERT INTO sessions(session_id, started_at_utc, ended_at_utc)
            VALUES ('legacy-session', '2026-04-16T20:00:00Z', '2026-04-16T20:05:00Z');

            INSERT INTO metric_samples(session_id, timestamp_utc, metric_key, metric_value, unit)
            VALUES ('legacy-session', '2026-04-16T20:00:01Z', 'cpu.package.temp', 67.5, 'C');
            ",
        )
        .unwrap();
    drop(legacy);

    let conn = open_database(&path).unwrap();
    let timeline = load_session_timeline(&conn, "legacy-session").unwrap().unwrap();
    let legacy_table_exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'metric_samples')",
            [],
            |row| row.get(0),
        )
        .unwrap();

    assert_eq!(timeline.telemetry.len(), 1);
    assert_eq!(timeline.telemetry[0].key, "cpu.package.temp");
    assert_eq!(timeline.telemetry[0].quality_flag, "valid");
    assert!(!legacy_table_exists);
}

#[test]
fn migrates_legacy_process_samples_table_into_current_schema() {
    let file = NamedTempFile::new().unwrap();
    let legacy = Connection::open(file.path()).unwrap();
    legacy
        .execute_batch(
            "
            CREATE TABLE sessions (
              session_id TEXT PRIMARY KEY,
              started_at_utc TEXT NOT NULL,
              ended_at_utc TEXT,
              probe_status TEXT NOT NULL DEFAULT 'unknown',
              end_reason TEXT NOT NULL DEFAULT 'running'
            );

            CREATE TABLE events (
              id INTEGER PRIMARY KEY AUTOINCREMENT,
              session_id TEXT NOT NULL,
              timestamp_utc TEXT NOT NULL,
              event_type TEXT NOT NULL,
              process_name TEXT NOT NULL,
              pid INTEGER NOT NULL,
              details TEXT NOT NULL
            );

            CREATE TABLE metric_samples (
              id INTEGER PRIMARY KEY AUTOINCREMENT,
              session_id TEXT NOT NULL,
              timestamp_utc TEXT NOT NULL,
              metric_key TEXT NOT NULL,
              metric_value REAL NOT NULL,
              unit TEXT NOT NULL,
              quality_flag TEXT NOT NULL DEFAULT 'valid'
            );

            CREATE TABLE process_resource_samples (
              id INTEGER PRIMARY KEY AUTOINCREMENT,
              session_id TEXT NOT NULL,
              timestamp_utc TEXT NOT NULL,
              process_name TEXT NOT NULL,
              pid INTEGER NOT NULL,
              cpu_percent REAL NOT NULL,
              rss_bytes INTEGER NOT NULL,
              sample_reason TEXT NOT NULL
            );
            ",
        )
        .unwrap();
    drop(legacy);

    let conn = open_database(file.path()).unwrap();
    let legacy_table_exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'process_resource_samples')",
            [],
            |row| row.get(0),
        )
        .unwrap();

    assert!(!legacy_table_exists);
}

#[test]
fn exposes_telemetry_and_process_samples_views_for_new_schema() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();

    let telemetry_exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'view' AND name = 'telemetry')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let process_samples_exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'view' AND name = 'process_samples')",
            [],
            |row| row.get(0),
        )
        .unwrap();

    assert!(telemetry_exists);
    assert!(process_samples_exists);
}

const V1_SCHEMA: &str = "
    CREATE TABLE sessions (session_id TEXT PRIMARY KEY, started_at_utc TEXT NOT NULL, ended_at_utc TEXT,
      probe_status TEXT NOT NULL DEFAULT 'unknown', end_reason TEXT NOT NULL DEFAULT 'running');
    CREATE TABLE events (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, timestamp_utc TEXT NOT NULL,
      event_type TEXT NOT NULL, process_name TEXT NOT NULL, pid INTEGER NOT NULL, details TEXT NOT NULL);
    CREATE TABLE telemetry (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, timestamp_utc TEXT NOT NULL,
      key TEXT NOT NULL, value REAL NOT NULL, unit TEXT NOT NULL, quality_flag TEXT NOT NULL DEFAULT 'valid');
    CREATE TABLE process_samples (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, timestamp_utc TEXT NOT NULL,
      process_name TEXT NOT NULL, pid INTEGER NOT NULL, exe_path TEXT, parent_pid INTEGER, has_window INTEGER,
      cpu_percent REAL NOT NULL, rss_bytes INTEGER NOT NULL, sample_reason TEXT NOT NULL,
      app_group_key TEXT, app_group_label TEXT);
    INSERT INTO sessions(session_id, started_at_utc) VALUES ('s', '2026-04-16T20:00:00Z');
    INSERT INTO telemetry(session_id, timestamp_utc, key, value, unit) VALUES
      ('s', '2026-04-16T20:00:01Z', 'raw.data.memory_used', 51, 'Unknown'),
      ('s', '2026-04-16T20:00:01Z', 'raw.data.memory_used', 24, 'Unknown'),
      ('s', '2026-04-16T20:00:02Z', 'raw.data.memory_used', 52, 'Unknown');
    INSERT INTO process_samples(session_id, timestamp_utc, process_name, pid, cpu_percent, rss_bytes, sample_reason) VALUES
      ('s', '2026-04-16T20:00:01Z', 'a.exe', 1, 5, 100, 'top_cpu'),
      ('s', '2026-04-16T20:00:02Z', 'a.exe', 1, 6, 110, 'top_cpu');
";

#[test]
fn compacts_v1_database_without_losing_rows_and_keeps_backup() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("v1.db");
    Connection::open(&path).unwrap().execute_batch(V1_SCHEMA).unwrap();

    drop(open_database(&path).unwrap());
    let conn = open_database(&path).unwrap();

    let telemetry = load_telemetry_samples(&conn, "s", None, None).unwrap();
    assert_eq!(telemetry.iter().map(|sample| sample.value).collect::<Vec<_>>(), [51.0, 24.0, 52.0]);
    let processes = load_process_samples(&conn, "s", None, None).unwrap();
    assert_eq!(processes.iter().map(|sample| sample.rss_bytes).collect::<Vec<_>>(), [100, 110]);
    let identities: i64 = conn.query_row("SELECT COUNT(*) FROM processes", [], |row| row.get(0)).unwrap();
    assert_eq!(identities, 1);

    let backup = Connection::open(directory.path().join("v1.db.v1-backup")).unwrap();
    let rows: i64 = backup.query_row("SELECT COUNT(*) FROM telemetry", [], |row| row.get(0)).unwrap();
    assert_eq!(rows, 3);
    assert!(!directory.path().join("v1.db.v1-backup-2").exists());
}

#[test]
fn refuses_databases_from_newer_versions() {
    let file = NamedTempFile::new().unwrap();
    Connection::open(file.path()).unwrap().pragma_update(None, "user_version", 99).unwrap();

    assert!(open_database(file.path()).is_err());
}

#[test]
fn deletes_only_the_requested_session() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    for (session, ended) in [("old", "2026-01-01T00:00:00Z"), ("new", "2026-04-16T20:05:00Z")] {
        insert_session(&conn, session, "2026-01-01T00:00:00Z").unwrap();
        insert_telemetry_sample(&conn, session, "2026-04-16T20:00:01Z", "k", 1.0, "C", "valid").unwrap();
        insert_process_sample(&conn, session, "2026-04-16T20:00:01Z", session, 1, None, None, None, 1.0, 1, "top_cpu").unwrap();
        mark_session_ended(&conn, session, ended, "completed").unwrap();
    }
    insert_session(&conn, "running", "2025-01-01T00:00:00Z").unwrap();

    assert_eq!(delete_sessions_ended_before(&conn, "2026-02-01T00:00:00Z").unwrap(), 1);
    assert_eq!(list_sessions(&conn).unwrap().len(), 2);
    assert_eq!(load_telemetry_samples(&conn, "new", None, None).unwrap().len(), 1);
    let processes: i64 = conn.query_row("SELECT COUNT(*) FROM processes", [], |row| row.get(0)).unwrap();
    assert_eq!(processes, 1);
    assert!(!delete_session(&conn, "old").unwrap());
}

#[test]
fn upgrades_version_2_databases_in_place() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("v2.db");
    let conn = open_database(&path).unwrap();
    insert_session(&conn, "s", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample(&conn, "s", "2026-04-16T20:00:01Z", "a.exe", 1, None, None, None, 1.0, 1, "top_cpu").unwrap();
    conn.execute_batch(
        "DROP VIEW process_samples;
         ALTER TABLE process_values DROP COLUMN process_count;
         CREATE VIEW process_samples AS SELECT process_id AS id FROM process_values;
         PRAGMA user_version = 2;",
    )
    .unwrap();
    drop(conn);

    let samples = load_process_samples(&open_database(&path).unwrap(), "s", None, None).unwrap();

    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].process_count, None);
}

#[test]
fn drops_focus_events_from_apps_without_visible_windows() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "s", "2026-04-16T20:00:00Z").unwrap();
    for (app, has_window) in [("SwUSB.exe", 0), ("chrome.exe", 1)] {
        insert_event(&conn, "s", "2026-04-16T20:00:01Z", "ForegroundWindowChanged", app, 1, app).unwrap();
        insert_process_sample(&conn, "s", "2026-04-16T20:00:01Z", app, 1, None, None, Some(has_window == 1), 1.0, 1, "x").unwrap();
    }
    conn.execute("UPDATE process_values SET process_count = 1", []).unwrap();

    let events = load_session_timeline(&conn, "s").unwrap().unwrap().events;

    assert_eq!(events.iter().map(|event| event.process_name.as_str()).collect::<Vec<_>>(), ["chrome.exe"]);
}

#[test]
fn explains_every_temperature_rise_in_the_review_window() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "s", "2026-04-16T20:00:00Z").unwrap();
    for minute in 0..7 {
        for second in 0..40 {
            let is_hot = (20..24).contains(&second);
            let timestamp = format!("2026-04-16T20:{minute:02}:{second:02}+00:00");
            let temperature = if is_hot { 65.0 } else { 50.0 };
            insert_telemetry_sample(&conn, "s", &timestamp, "cpu.package.temp", temperature, "C", "valid").unwrap();
            let usage = if is_hot { 90.0 } else { 5.0 };
            let app = format!("app-{minute}.exe");
            insert_process_sample(&conn, "s", &timestamp, &app, 1, None, None, Some(true), usage, 1, "x").unwrap();
        }
    }
    conn.execute("UPDATE process_values SET process_count = 1", []).unwrap();

    let window = load_review_window(&conn, "s", &ReviewTimeRange::default(), &MetricFilter::default(), 600)
        .unwrap()
        .unwrap();

    let causes = window
        .anomaly_spans
        .iter()
        .map(|span| span.usage_increases.as_ref().unwrap()[0].app.clone())
        .collect::<Vec<_>>();
    assert_eq!(causes, (0..7).map(|minute| format!("app-{minute}.exe")).collect::<Vec<_>>());
}

#[test]
fn adds_gpu_columns_to_version_3_databases_and_stores_them() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("v3.db");
    let conn = open_database(&path).unwrap();
    insert_session(&conn, "s", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample(&conn, "s", "2026-04-16T20:00:01Z", "a.exe", 1, None, None, None, 1.0, 1, "top_cpu").unwrap();
    conn.execute_batch(
        "DROP VIEW process_samples;
         ALTER TABLE process_values DROP COLUMN gpu_percent;
         ALTER TABLE process_values DROP COLUMN gpu_engine_id;
         ALTER TABLE process_values DROP COLUMN gpu_memory_bytes;
         CREATE VIEW process_samples AS SELECT process_id AS id FROM process_values;
         PRAGMA user_version = 3;",
    )
    .unwrap();
    drop(conn);

    let conn = open_database(&path).unwrap();
    let sample = AppSample {
        process_name: "game.exe".into(),
        pid: 2,
        exe_path: None,
        parent_pid: None,
        has_window: Some(true),
        cpu_percent: 1.0,
        rss_bytes: 1,
        sample_reason: "top_gpu".into(),
        app_group_key: None,
        app_group_label: None,
        process_count: Some(1),
        gpu_percent: Some(75.5),
        gpu_engine: Some("3D".into()),
        gpu_memory_bytes: Some(1024),
    };
    insert_app_sample(&conn, "s", "2026-04-16T20:00:02Z", &sample).unwrap();

    let samples = load_process_samples(&conn, "s", None, None).unwrap();
    assert_eq!((samples[0].gpu_percent, samples[0].gpu_engine.as_deref()), (None, None));
    assert_eq!((samples[1].gpu_percent, samples[1].gpu_engine.as_deref()), (Some(75.5), Some("3D")));
    assert_eq!(samples[1].gpu_memory_bytes, Some(1024));
}
