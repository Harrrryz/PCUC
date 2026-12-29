use axum::{
    body::{to_bytes, Body},
    http::{header, Request},
};
use recorder_agent::api::{build_router, build_router_with_shutdown};
use recorder_agent::app::runtime_status::RecorderRuntimeStatus;
use recorder_agent::config::AppConfig;
use recorder_agent::db::open_database;
use recorder_agent::events::window_watcher::has_interactive_desktop;
use recorder_agent::session::storage::{
    insert_event,
    insert_process_sample,
    insert_process_sample_with_app_group,
    insert_session,
    insert_telemetry_sample,
    mark_session_ended,
    update_session_probe_status,
};
use serde_json::Value;
use std::sync::Arc;
use tempfile::NamedTempFile;
use tokio::sync::RwLock;
use tower::ServiceExt;

fn expected_machine_cpu_percent(raw_cpu_percent: f64) -> String {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);
    let normalized = (raw_cpu_percent / logical_processor_count as f64).clamp(0.0, 100.0);
    format!("{normalized:.1} %")
}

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
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:02Z",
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
    assert!(payload.get("metric_samples").is_none());
    assert_eq!(payload["telemetry"][0]["key"], "cpu.package.temp");
    assert_eq!(payload["telemetry"][0]["value"], 67.5);
    assert_eq!(payload["telemetry"][0]["quality_flag"], "fallback");
    assert_eq!(payload["process_samples"][0]["process_name"], "notepad.exe");
    assert_eq!(payload["process_samples"][0]["pid"], 1234);
    assert_eq!(payload["process_samples"][0]["has_window"], true);
    assert!(payload["process_samples"][0].get("app_group_key").is_none());
    assert!(payload["process_samples"][0].get("app_group_label").is_none());
}

#[tokio::test]
async fn timeline_endpoint_reads_from_telemetry_table_when_present() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    update_session_probe_status(&conn, "session-1", "healthy").unwrap();
    insert_telemetry_sample(&conn, "session-1", "2026-04-16T20:00:01Z", "cpu.package.temp", 67.5, "C", "valid").unwrap();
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
    assert!(payload.get("metric_samples").is_none());
    assert_eq!(payload["telemetry"][0]["key"], "cpu.package.temp");
    assert_eq!(payload["telemetry"][0]["value"], 67.5);
    assert_eq!(payload["telemetry"][0]["quality_flag"], "valid");
}

#[tokio::test]
async fn export_session_json_endpoint_returns_raw_and_analysis_bundle() {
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

    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );
    let response = app
        .oneshot(
            Request::builder()
                .uri("/sessions/session-1/export-session-json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/json"
    );

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["session"]["session_id"], "session-1");
    assert!(payload.get("metric_samples").is_none());
    assert_eq!(payload["telemetry"][0]["key"], "cpu.package.temp");
    assert_eq!(payload["process_samples"][0]["process_name"], "notepad.exe");
    assert_eq!(payload["analysis_bundle"]["session_summary"]["session_id"], "session-1");
    assert_eq!(
        payload["analysis_bundle"]["anomaly_candidates"][0]["label"],
        "CPU temperature rise"
    );
}

#[tokio::test]
async fn review_overview_endpoint_returns_workspace_overview() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    update_session_probe_status(&conn, "session-1", "healthy").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "R23.exe",
        1001,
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
    mark_session_ended(&conn, "session-1", "2026-04-16T20:05:00Z", "completed").unwrap();

    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );
    let response = app
        .oneshot(
            Request::builder()
                .uri("/sessions/session-1/review-overview")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["session_id"], "session-1");
    assert_eq!(payload["bounds"]["start_at_utc"], "2026-04-16T20:00:00Z");
    assert_eq!(payload["bounds"]["end_at_utc"], "2026-04-16T20:05:00Z");
    assert_eq!(payload["minimap_metric"]["key"], "cpu.package.temp");
}

