use std::sync::Arc;

use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use recorder_agent::{
    api::build_router,
    app::runtime_status::RecorderRuntimeStatus,
    config::AppConfig,
    db::open_database,
    hardware::topology::CpuCore,
    session::{
        live::{
            end_foreground_activity, finish_recording, load_live_state, prepare_live_session,
            prune_live_session, save_live_range, start_recording, LIVE_SESSION_ID,
        },
        metric_series::MetricFilter,
        models::{ReviewTimeRange, ReviewWindow},
        storage::{
            insert_event, insert_process_sample, insert_telemetry_sample, list_sessions,
            load_process_samples, load_review_window, load_telemetry_samples,
        },
        tuning_storage::load_cpu_cores,
    },
};
use rusqlite::Connection;
use tempfile::NamedTempFile;
use tokio::sync::RwLock;
use tower::ServiceExt;

const NO_SIZE_LIMIT: i64 = i64::MAX;

fn at(minute: u32) -> String {
    format!("2026-04-16T20:{minute:02}:00+00:00")
}

/// 每分钟一个采样，共 30 分钟；第 3 分钟开始使用 Chrome。
fn seed_live(file: &NamedTempFile) -> Connection {
    let conn = open_database(file.path()).unwrap();
    let core = CpuCore { core_index: 0, ccd_index: Some(0), apic_core_id: 0, core_type: None };
    prepare_live_session(&conn, &at(0), &[core]).unwrap();
    insert_event(&conn, LIVE_SESSION_ID, &at(3), "ForegroundWindowChanged", "chrome.exe", 1, "bilibili")
        .unwrap();
    for minute in 0..30 {
        let (time, value) = (at(minute), f64::from(minute));
        insert_telemetry_sample(&conn, LIVE_SESSION_ID, &time, "cpu.package.temp", value, "C", "valid")
            .unwrap();
        insert_process_sample(
            &conn, LIVE_SESSION_ID, &time, "chrome.exe", 1, None, None, Some(true), 1.0, 1, "x",
        )
        .unwrap();
    }
    conn
}

fn temperatures(conn: &Connection, session_id: &str) -> Vec<f64> {
    load_telemetry_samples(conn, session_id, None, None)
        .unwrap()
        .iter()
        .map(|sample| sample.value)
        .collect()
}

fn window(conn: &Connection, session_id: &str, range: &ReviewTimeRange) -> ReviewWindow {
    load_review_window(conn, session_id, range, &MetricFilter::default(), 600).unwrap().unwrap()
}

#[test]
fn saves_recording_as_independent_session() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed_live(&file);
    assert!(list_sessions(&conn).unwrap().is_empty());

    start_recording(&conn, &at(10)).unwrap();
    start_recording(&conn, &at(12)).unwrap();
    let recording = finish_recording(&conn, Some(&at(14)), "completed").unwrap().unwrap();

    assert_eq!(load_live_state(&conn).unwrap().recording_since_utc, None);
    assert_eq!(finish_recording(&conn, None, "completed").unwrap(), None);
    let sessions = list_sessions(&conn).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].started_at_utc, at(10));
    assert_eq!(sessions[0].ended_at_utc, Some(at(14)));
    assert_eq!(load_cpu_cores(&conn, &recording).unwrap().len(), 1);

    // 清空实时数据后，录制仍然完整。
    prune_live_session(&conn, &at(59), NO_SIZE_LIMIT).unwrap();
    assert!(temperatures(&conn, LIVE_SESSION_ID).is_empty());
    assert_eq!(temperatures(&conn, &recording), [10.0, 11.0, 12.0, 13.0, 14.0]);
    assert_eq!(load_process_samples(&conn, &recording, None, None).unwrap().len(), 5);
    let activity = window(&conn, &recording, &ReviewTimeRange::default()).foreground_activity;
    assert_eq!((activity[0].title.as_str(), activity[0].start_at_utc.clone()), ("bilibili", at(10)));
}

