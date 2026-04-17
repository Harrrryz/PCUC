use recorder_agent::db::open_database;
use recorder_agent::storage::{
    insert_event,
    insert_metric_sample,
    insert_session,
    list_sessions,
    load_session_timeline,
    mark_session_ended,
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
    mark_session_ended(&conn, "session-1", "2026-04-16T20:05:00Z").unwrap();

    let sessions = list_sessions(&conn).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].ended_at_utc.as_deref(), Some("2026-04-16T20:05:00Z"));
}