#[tokio::test]
async fn review_endpoints_ignore_invalid_zero_temperature_samples() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    update_session_probe_status(&conn, "session-1", "healthy").unwrap();
    insert_telemetry_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:02Z",
        "raw.temperature.core_(tctl_tdie)",
        0.0,
        "C",
        "invalid_zero",
    )
    .unwrap();
    insert_telemetry_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:03Z",
        "gpu.package.power",
        17.5,
        "W",
        "valid",
    )
    .unwrap();
    mark_session_ended(&conn, "session-1", "2026-04-16T20:05:00Z", "completed").unwrap();

    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );

    let overview_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/sessions/session-1/review-overview")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(overview_response.status(), 200);

    let overview_body = to_bytes(overview_response.into_body(), usize::MAX).await.unwrap();
    let overview_payload: Value = serde_json::from_slice(&overview_body).unwrap();
    assert_eq!(overview_payload["minimap_metric"]["key"], "gpu.package.power");
    assert!(overview_payload["metric_summaries"]
        .as_array()
        .unwrap()
        .iter()
        .all(|summary| summary["key"] != "raw.temperature.core_(tctl_tdie)"));

    let window_response = app
        .oneshot(
            Request::builder()
                .uri("/sessions/session-1/review-window")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(window_response.status(), 200);

    let window_body = to_bytes(window_response.into_body(), usize::MAX).await.unwrap();
    let window_payload: Value = serde_json::from_slice(&window_body).unwrap();
    assert!(window_payload["metric_series"]
        .as_array()
        .unwrap()
        .iter()
        .all(|series| series["key"] != "raw.temperature.core_(tctl_tdie)"));
}

#[tokio::test]
async fn review_window_endpoint_returns_visible_markers_and_anomalies() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    update_session_probe_status(&conn, "session-1", "healthy").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "R23.exe",
        1001,
        "manual launch",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:15Z",
        "ForegroundWindowChanged",
        "foreground-window",
        0,
        "Cinebench R23",
    )
    .unwrap();
    insert_telemetry_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:02Z",
        "cpu.package.temp",
        65.2,
        "C",
        "valid",
    )
    .unwrap();
    insert_telemetry_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:12Z",
        "cpu.package.temp",
        78.4,
        "C",
        "valid",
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
                .uri("/sessions/session-1/review-window?start_at_utc=2026-04-16T20:00:00Z&end_at_utc=2026-04-16T20:01:00Z")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["bounds"]["end_at_utc"], "2026-04-16T20:01:00Z");
    assert_eq!(payload["markers"][0]["kind"], "start");
    assert_eq!(payload["markers"][1]["label"], "Cinebench R23");
    assert_eq!(payload["anomaly_spans"][0]["label"], "CPU temperature rise");
}

#[tokio::test]
async fn app_lanes_endpoint_returns_process_and_focus_lanes() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "R23.exe",
        1001,
        "manual launch",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:15Z",
        "ForegroundWindowChanged",
        "foreground-window",
        0,
        "Cinebench R23",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:01:40Z",
        "ProcessExited",
        "R23.exe",
        1001,
        "manual exit",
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
                .uri("/sessions/session-1/app-lanes")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["lanes"][0]["label"], "Cinebench R23");
    assert_eq!(payload["lanes"][0]["kind"], "focus");
    assert_eq!(payload["lanes"][1]["label"], "R23.exe");
}

#[tokio::test]
async fn review_window_endpoint_collapses_initial_snapshot_start_bursts_into_existing_markers() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "Code.exe",
        2001,
        "process appeared in snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "Code.exe",
        2002,
        "process appeared in snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "Feishu.exe",
        3001,
        "process appeared in snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:15Z",
        "ForegroundWindowChanged",
        "Code.exe",
        2001,
        "summary.txt - PCUC - Visual Studio Code",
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
                .uri("/sessions/session-1/review-window")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let markers = payload["markers"].as_array().unwrap();

    assert_eq!(markers.len(), 2);
    assert_eq!(markers[0]["label"], "Code.exe already running ×2");
    assert_eq!(markers[0]["pid"], Value::Null);
    assert_eq!(markers[0]["details"], "Already running when the recording started (2 instances).");
    assert_eq!(markers[1]["label"], "Code.exe");
}

#[tokio::test]
async fn review_window_endpoint_filters_initial_snapshot_existing_markers_to_focused_processes() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "AppleMusic.exe",
        2001,
        "process appeared in snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "AMPLibraryAgent.exe",
        3001,
        "process appeared in snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:15Z",
        "ForegroundWindowChanged",
        "AppleMusic.exe",
        2001,
        "Apple Music",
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
                .uri("/sessions/session-1/review-window")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let markers = payload["markers"].as_array().unwrap();

    assert_eq!(markers.len(), 2);
    assert_eq!(markers[0]["label"], "AppleMusic.exe already running");
    assert_eq!(markers[1]["label"], "AppleMusic.exe");
    assert!(markers
        .iter()
        .all(|marker| marker["process_name"] != "AMPLibraryAgent.exe"));
}

