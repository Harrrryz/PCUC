use recorder_agent::{
    db::open_database,
    session::{
        export::export_session_json,
        storage::{
            insert_event,
            insert_metric_sample,
            insert_session,
            mark_session_ended,
            update_session_probe_status,
        },
    },
};
use serde_json::Value;
use tempfile::NamedTempFile;

#[test]
fn exports_session_json_with_summary_events_and_metric_samples() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    update_session_probe_status(&conn, "session-1", "healthy").unwrap();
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
        "2026-04-16T20:00:02Z",
        "cpu.package.temp",
        67.5,
        "C",
        "valid",
    )
    .unwrap();
    mark_session_ended(&conn, "session-1", "2026-04-16T20:05:00Z", "completed").unwrap();

    let exported = export_session_json(file.path(), "session-1").unwrap();
    let payload: Value = serde_json::from_str(&exported).unwrap();

    assert_eq!(payload["session"]["session_id"], "session-1");
    assert_eq!(payload["session"]["probe_status"], "healthy");
    assert_eq!(payload["session"]["end_reason"], "completed");
    assert_eq!(payload["session"]["started_at_utc"], "2026-04-16T20:00:00Z");
    assert_eq!(payload["session"]["ended_at_utc"], "2026-04-16T20:05:00Z");
    assert_eq!(payload["events"][0]["process_name"], "notepad.exe");
    assert_eq!(payload["metric_samples"][0]["metric_key"], "cpu.package.temp");
    assert_eq!(payload["metric_samples"][0]["quality_flag"], "valid");
}

#[test]
fn exporting_missing_session_returns_not_found_error() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();

    let error = export_session_json(file.path(), "session-404").unwrap_err();

    assert!(error.to_string().contains("session `session-404` not found"));
}
