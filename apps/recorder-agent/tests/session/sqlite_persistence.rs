use recorder_agent::db::open_database;
use recorder_agent::session::storage::{
    insert_event,
    insert_metric_sample,
    insert_session,
    list_sessions,
    load_session_timeline,
    mark_session_ended,
    recover_incomplete_sessions,
    update_session_probe_status,
};
use tempfile::NamedTempFile;

#[test]
fn persists_session_event_and_metric_sample() {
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
    insert_metric_sample(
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
    insert_metric_sample(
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
    assert_eq!(timeline.metric_samples.len(), 1);
    assert_eq!(timeline.metric_samples[0].metric_key, "cpu.package.temp");
    assert_eq!(timeline.metric_samples[0].quality_flag, "fallback");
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

    let recovered = recover_incomplete_sessions(&conn, "2026-04-16T20:10:00Z").unwrap();

    assert_eq!(recovered, 1);

    let sessions = list_sessions(&conn).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].ended_at_utc.as_deref(), Some("2026-04-16T20:10:00Z"));
    assert_eq!(sessions[0].end_reason, "recovered_after_crash");
}