#[tokio::test]
async fn review_window_endpoint_filters_unfocused_runtime_snapshot_churn_from_default_track() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "Code.exe",
        2001,
        "process appeared in snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:02Z",
        "ForegroundWindowChanged",
        "Code.exe",
        2001,
        "summary.txt - PCUC - Visual Studio Code",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:03Z",
        "ProcessStarted",
        "docker.exe",
        3001,
        "process appeared in snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:04Z",
        "ProcessExited",
        "docker.exe",
        3001,
        "process disappeared from snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:05Z",
        "ProcessStarted",
        "Code.exe",
        2002,
        "process appeared in snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:06Z",
        "ProcessExited",
        "Code.exe",
        2002,
        "process disappeared from snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:07Z",
        "ProcessExited",
        "Code.exe",
        2001,
        "process disappeared from snapshot",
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
                .uri("/sessions/session-1/review-window")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let markers = payload["markers"].as_array().unwrap();
    let labels = markers
        .iter()
        .map(|marker| marker["label"].as_str().unwrap())
        .collect::<Vec<_>>();

    assert_eq!(labels, vec!["Code.exe already running", "Code.exe", "Code.exe exited"]);
    assert!(markers
        .iter()
        .all(|marker| marker["process_name"] != "docker.exe"));
    assert!(markers.iter().all(|marker| marker["pid"] != 2002));
}

#[tokio::test]
async fn app_lanes_endpoint_filters_explorer_system_tray_overflow_focus_lanes() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:10Z",
        "ForegroundWindowChanged",
        "explorer.exe",
        100,
        "系统托盘溢出窗口。",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:20Z",
        "ForegroundWindowChanged",
        "Code.exe",
        200,
        "timeline.json - PCUC - Visual Studio Code",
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
                .uri("/sessions/session-1/app-lanes")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let lanes = payload["lanes"].as_array().unwrap();

    assert!(lanes
        .iter()
        .all(|lane| !(lane["kind"] == "focus" && lane["label"] == "explorer.exe")));
    assert!(lanes
        .iter()
        .any(|lane| lane["kind"] == "focus" && lane["label"] == "Code.exe"));
}

#[tokio::test]
async fn app_lanes_endpoint_does_not_mark_explorer_process_lane_app_like_from_shell_overlay_focus() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "explorer.exe",
        100,
        "shell host",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:10Z",
        "ForegroundWindowChanged",
        "explorer.exe",
        100,
        "系统托盘溢出窗口。",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:20Z",
        "ProcessExited",
        "explorer.exe",
        100,
        "shell host exit",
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
                .uri("/sessions/session-1/app-lanes")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let lanes = payload["lanes"].as_array().unwrap();
    let explorer_process_lane = lanes
        .iter()
        .find(|lane| lane["kind"] == "process" && lane["label"] == "explorer.exe")
        .expect("explorer.exe process lane");

    assert!(explorer_process_lane["is_app_like"].is_null());
    assert!(lanes
        .iter()
        .all(|lane| !(lane["kind"] == "focus" && lane["label"] == "explorer.exe")));
}

