use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use recorder_agent::api::build_router;
use recorder_agent::app::runtime_status::RecorderRuntimeStatus;
use recorder_agent::config::AppConfig;
use recorder_agent::db::open_database;
use recorder_agent::session::storage::{
    insert_event,
    insert_metric_sample,
    insert_session,
    mark_session_ended,
    update_session_probe_status,
};
use serde_json::Value;
use std::sync::Arc;
use tempfile::NamedTempFile;
use tokio::sync::RwLock;
use tower::ServiceExt;

#[tokio::test]
async fn health_endpoint_returns_ok() {
    let file = NamedTempFile::new().unwrap();
    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );
    let response = app
        .oneshot(Request::builder().uri("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
}

#[tokio::test]
async fn timeline_endpoint_returns_session_data() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    update_session_probe_status(&conn, "session-1", "degraded").unwrap();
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
    mark_session_ended(&conn, "session-1", "2026-04-16T20:05:00Z", "completed").unwrap();

    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );
    let response = app
        .oneshot(
            Request::builder()
                .uri("/sessions/session-1/timeline")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["session_id"], "session-1");
    assert_eq!(payload["probe_status"], "degraded");
    assert_eq!(payload["end_reason"], "completed");
    assert_eq!(payload["events"][0]["process_name"], "notepad.exe");
    assert_eq!(payload["metric_samples"][0]["metric_key"], "cpu.package.temp");
    assert_eq!(payload["metric_samples"][0]["quality_flag"], "fallback");
}

#[tokio::test]
async fn sessions_endpoint_returns_probe_status_and_end_reason() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    update_session_probe_status(&conn, "session-1", "healthy").unwrap();
    mark_session_ended(&conn, "session-1", "2026-04-16T20:05:00Z", "completed").unwrap();

    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );
    let response = app
        .oneshot(Request::builder().uri("/sessions").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload[0]["session_id"], "session-1");
    assert_eq!(payload[0]["probe_status"], "healthy");
    assert_eq!(payload[0]["end_reason"], "completed");
}

#[tokio::test]
async fn status_endpoint_returns_sampling_config_and_data_source_statuses() {
    let file = NamedTempFile::new().unwrap();
    let config = AppConfig::from_args([
        "recorder-agent",
        "--poll-interval-ms",
        "750",
        "--probe-interval-ms",
        "1250",
    ]);
    let runtime_status = Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&config)));
    let app = build_router(file.path().to_path_buf(), runtime_status);

    let response = app
        .oneshot(Request::builder().uri("/status").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["sampling"]["poll_interval_ms"], 750);
    assert_eq!(payload["sampling"]["probe_enabled"], true);
    assert_eq!(payload["sampling"]["probe_interval_ms"], 1250);
    assert_eq!(payload["data_sources"]["process_events"], "healthy");
    assert_eq!(payload["data_sources"]["foreground_window"], "healthy");
    assert_eq!(payload["data_sources"]["hardware_probe"], "unknown");
}
