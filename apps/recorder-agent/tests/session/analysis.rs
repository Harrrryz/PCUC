use std::sync::Arc;

use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use recorder_agent::{
    api::build_router,
    app::runtime_status::RecorderRuntimeStatus,
    config::AppConfig,
    db::open_database,
    session::{
        analysis::{CurvePoint, RecordingAnalysis},
        app_usage::AppUsageReport,
        band_software::BandSoftware,
        review::logical_processor_count,
        storage::{
            insert_event, insert_process_sample_with_app_group, insert_session, insert_telemetry_sample,
            mark_session_ended,
        },
        tuning::LimitKind,
    },
};
use rusqlite::Connection;
use tempfile::NamedTempFile;
use tokio::sync::RwLock;
use tower::ServiceExt;

const SESSION: &str = "session-1";
const SECONDS: usize = 60;

fn at(second: usize) -> String {
    format!("2026-04-16T20:{:02}:{:02}Z", second / 60, second % 60)
}

fn insert_process(conn: &Connection, second: usize, name: &str, pid: u32, group: Option<&str>, percent: f64) {
    insert_process_sample_with_app_group(
        conn, SESSION, &at(second), name, pid, None, None, None, percent, 1, "top_cpu", group, group,
    )
    .unwrap();
}

/// 前 30 秒空闲，之后切换到 game：核心 0 冲到 5400 MHz，核心 1 一直休眠，杀毒软件同时开始扫描。
fn seed(file: &NamedTempFile) {
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, SESSION, &at(0)).unwrap();
    for (second, app) in [(0, "chrome.exe"), (30, "game.exe")] {
        insert_event(&conn, SESSION, &at(second), "ForegroundWindowChanged", app, 1, "window").unwrap();
    }
    for second in 0..SECONDS {
        let busy = second >= 30;
        for (key, value) in [
            ("cpu.core.0.clock", if busy { 5400.0 } else { 4000.0 }),
            ("cpu.core.0.c0_residency", if busy { 90.0 } else { 10.0 }),
            ("cpu.core.1.clock", 3700.0),
            ("cpu.core.1.c0_residency", 1.0),
            ("cpu.ppt.power", if busy { 124.0 } else { 40.0 }),
            ("cpu.ppt.limit", 125.0),
            ("cpu.package.temp", if busy { 70.0 } else { 50.0 }),
            ("raw.voltage.vcore", if busy { 1.2 } else { 1.0 }),
        ] {
            insert_telemetry_sample(&conn, SESSION, &at(second), key, value, "", "valid").unwrap();
        }
        insert_process(&conn, second, "chrome.exe", 1, Some("Google Chrome"), 10.0);
        insert_process(&conn, second, "chrome-gpu.exe", 2, Some("Google Chrome"), 5.0);
        if busy {
            insert_process(&conn, second, "game.exe", 3, None, 100.0);
            insert_process(&conn, second, "MsMpEng.exe", 4, None, 80.0);
        }
    }
    mark_session_ended(&conn, SESSION, &at(SECONDS), "completed").unwrap();
}

async fn get(file: &NamedTempFile, uri: &str) -> (StatusCode, Vec<u8>) {
    let status = RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"]));
    let app = build_router(file.path().to_path_buf(), Arc::new(RwLock::new(status)));
    let response = app.oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap()).await.unwrap();
    (response.status(), to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec())
}

#[tokio::test]
async fn analyses_what_each_core_and_limit_went_through() {
    let file = NamedTempFile::new().unwrap();
    seed(&file);

    let (status, body) = get(&file, &format!("/sessions/{SESSION}/analysis")).await;
    assert_eq!(status, StatusCode::OK);
    let analysis = serde_json::from_slice::<RecordingAnalysis>(&body).unwrap();

    assert_eq!(analysis.sampled_seconds, 60.0);
    assert_eq!(analysis.all_core_seconds, 0.0);
    assert_eq!(analysis.band_edges_mhz, [4600.0, 4800.0, 5000.0, 5200.0, 5400.0]);
    let core = &analysis.cores[0];
    assert_eq!((core.busy_seconds, core.jump_count, core.max_clock_mhz), (30.0, 1, Some(5400.0)));
    assert_eq!(core.band_seconds, [0.0, 0.0, 0.0, 0.0, 0.0, 30.0]);
    assert_eq!((analysis.cores[1].busy_seconds, analysis.cores[1].jump_count), (0.0, 0));

    let ppt = &analysis.limits[0];
    assert_eq!((ppt.kind, ppt.max, ppt.limit, ppt.reached_seconds), (LimitKind::Ppt, 124.0, Some(125.0), 30.0));
    let temperature = &analysis.limits[1];
    assert_eq!((temperature.kind, temperature.limit), (LimitKind::Temperature, None));

    // 空闲时没有忙碌的核心，不计入电压曲线。
    let point = |x, value| CurvePoint { x, sample_count: 30, low: value, median: value, high: value };
    assert_eq!(analysis.voltage_by_clock, [point(5450.0, 1.2)]);
    assert_eq!(analysis.temperature_by_power, [point(42.5, 50.0), point(122.5, 70.0)]);
}

