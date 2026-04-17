use axum::{body::{to_bytes, Body}, http::Request};
use recorder_agent::db::open_database;
use recorder_agent::api::build_router;
use recorder_agent::storage::{insert_event, insert_metric_sample, insert_session};
use serde_json::Value;
use tempfile::NamedTempFile;
use tower::ServiceExt;

#[tokio::test]
async fn health_endpoint_returns_ok() {
    let file = NamedTempFile::new().unwrap();
    let app = build_router(file.path().to_path_buf());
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

    let app = build_router(file.path().to_path_buf());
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
    assert_eq!(payload["events"][0]["process_name"], "notepad.exe");
    assert_eq!(payload["metric_samples"][0]["metric_key"], "cpu.package.temp");
    assert_eq!(payload["metric_samples"][0]["quality_flag"], "fallback");
}