#[tokio::test]
async fn review_window_and_app_lanes_endpoints_filter_explorer_empty_title_focus() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "explorer.exe",
        100,
        "process appeared in snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "Code.exe",
        200,
        "process appeared in snapshot",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:10Z",
        "ForegroundWindowChanged",
        "explorer.exe",
        100,
        "",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:20Z",
        "ForegroundWindowChanged",
        "Code.exe",
        200,
        "summary.txt - PCUC - Visual Studio Code",
    )
    .unwrap();
    mark_session_ended(&conn, "session-1", "2026-04-16T20:05:00Z", "completed").unwrap();

    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );

    let review_window_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/sessions/session-1/review-window")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(review_window_response.status(), 200);
    let review_window_body = to_bytes(review_window_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let review_window_payload: Value = serde_json::from_slice(&review_window_body).unwrap();
    let review_window_labels = review_window_payload["markers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|marker| marker["label"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(review_window_labels, vec!["Code.exe already running", "Code.exe"]);

    let app_lanes_response = app
        .oneshot(
            Request::builder()
                .uri("/sessions/session-1/app-lanes")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(app_lanes_response.status(), 200);
    let app_lanes_body = to_bytes(app_lanes_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let app_lanes_payload: Value = serde_json::from_slice(&app_lanes_body).unwrap();
    let lanes = app_lanes_payload["lanes"].as_array().unwrap();
    let explorer_process_lane = lanes
        .iter()
        .find(|lane| lane["kind"] == "process" && lane["label"] == "explorer.exe")
        .expect("explorer.exe process lane");

    assert!(review_window_payload["markers"]
        .as_array()
        .unwrap()
        .iter()
        .all(|marker| marker["process_name"] != "explorer.exe"));
    assert!(explorer_process_lane["is_app_like"].is_null());
    assert!(lanes
        .iter()
        .all(|lane| !(lane["kind"] == "focus" && lane["label"] == "explorer.exe")));
}

#[tokio::test]
async fn app_lanes_endpoint_does_not_mark_explorer_process_lane_app_like_from_shell_samples_only() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "explorer.exe",
        100,
        "shell host",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:10Z",
        "ForegroundWindowChanged",
        "explorer.exe",
        100,
        "任务切换",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:12Z",
        "explorer.exe",
        100,
        Some("C:/Windows/explorer.exe"),
        Some(1),
        Some(true),
        12.5,
        134_217_728,
        "top_cpu",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:20Z",
        "ProcessExited",
        "explorer.exe",
        100,
        "shell host exit",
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
                .uri("/sessions/session-1/app-lanes")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let lanes = payload["lanes"].as_array().unwrap();
    let explorer_process_lane = lanes
        .iter()
        .find(|lane| lane["kind"] == "process" && lane["label"] == "explorer.exe")
        .expect("explorer.exe process lane");

    assert!(explorer_process_lane["is_app_like"].is_null());
    assert!(lanes
        .iter()
        .all(|lane| !(lane["kind"] == "focus" && lane["label"] == "explorer.exe")));
}

#[tokio::test]
async fn app_lanes_endpoint_groups_same_app_instances_and_omits_placeholder_focus_lanes() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "chrome.exe",
        2001,
        "tab a",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:03Z",
        "ProcessStarted",
        "chrome.exe",
        2002,
        "tab b",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:10Z",
        "ForegroundWindowChanged",
        "foreground-window",
        0,
        "unsupported-non-windows",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:30Z",
        "ProcessExited",
        "chrome.exe",
        2001,
        "tab a closed",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:45Z",
        "ProcessExited",
        "chrome.exe",
        2002,
        "tab b closed",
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
                .uri("/sessions/session-1/app-lanes")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["lanes"].as_array().unwrap().len(), 1);
    assert_eq!(payload["lanes"][0]["label"], "chrome.exe");
    assert_eq!(payload["lanes"][0]["kind"], "process");
    assert_eq!(payload["lanes"][0]["instance_count"], 2);
    assert_eq!(payload["lanes"][0]["segments"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn app_lanes_endpoint_limits_app_like_process_lanes_to_windowed_or_focused_instances() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "zen.exe",
        2001,
        "main window",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "zen.exe",
        2002,
        "renderer",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "zen.exe",
        2003,
        "utility",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:10Z",
        "ForegroundWindowChanged",
        "zen.exe",
        2001,
        "Zen Browser",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:05Z",
        "zen.exe",
        2001,
        Some("C:/Program Files/Zen/zen.exe"),
        Some(500),
        Some(true),
        8.5,
        805_306_368,
        "top_cpu",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:06Z",
        "zen.exe",
        2002,
        Some("C:/Program Files/Zen/zen.exe"),
        Some(2001),
        Some(false),
        4.0,
        134_217_728,
        "top_memory",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:20Z",
        "ProcessExited",
        "zen.exe",
        2002,
        "renderer exit",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:25Z",
        "ProcessExited",
        "zen.exe",
        2003,
        "utility exit",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:30Z",
        "ProcessExited",
        "zen.exe",
        2001,
        "main window exit",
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
                .uri("/sessions/session-1/app-lanes")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let zen_lane = payload["lanes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|lane| lane["kind"] == "process" && lane["label"] == "zen.exe")
        .expect("zen.exe process lane");

    assert_eq!(zen_lane["is_app_like"], true);
    assert_eq!(zen_lane["instance_count"], 1);
    assert_eq!(zen_lane["segments"].as_array().unwrap().len(), 1);
    assert_eq!(zen_lane["segments"][0]["start_at_utc"], "2026-04-16T20:00:01Z");
    assert_eq!(zen_lane["segments"][0]["end_at_utc"], "2026-04-16T20:00:30Z");
}

#[tokio::test]
async fn app_lanes_endpoint_marks_app_like_lanes_from_windowed_samples_and_foreground_identity() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "chrome.exe",
        2001,
        "tab a",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:02Z",
        "ProcessStarted",
        "service-host.exe",
        3001,
        "background task",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:10Z",
        "ForegroundWindowChanged",
        "chrome.exe",
        2001,
        "Chrome",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:05Z",
        "chrome.exe",
        2001,
        Some("C:/Program Files/Google/Chrome/chrome.exe"),
        Some(501),
        Some(true),
        41.5,
        805_306_368,
        "top_cpu",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:06Z",
        "service-host.exe",
        3001,
        Some("C:/Windows/System32/service-host.exe"),
        Some(4),
        Some(false),
        12.0,
        268_435_456,
        "top_memory",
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
                .uri("/sessions/session-1/app-lanes")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let lanes = payload["lanes"].as_array().unwrap();

    let chrome_process_lane = lanes
        .iter()
        .find(|lane| lane["label"] == "chrome.exe" && lane["kind"] == "process")
        .expect("chrome process lane");
    assert_eq!(chrome_process_lane["is_app_like"], true);

    let chrome_focus_lane = lanes
        .iter()
        .find(|lane| lane["label"] == "chrome.exe" && lane["kind"] == "focus")
        .expect("chrome focus lane");
    assert_eq!(chrome_focus_lane["is_app_like"], true);

    let service_lane = lanes
        .iter()
        .find(|lane| lane["label"] == "service-host.exe" && lane["kind"] == "process")
        .expect("service lane");
    assert_eq!(service_lane["is_app_like"], false);
}
#[tokio::test]
async fn rankings_endpoint_returns_honest_group_statuses() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:01Z",
        "ProcessStarted",
        "R23.exe",
        1001,
        "manual launch",
    )
    .unwrap();
    insert_telemetry_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:02Z",
        "cpu.package.temp",
        65.2,
        "C",
        "valid",
    )
    .unwrap();
    insert_telemetry_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:12Z",
        "cpu.package.temp",
        78.4,
        "C",
        "valid",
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
                .uri("/sessions/session-1/rankings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["groups"][0]["id"], "cpu");
    assert_eq!(payload["groups"][0]["status"], "insufficient_data");
    assert_eq!(payload["groups"][2]["id"], "thermal");
    assert_eq!(payload["groups"][2]["status"], "available");
    assert_eq!(payload["groups"][2]["entries"][0]["label"], "R23.exe");
}

