use recorder_agent::{
    db::open_database,
    session::{
        export::export_session_json,
        storage::{
            insert_event,
            insert_process_sample,
            insert_session,
            insert_telemetry_sample,
            mark_session_ended,
            update_session_probe_status,
        },
    },
};
use serde_json::Value;
use tempfile::NamedTempFile;

#[test]
fn exports_session_json_with_summary_events_and_telemetry() {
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
    insert_telemetry_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:02Z",
        "cpu.package.temp",
        67.5,
        "C",
        "valid",
    )
    .unwrap();
    insert_telemetry_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:03Z",
        "cpu.package.temp",
        79.4,
        "C",
        "valid",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:04Z",
        "notepad.exe",
        1234,
        Some("C:/Windows/System32/notepad.exe"),
        Some(500),
        Some(true),
        12.5,
        67_108_864,
        "top_cpu",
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
    assert!(payload.get("metric_samples").is_none());
    assert_eq!(payload["telemetry"][0]["key"], "cpu.package.temp");
    assert_eq!(payload["telemetry"][0]["value"], 67.5);
    assert_eq!(payload["telemetry"][0]["quality_flag"], "valid");
    assert_eq!(payload["process_samples"][0]["process_name"], "notepad.exe");
    assert_eq!(payload["process_samples"][0]["pid"], 1234);
    assert_eq!(payload["process_samples"][0]["has_window"], true);
    assert_eq!(payload["analysis_bundle"]["session_summary"]["session_id"], "session-1");
    assert_eq!(payload["analysis_bundle"]["metric_summary"]["items"][0]["key"], "cpu.package.temp");
    assert_eq!(
        payload["analysis_bundle"]["anomaly_candidates"][0]["label"],
        "CPU temperature rise"
    );
    assert_eq!(
        payload["analysis_bundle"]["evidence_refs"][0]["kind"],
        "metric_summary"
    );
}

#[test]
fn exporting_missing_session_returns_not_found_error() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();

    let error = export_session_json(file.path(), "session-404").unwrap_err();

    assert!(error.to_string().contains("session `session-404` not found"));
}