#[test]
fn saves_recent_data_and_reports_empty_ranges() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed_live(&file);

    let recording = save_live_range(&conn, &at(25), &at(59)).unwrap().unwrap();

    assert_eq!(temperatures(&conn, &recording), [25.0, 26.0, 27.0, 28.0, 29.0]);
    assert_eq!(save_live_range(&conn, &at(40), &at(50)).unwrap(), None);
}

#[test]
fn pruning_respects_age_size_and_active_recording() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed_live(&file);

    prune_live_session(&conn, &at(5), NO_SIZE_LIMIT).unwrap();
    assert_eq!(temperatures(&conn, LIVE_SESSION_ID).len(), 25);

    start_recording(&conn, &at(8)).unwrap();
    prune_live_session(&conn, &at(20), 1).unwrap();
    assert_eq!(temperatures(&conn, LIVE_SESSION_ID)[0], 8.0);

    finish_recording(&conn, None, "completed").unwrap();
    prune_live_session(&conn, &at(0), 1).unwrap();
    assert!(temperatures(&conn, LIVE_SESSION_ID).len() <= 1);
}

#[test]
fn keeps_unfinished_recording_after_a_crash() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed_live(&file);
    start_recording(&conn, &at(20)).unwrap();

    let recovered = prepare_live_session(&conn, &at(45), &[]).unwrap().unwrap();

    assert_eq!(temperatures(&conn, &recovered).len(), 10);
    assert_eq!(list_sessions(&conn).unwrap()[0].end_reason, "recovered_after_crash");
    // 中断期间不算在使用 Chrome。
    let range = ReviewTimeRange { start_at_utc: Some(at(10)), end_at_utc: Some(at(50)) };
    let activity = window(&conn, LIVE_SESSION_ID, &range).foreground_activity;
    assert_eq!(activity.len(), 1);
    assert_eq!(activity[0].end_at_utc, at(29));
}

#[test]
fn pausing_ends_the_current_activity() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed_live(&file);

    end_foreground_activity(&conn, &at(6)).unwrap();

    let activity = window(&conn, LIVE_SESSION_ID, &ReviewTimeRange::default()).foreground_activity;
    assert_eq!(activity[0].end_at_utc, at(6));
}

#[tokio::test]
async fn controls_live_recording_over_http() {
    let file = NamedTempFile::new().unwrap();
    drop(seed_live(&file));
    let send = |args: &'static [&'static str], method: &'static str, uri: &'static str| {
        let status = RecorderRuntimeStatus::from_config(&AppConfig::from_args(args.iter().copied()));
        let router = build_router(file.path().to_path_buf(), Arc::new(RwLock::new(status)));
        async move {
            let request = Request::builder().method(method).uri(uri).body(Body::empty()).unwrap();
            let response = router.oneshot(request).await.unwrap();
            let status = response.status().as_u16();
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            (status, serde_json::from_slice::<serde_json::Value>(&body).unwrap_or_default())
        }
    };
    const RUNNING: &[&str] = &["recorder-agent"];
    const READ_ONLY: &[&str] = &["recorder-agent", "--serve"];

    assert_eq!(send(RUNNING, "POST", "/live/recording/start").await.0, 204);
    assert_eq!(send(RUNNING, "POST", "/live/pause").await.0, 204);
    let (_, live) = send(RUNNING, "GET", "/live").await;
    assert_eq!((live["is_running"].as_bool(), live["is_paused"].as_bool()), (Some(true), Some(true)));
    assert!(live["recording_since_utc"].is_string());
    assert!(live["used_bytes"].as_i64().unwrap() > 0);
    // 测试数据早于当前时间，因此这段录制没有内容。
    let (status, saved) = send(RUNNING, "POST", "/live/recording/stop").await;
    assert_eq!((status, saved["session_id"].is_null()), (200, true));

    assert_eq!(send(READ_ONLY, "POST", "/live/recording/start").await.0, 409);
    assert_eq!(send(READ_ONLY, "GET", "/live").await.1["is_running"], false);
}