#[tokio::test]
async fn rankings_endpoint_returns_cpu_and_memory_groups_when_process_samples_exist() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:05Z",
        "R23.exe",
        1001,
        Some("C:/Bench/R23.exe"),
        Some(500),
        Some(true),
        74.8,
        536_870_912,
        "top_cpu",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:08Z",
        "chrome.exe",
        2222,
        Some("C:/Program Files/Google/Chrome/chrome.exe"),
        Some(501),
        Some(true),
        8.5,
        1_073_741_824,
        "top_memory",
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
                .uri("/sessions/session-1/rankings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["groups"][0]["status"], "available");
    assert_eq!(payload["groups"][0]["title"], "Current CPU usage (whole CPU)");
    assert_eq!(payload["groups"][0]["entries"][0]["label"], "R23.exe");
    assert_eq!(
        payload["groups"][0]["entries"][0]["value_label"],
        expected_machine_cpu_percent(74.8)
    );
    assert_eq!(payload["groups"][0]["entries"][0]["reason"], "Latest sample at the end of the period.");
    assert_eq!(payload["groups"][1]["status"], "available");
    assert_eq!(payload["groups"][1]["title"], "Memory (working set)");
    assert_eq!(payload["groups"][1]["entries"][0]["label"], "chrome.exe");
    assert_eq!(payload["groups"][1]["entries"][0]["value_label"], "1.0 GiB");
    assert_eq!(payload["groups"][1]["entries"][0]["reason"], "Latest sample at the end of the period.");
}

#[tokio::test]
async fn rankings_endpoint_uses_latest_window_tail_samples_for_cpu_and_memory() {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:05Z",
        "zeta.exe",
        3003,
        Some("C:/Tools/zeta.exe"),
        Some(500),
        Some(true),
        logical_processor_count as f64 * 220.0,
        2_147_483_648,
        "top_cpu,top_memory",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:50Z",
        "zeta.exe",
        3003,
        Some("C:/Tools/zeta.exe"),
        Some(500),
        Some(true),
        logical_processor_count as f64 * 90.0,
        268_435_456,
        "top_cpu,top_memory",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:54Z",
        "alpha.exe",
        2002,
        Some("C:/Tools/alpha.exe"),
        Some(501),
        Some(true),
        logical_processor_count as f64 * 140.0,
        1_073_741_824,
        "top_cpu,top_memory",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:01:30Z",
        "zeta.exe",
        3003,
        Some("C:/Tools/zeta.exe"),
        Some(500),
        Some(true),
        logical_processor_count as f64 * 250.0,
        3_221_225_472,
        "top_cpu,top_memory",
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
                .uri("/sessions/session-1/rankings?start_at_utc=2026-04-16T20:00:00Z&end_at_utc=2026-04-16T20:01:00Z")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["groups"][0]["entries"][0]["label"], "alpha.exe");
    assert_eq!(payload["groups"][0]["entries"][0]["value_label"], "100.0 %");
    assert_eq!(payload["groups"][0]["entries"][1]["label"], "zeta.exe");
    assert_eq!(payload["groups"][0]["entries"][1]["value_label"], "90.0 %");
    assert_eq!(payload["groups"][1]["entries"][0]["label"], "alpha.exe");
    assert_eq!(payload["groups"][1]["entries"][1]["label"], "zeta.exe");
}