#[tokio::test]
async fn compares_the_moments_before_and_after_switching_apps() {
    let file = NamedTempFile::new().unwrap();
    seed(&file);

    let (_, body) = get(&file, &format!("/sessions/{SESSION}/analysis")).await;
    let analysis = serde_json::from_slice::<RecordingAnalysis>(&body).unwrap();

    let app = |name: &str| analysis.foreground_apps.iter().find(|item| item.app == name).unwrap();
    // 录制开始时已经打开的软件不算切换。
    assert!(app("chrome.exe").switches.is_empty());
    assert_eq!(app("chrome.exe").average_power_watts, Some(40.0));
    let game = app("game.exe");
    assert_eq!((game.foreground_seconds, game.average_temperature_c), (30.0, Some(70.0)));
    let [switch] = game.switches.as_slice() else { panic!("expected one switch") };
    assert_eq!((switch.at_utc.clone(), switch.from_app.as_str()), (at(30), "chrome.exe"));
    assert_eq!(switch.power_change_watts, Some(84.0));
    assert_eq!(switch.temperature_change_c, Some(20.0));
    assert_eq!(switch.clock_change_mhz, Some(1400.0));
    // 只列出其他软件，占用没变的不列。
    assert_eq!(switch.other_increases.len(), 1);
    assert_eq!((switch.other_increases[0].app.as_str(), switch.other_increases[0].increase_percent), ("MsMpEng.exe", 80.0));
}

#[tokio::test]
async fn totals_cpu_usage_per_app_over_time() {
    let file = NamedTempFile::new().unwrap();
    seed(&file);

    let (status, body) = get(&file, &format!("/sessions/{SESSION}/app-usage")).await;
    assert_eq!(status, StatusCode::OK);
    let report = serde_json::from_slice::<AppUsageReport>(&body).unwrap();

    assert_eq!(report.bucket_ms, 1_000);
    let threads = logical_processor_count() as f64;
    let apps = report
        .apps
        .iter()
        .map(|item| (item.app.as_str(), (item.average_percent * threads).round()))
        .collect::<Vec<_>>();
    assert_eq!(apps, [("game.exe", 50.0), ("MsMpEng.exe", 40.0), ("Google Chrome", 15.0)]);
    // 没有记录到的时刻按 0 计算，没有采样的时间格为空。
    assert_eq!((report.apps[0].values[0], report.apps[0].values[30]), (Some(0.0), Some(100.0 / threads)));
    assert_eq!(report.others[SECONDS], None);

    let range = format!("start_at_utc={}&end_at_utc={}", at(40), at(49));
    let (_, body) = get(&file, &format!("/sessions/{SESSION}/app-usage?{range}")).await;
    let report = serde_json::from_slice::<AppUsageReport>(&body).unwrap();
    assert_eq!(((report.apps[0].average_percent * threads).round(), report.apps[0].values.len()), (100.0, 10));
}

#[tokio::test]
async fn lists_software_running_while_a_core_was_in_a_clock_band() {
    let file = NamedTempFile::new().unwrap();
    seed(&file);
    let uri = |core: u32, band: usize| format!("/sessions/{SESSION}/band-software?core={core}&band={band}");

    let (status, body) = get(&file, &uri(0, 5)).await;
    assert_eq!(status, StatusCode::OK);
    let software = serde_json::from_slice::<BandSoftware>(&body).unwrap();
    let threads = logical_processor_count() as f64;
    let apps = software
        .apps
        .iter()
        .map(|item| (item.app.as_str(), (item.average_percent * threads).round()))
        .collect::<Vec<_>>();
    assert_eq!(software.seconds, 30.0);
    assert_eq!(apps, [("game.exe", 100.0), ("MsMpEng.exe", 80.0), ("Google Chrome", 15.0)]);
    assert_eq!(software.foreground.len(), 1);
    assert_eq!((software.foreground[0].app.as_str(), software.foreground[0].seconds), ("game.exe", 30.0));

    // 空闲的核心没有停在任何频率段。
    let (_, body) = get(&file, &uri(1, 0)).await;
    let idle = serde_json::from_slice::<BandSoftware>(&body).unwrap();
    assert_eq!(idle, BandSoftware { seconds: 0.0, apps: vec![], foreground: vec![] });
    assert_eq!(get(&file, &uri(9, 0)).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn handles_recordings_without_hardware_data() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, SESSION, &at(0)).unwrap();

    let (status, body) = get(&file, &format!("/sessions/{SESSION}/analysis")).await;
    assert_eq!(status, StatusCode::OK);
    let analysis = serde_json::from_slice::<RecordingAnalysis>(&body).unwrap();
    assert!(analysis.cores.is_empty() && analysis.limits.is_empty() && analysis.foreground_apps.is_empty());
    for path in ["analysis", "app-usage"] {
        assert_eq!(get(&file, &format!("/sessions/missing/{path}")).await.0, StatusCode::NOT_FOUND);
    }
}

/// 前 10 秒忙；漏读 6 秒后又忙 4 秒；中断 1 分钟后再忙 5 秒。
#[tokio::test]
async fn counts_short_missed_readings_but_not_long_interruptions() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, SESSION, &at(0)).unwrap();
    for second in (0..10).chain(16..20).chain(80..85) {
        for (key, value) in [("cpu.core.0.clock", 5400.0), ("cpu.core.0.c0_residency", 95.0)] {
            insert_telemetry_sample(&conn, SESSION, &at(second), key, value, "", "valid").unwrap();
        }
    }
    mark_session_ended(&conn, SESSION, &at(85), "completed").unwrap();

    let (_, body) = get(&file, &format!("/sessions/{SESSION}/analysis")).await;
    let analysis = serde_json::from_slice::<RecordingAnalysis>(&body).unwrap();
    assert_eq!(analysis.cores[0].busy_seconds, 25.0);
}