#[tokio::test]
async fn rankings_endpoint_reads_from_process_samples_table_when_present() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample(&conn, "session-1", "2026-04-16T20:00:05Z", "R23.exe", 1001, Some("C:/Bench/R23.exe"), Some(500), Some(true), 74.8, 536_870_912, "top_cpu").unwrap();
    mark_session_ended(&conn, "session-1", "2026-04-16T20:05:00Z", "completed").unwrap();

    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );
    let response = app
        .oneshot(
            Request::builder()
                .uri("/sessions/session-1/rankings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["groups"][0]["status"], "available");
    assert_eq!(payload["groups"][0]["entries"][0]["label"], "R23.exe");
}

#[tokio::test]
async fn rankings_endpoint_aggregates_process_groups_and_keeps_non_windowed_resource_hogs() {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:05Z",
        "vmmemWSL",
        3001,
        Some("C:/Windows/System32/vmmemWSL.exe"),
        Some(4),
        Some(false),
        0.0,
        5 * 1024 * 1024 * 1024,
        "top_memory",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:06Z",
        "Code.exe",
        2222,
        Some("C:/Program Files/Microsoft VS Code/Code.exe"),
        Some(501),
        Some(true),
        logical_processor_count as f64 * 12.0,
        1_288_490_188,
        "top_cpu,top_memory",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:06Z",
        "Code.exe",
        2223,
        Some("C:/Program Files/Microsoft VS Code/Code.exe"),
        Some(501),
        Some(false),
        logical_processor_count as f64 * 8.0,
        858_993_459,
        "top_cpu,top_memory",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:06Z",
        "chrome.exe",
        2224,
        Some("C:/Program Files/Google/Chrome/chrome.exe"),
        Some(501),
        Some(true),
        logical_processor_count as f64 * 10.0,
        1_073_741_824,
        "top_cpu,top_memory",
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
                .uri("/sessions/session-1/rankings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["groups"][0]["status"], "available");
    assert_eq!(payload["groups"][0]["entries"][0]["label"], "Code.exe ×2");
    assert_eq!(payload["groups"][0]["entries"][0]["value_label"], "20.0 %");
    assert_eq!(payload["groups"][0]["entries"][1]["label"], "chrome.exe");
    assert_eq!(payload["groups"][1]["status"], "available");
    assert_eq!(payload["groups"][1]["entries"][0]["label"], "vmmemWSL");
    assert_eq!(payload["groups"][1]["entries"][0]["value_label"], "5.0 GiB");
    assert_eq!(payload["groups"][1]["entries"][1]["label"], "Code.exe ×2");
    assert_eq!(payload["groups"][1]["entries"][1]["value_label"], "2.0 GiB");
}

#[tokio::test]
async fn rankings_endpoint_groups_different_process_names_by_app_identity() {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample_with_app_group(
        &conn,
        "session-1",
        "2026-04-16T20:01:50Z",
        "AppleMusic.exe",
        96296,
        Some("C:/Program Files/WindowsApps/AppleInc.AppleMusicWin_1.0.0.0_x64__nzyj5cx40ttqa/AppleMusic.exe"),
        Some(15112),
        Some(true),
        logical_processor_count as f64 * 9.0,
        159_563_776,
        "top_cpu,top_memory",
        Some("pfn:AppleInc.AppleMusicWin_nzyj5cx40ttqa"),
        Some("Apple Music"),
    )
    .unwrap();
    insert_process_sample_with_app_group(
        &conn,
        "session-1",
        "2026-04-16T20:01:51Z",
        "AMPLibraryAgent.exe",
        74140,
        Some("C:/Program Files/WindowsApps/AppleInc.AppleMusicWin_1.0.0.0_x64__nzyj5cx40ttqa/AMPLibraryAgent.exe"),
        Some(2028),
        Some(false),
        logical_processor_count as f64 * 3.0,
        120_586_240,
        "top_cpu,top_memory",
        Some("pfn:AppleInc.AppleMusicWin_nzyj5cx40ttqa"),
        Some("AMPLibraryAgent"),
    )
    .unwrap();
    mark_session_ended(&conn, "session-1", "2026-04-16T20:02:00Z", "completed").unwrap();

    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );
    let response = app
        .oneshot(
            Request::builder()
                .uri("/sessions/session-1/rankings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["groups"][0]["entries"][0]["label"], "Apple Music ×2");
    assert_eq!(payload["groups"][0]["entries"][0]["value_label"], "12.0 %");
    assert_eq!(payload["groups"][1]["entries"][0]["label"], "Apple Music ×2");
}

#[tokio::test]
async fn rankings_endpoint_keeps_app_group_label_when_primary_app_cpu_sample_is_stale() {
    let logical_processor_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .max(1);
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_process_sample_with_app_group(
        &conn,
        "session-1",
        "2026-04-16T20:01:30Z",
        "AppleMusic.exe",
        96296,
        Some("C:/Program Files/WindowsApps/AppleInc.AppleMusicWin_1.0.0.0_x64__nzyj5cx40ttqa/AppleMusic.exe"),
        Some(15112),
        Some(true),
        0.0,
        159_563_776,
        "top_memory",
        Some("pfn:AppleInc.AppleMusicWin_nzyj5cx40ttqa"),
        Some("Apple Music"),
    )
    .unwrap();
    insert_process_sample_with_app_group(
        &conn,
        "session-1",
        "2026-04-16T20:01:51Z",
        "AMPLibraryAgent.exe",
        74140,
        Some("C:/Program Files/WindowsApps/AppleInc.AppleMusicWin_1.0.0.0_x64__nzyj5cx40ttqa/AMPLibraryAgent.exe"),
        Some(2028),
        Some(false),
        logical_processor_count as f64 * 3.0,
        120_586_240,
        "top_cpu,top_memory",
        Some("pfn:AppleInc.AppleMusicWin_nzyj5cx40ttqa"),
        Some("AMPLibraryAgent"),
    )
    .unwrap();
    mark_session_ended(&conn, "session-1", "2026-04-16T20:02:00Z", "completed").unwrap();

    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );
    let response = app
        .oneshot(
            Request::builder()
                .uri("/sessions/session-1/rankings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["groups"][0]["entries"][0]["label"], "Apple Music");
    assert_eq!(payload["groups"][0]["entries"][0]["value_label"], "3.0 %");
    assert_eq!(payload["groups"][1]["entries"][0]["label"], "Apple Music ×2");
}

#[tokio::test]
async fn rankings_endpoint_excludes_shell_host_when_real_app_like_candidates_exist() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:10Z",
        "ForegroundWindowChanged",
        "chrome.exe",
        2222,
        "Docs - Chrome",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:05Z",
        "explorer.exe",
        100,
        Some("C:/Windows/explorer.exe"),
        Some(4),
        Some(true),
        92.0,
        2_147_483_648,
        "top_cpu,top_memory",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:06Z",
        "chrome.exe",
        2222,
        Some("C:/Program Files/Google/Chrome/chrome.exe"),
        Some(501),
        Some(true),
        41.5,
        805_306_368,
        "top_cpu,top_memory",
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
                .uri("/sessions/session-1/rankings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["groups"][0]["status"], "available");
    assert_eq!(payload["groups"][0]["entries"][0]["label"], "chrome.exe");
    assert!(payload["groups"][0]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .all(|entry| !entry["label"].as_str().unwrap().starts_with("explorer.exe")));
    assert_eq!(payload["groups"][1]["status"], "available");
    assert_eq!(payload["groups"][1]["entries"][0]["label"], "chrome.exe");
    assert!(payload["groups"][1]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .all(|entry| !entry["label"].as_str().unwrap().starts_with("explorer.exe")));
}

#[tokio::test]
async fn rankings_endpoint_excludes_shell_host_when_explorer_focus_title_is_empty() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:10Z",
        "ForegroundWindowChanged",
        "explorer.exe",
        100,
        "",
    )
    .unwrap();
    insert_event(
        &conn,
        "session-1",
        "2026-04-16T20:00:20Z",
        "ForegroundWindowChanged",
        "chrome.exe",
        2222,
        "Docs - Chrome",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:05Z",
        "explorer.exe",
        100,
        Some("C:/Windows/explorer.exe"),
        Some(4),
        Some(true),
        92.0,
        2_147_483_648,
        "top_cpu,top_memory",
    )
    .unwrap();
    insert_process_sample(
        &conn,
        "session-1",
        "2026-04-16T20:00:06Z",
        "chrome.exe",
        2222,
        Some("C:/Program Files/Google/Chrome/chrome.exe"),
        Some(501),
        Some(true),
        41.5,
        805_306_368,
        "top_cpu,top_memory",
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
                .uri("/sessions/session-1/rankings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["groups"][0]["entries"][0]["label"], "chrome.exe");
    assert_eq!(payload["groups"][1]["entries"][0]["label"], "chrome.exe");
    assert!(payload["groups"][0]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .all(|entry| !entry["label"].as_str().unwrap().starts_with("explorer.exe")));
    assert!(payload["groups"][1]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .all(|entry| !entry["label"].as_str().unwrap().starts_with("explorer.exe")));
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
async fn only_local_pages_can_read_recordings() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );

    for (origin, allowed) in [
        ("http://localhost:1420", true),
        ("http://tauri.localhost", true),
        ("https://example.com", false),
        ("null", false),
    ] {
        let request = Request::builder().uri("/sessions").header(header::ORIGIN, origin);
        let response = app.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
        let header = response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN);
        assert_eq!(header.is_some(), allowed, "{origin}");
    }

    for (host, status) in [("127.0.0.1:8787", 200), ("localhost:8787", 200), ("evil.example:8787", 403)] {
        let request = Request::builder().uri("/sessions").header(header::HOST, host);
        let response = app.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), status, "{host}");
    }
}

#[tokio::test]
async fn deletes_finished_sessions_but_not_the_running_one() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "finished", "2026-04-16T20:00:00Z").unwrap();
    mark_session_ended(&conn, "finished", "2026-04-16T20:05:00Z", "completed").unwrap();
    insert_session(&conn, "running", "2026-04-16T21:00:00Z").unwrap();
    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );

    for (session, status) in [("finished", 204), ("finished", 404), ("running", 409)] {
        let request = Request::builder().method("DELETE").uri(format!("/sessions/{session}"));
        let response = app.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), status, "{session}");
    }
}

#[tokio::test]
async fn review_window_limits_points_and_filters_metrics() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, "session-1", "2026-04-16T20:00:00Z").unwrap();
    for second in 0..60 {
        let timestamp = format!("2026-04-16T20:00:{second:02}Z");
        let value = if second == 33 { 95.0 } else { 50.0 };
        for key in ["cpu.package.temp", "cpu.core.0.temp", "gpu.load"] {
            insert_telemetry_sample(&conn, "session-1", &timestamp, key, value, "C", "valid").unwrap();
        }
    }
    let app = build_router(
        file.path().to_path_buf(),
        Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"])))),
    );
    let uri = "/sessions/session-1/review-window?max_points=10&metrics=cpu.package.temp,cpu.core.*";
    let response = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(payload["metric_series"].as_array().unwrap().len(), 2);
    let points = payload["metric_series"][1]["points"].as_array().unwrap();
    assert!(points.len() <= 10);
    assert!(points.iter().any(|point| point["value"] == 95.0));
    assert_eq!(payload["anomaly_spans"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn status_endpoint_returns_sampling_config_runtime_truth_and_data_source_statuses() {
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
    assert_eq!(payload["runtime"]["host_os"], std::env::consts::OS);
    assert_eq!(payload["runtime"]["host_is_windows"], cfg!(windows));
    assert_eq!(
        payload["runtime"]["capture_mode"],
        if cfg!(windows) {
            "windows-host"
        } else {
            "non-windows-preview"
        }
    );
    assert_eq!(
        payload["runtime"]["foreground_window_support"],
        if has_interactive_desktop() { "native" } else { "degraded" }
    );
    assert_eq!(payload["data_sources"]["process_events"], "healthy");
    assert_eq!(
        payload["data_sources"]["foreground_window"],
        if has_interactive_desktop() { "healthy" } else { "degraded" }
    );
    assert_eq!(payload["data_sources"]["hardware_probe"], "unknown");
}

#[tokio::test]
async fn shutdown_is_limited_to_local_callers() {
    let file = NamedTempFile::new().unwrap();
    let config = AppConfig::from_args(["recorder-agent", "--serve"]);
    let status = Arc::new(RwLock::new(RecorderRuntimeStatus::from_config(&config)));
    assert_eq!(status.read().await.data_sources.process_events, "disabled");
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::mpsc::channel(1);
    let app = build_router_with_shutdown(file.path().to_path_buf(), status, Some(shutdown_tx));
    let request = |origin: Option<&str>| {
        let builder = Request::builder().method("POST").uri("/shutdown");
        let builder = match origin {
            Some(origin) => builder.header(header::ORIGIN, origin),
            None => builder,
        };
        builder.body(Body::empty()).unwrap()
    };

    let foreign = app.clone().oneshot(request(Some("https://example.com"))).await.unwrap();
    assert_eq!(foreign.status(), 403);
    assert!(shutdown_rx.try_recv().is_err());

    assert_eq!(app.oneshot(request(None)).await.unwrap().status(), 202);
    assert!(shutdown_rx.try_recv().is_ok());
}
