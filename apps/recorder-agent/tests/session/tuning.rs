use std::{collections::BTreeMap, sync::Arc};

use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    Router,
};
use recorder_agent::{
    api::build_router,
    app::runtime_status::RecorderRuntimeStatus,
    config::AppConfig,
    db::open_database,
    hardware::{topology::{CoreType, CpuCore}, whea::HardwareError},
    session::{
        storage::{insert_session, insert_telemetry_sample},
        tuning::TuningProfile,
        tuning_storage::{
            insert_cpu_cores, insert_hardware_errors, load_hardware_errors, load_last_incomplete_session,
        },
    },
};
use serde_json::{json, Value};
use tempfile::NamedTempFile;
use tokio::sync::RwLock;
use tower::ServiceExt;

const SESSION: &str = "session-1";

fn hardware_error(record_id: u64, core_index: Option<u32>) -> HardwareError {
    HardwareError {
        record_id,
        timestamp_utc: "2026-04-16T20:00:03+00:00".into(),
        event_id: 19,
        severity: "corrected".into(),
        component: "cpu".into(),
        error_type: None,
        apic_id: None,
        core_index,
    }
}

/// 4 个核心满载 5 个采样、休眠 5 个采样，其中核心 2 频率偏低。
/// 前 30 秒全核满载，后 10 秒空闲。
const LOADED_SECONDS: u32 = 30;
const TOTAL_SECONDS: u32 = 40;

fn at(second: u32) -> String {
    format!("2026-04-16T20:{:02}:{:02}Z", second / 60, second % 60)
}

fn seed_session(file: &NamedTempFile, session_id: &str, clock_offset: f64) {
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, session_id, "2026-04-16T20:00:00Z").unwrap();
    let cores = (0..4)
        .map(|index| CpuCore { core_index: index, ccd_index: Some(0), apic_core_id: index, core_type: None })
        .collect::<Vec<_>>();
    insert_cpu_cores(&conn, session_id, &cores).unwrap();

    for second in 0..TOTAL_SECONDS {
        let timestamp = at(second);
        let loaded = second < LOADED_SECONDS;
        let vcore = if loaded { 1.18 } else { 0.9 };
        insert_telemetry_sample(&conn, session_id, &timestamp, "raw.voltage.vcore", vcore, "V", "valid").unwrap();
        for core in 0..4 {
            let clock = if core == 2 { 5000.0 } else { 5400.0 } + clock_offset;
            for (metric, value) in [
                ("c0_residency", if loaded { 100.0 } else { 0.0 }),
                ("effective_clock", if loaded { clock } else { 0.0 }),
                ("vid", if loaded { 1.2 } else { 0.4 }),
                ("temp", if loaded { 75.0 } else { 40.0 }),
            ] {
                let key = format!("cpu.core.{core}.{metric}");
                let quality = if metric == "vid" { "unsupported" } else { "valid" };
                insert_telemetry_sample(&conn, session_id, &timestamp, &key, value, "", quality).unwrap();
            }
        }
    }
}

fn app(file: &NamedTempFile) -> Router {
    let status = RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"]));
    build_router(file.path().to_path_buf(), Arc::new(RwLock::new(status)))
}

async fn send(app: Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn summarizes_each_core_under_load() {
    let file = NamedTempFile::new().unwrap();
    seed_session(&file, SESSION, 0.0);
    let conn = open_database(file.path()).unwrap();
    let errors = [hardware_error(1, Some(2)), hardware_error(2, None)];
    assert_eq!(insert_hardware_errors(&conn, SESSION, &errors).unwrap(), 2);
    assert_eq!(insert_hardware_errors(&conn, SESSION, &errors).unwrap(), 0);
    assert_eq!(load_hardware_errors(&conn, SESSION).unwrap(), errors);

    let profile = json!({ "note": "CO test", "core_offsets": { "2": -30 } });
    let uri = format!("/sessions/{SESSION}/tuning-profile");
    let (status, _) = send(app(&file), Method::PUT, &uri, Some(profile.clone())).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(send(app(&file), Method::GET, &uri, None).await.1, profile);

    let (status, report) =
        send(app(&file), Method::GET, &format!("/sessions/{SESSION}/core-tuning"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["cores"].as_array().unwrap().len(), 4);
    let core = &report["cores"][2];
    assert_eq!(core["bios_offset"], -30);
    assert_eq!(core["sample_count"], TOTAL_SECONDS);
    assert_eq!(core["loaded_sample_count"], LOADED_SECONDS);
    assert_eq!(core["loaded_effective_clock_mhz"], 5000.0);
    assert_eq!(core["max_temperature_c"], 75.0);
    assert_eq!(core["loaded_vid_volts"], Value::Null);
    assert!((core["loaded_board_vcore_volts"].as_f64().unwrap() - 1.18).abs() < 1e-9);
    assert_eq!(core["hardware_error_count"], 1);
    assert_eq!(core["clock_below_peers"], true);
    assert_eq!(report["cores"][0]["clock_below_peers"], false);
    assert_eq!(report["unassigned_hardware_error_count"], 1);
}

/// Intel 混合架构：E 核频率本来就低，只和 E 核比；功耗上限是 PL1、PL2。
#[tokio::test]
async fn compares_efficient_cores_only_with_each_other() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    insert_session(&conn, SESSION, "2026-04-16T20:00:00Z").unwrap();
    let cores = (0..6)
        .map(|index| CpuCore {
            core_index: index,
            ccd_index: None,
            apic_core_id: index * 4,
            core_type: Some(if index < 3 { CoreType::Performance } else { CoreType::Efficient }),
        })
        .collect::<Vec<_>>();
    insert_cpu_cores(&conn, SESSION, &cores).unwrap();
    for second in 0..LOADED_SECONDS {
        let insert = |key: &str, value: f64| {
            insert_telemetry_sample(&conn, SESSION, &at(second), key, value, "", "valid").unwrap();
        };
        insert("cpu.package.power", 124.0);
        insert("cpu.pl1.limit", 125.0);
        insert("cpu.pl2.limit", 253.0);
        for core in 0..6 {
            // 最后一个 E 核比其他 E 核慢。
            let clock = [5500.0, 5500.0, 5500.0, 4300.0, 4300.0, 4000.0][core];
            insert(&format!("cpu.core.{core}.c0_residency"), 100.0);
            insert(&format!("cpu.core.{core}.effective_clock"), clock);
        }
    }

    let (status, report) = send(app(&file), Method::GET, "/sessions/session-1/core-tuning", None).await;
    assert_eq!(status, StatusCode::OK);
    let read = |field: &str| report["cores"].as_array().unwrap().iter().map(|core| core[field].clone()).collect::<Vec<_>>();
    assert_eq!(read("clock_below_peers"), [false, false, false, false, false, true].map(Value::from));
    assert_eq!(read("core_type")[2..4], ["performance", "efficient"].map(Value::from));
    let limits = report["cpu_limits"]["limits"].as_array().unwrap();
    assert_eq!(
        limits.iter().map(|limit| (limit["kind"].clone(), limit["reached_percent"].clone())).collect::<Vec<_>>(),
        [(json!("pl1"), json!(100.0)), (json!("pl2"), json!(0.0))]
    );
}

#[tokio::test]
async fn reports_which_limit_holds_back_all_core_load() {
    let file = NamedTempFile::new().unwrap();
    seed_session(&file, SESSION, 0.0);
    let uri = format!("/sessions/{SESSION}/core-tuning");
    let (_, without_limits) = send(app(&file), Method::GET, &uri, None).await;
    assert_eq!(without_limits["cpu_limits"], json!({ "loaded_sample_count": 0, "limits": [], "max_clock_mhz": null }));

    let conn = open_database(file.path()).unwrap();
    for second in 0..TOTAL_SECONDS {
        let timestamp = at(second);
        // 前 24 秒碰到功耗上限；休眠期间的高温不算。
        let power = if second < 24 { 160.0 } else { 100.0 };
        let temperature = if second < LOADED_SECONDS { 80.0 } else { 95.0 };
        for (key, value) in [
            ("cpu.ppt.power", power),
            ("cpu.ppt.limit", 162.0),
            ("cpu.package.temp", temperature),
            ("cpu.temp.limit", 95.0),
            ("cpu.clock.limit", 5650.0),
        ] {
            insert_telemetry_sample(&conn, SESSION, &timestamp, key, value, "", "valid").unwrap();
        }
    }

    let (_, report) = send(app(&file), Method::GET, &uri, None).await;
    assert_eq!(
        report["cpu_limits"],
        json!({
            "loaded_sample_count": LOADED_SECONDS,
            "limits": [
                { "kind": "ppt", "limit": 162.0, "loaded_average": 148.0, "loaded_max": 160.0, "reached_percent": 80.0 },
                { "kind": "temperature", "limit": 95.0, "loaded_average": 80.0, "loaded_max": 80.0, "reached_percent": 0.0 },
            ],
            "max_clock_mhz": 5650.0,
        })
    );
}

#[tokio::test]
async fn ignores_single_core_boost_when_comparing_clocks() {
    let file = NamedTempFile::new().unwrap();
    seed_session(&file, SESSION, 0.0);
    let conn = open_database(file.path()).unwrap();
    // 核心 0 单独满载时频率更高，不能算作其他核心偏低。
    for second in TOTAL_SECONDS..TOTAL_SECONDS + 60 {
        let timestamp = at(second);
        for (metric, value) in [("c0_residency", 100.0), ("effective_clock", 5900.0)] {
            let key = format!("cpu.core.0.{metric}");
            insert_telemetry_sample(&conn, SESSION, &timestamp, &key, value, "", "valid").unwrap();
        }
    }

    let (_, report) = send(app(&file), Method::GET, &format!("/sessions/{SESSION}/core-tuning"), None).await;

    assert!(report["cores"][0]["loaded_effective_clock_mhz"].as_f64().unwrap() > 5700.0);
    assert_eq!(report["cores"][0]["shared_load_clock_mhz"], 5400.0);
    assert_eq!(report["cores"][1]["clock_below_peers"], false);
    assert_eq!(report["cores"][2]["clock_below_peers"], true);

    // 只有几秒满载数据时不下结论。
    let uri = format!("/sessions/{SESSION}/core-tuning?end_at_utc={}", at(10));
    let (_, short) = send(app(&file), Method::GET, &uri, None).await;
    assert_eq!(short["cores"][2]["clock_below_peers"], Value::Null);
}

#[test]
fn prefers_detected_offsets_and_remembers_when_they_changed() {
    let offsets = |value: i32| BTreeMap::from([(0, value)]);
    let profile = |note: &str, value: i32, since: Option<&str>| TuningProfile {
        note: note.into(),
        core_offsets: offsets(value),
        offsets_since_utc: since.map(Into::into),
    };

    let first = TuningProfile::resolve(profile("旧", -10, None), Some(profile("PBO", -15, None)), Some(offsets(-25)), "t1");
    assert_eq!(first, profile("PBO", -25, Some("t1")));
    let unchanged = TuningProfile::resolve(first.clone(), None, Some(offsets(-25)), "t2");
    assert_eq!(unchanged, first);
    let changed = TuningProfile::resolve(first.clone(), None, Some(offsets(-20)), "t3");
    assert_eq!(changed, profile("PBO", -20, Some("t3")));

    // 读不到时不沿用上次自动读取的值，但保留手动填写的值。
    assert!(TuningProfile::resolve(first, None, None, "t4").core_offsets.is_empty());
    let manual = profile("手动", -10, None);
    assert_eq!(TuningProfile::resolve(manual.clone(), None, None, "t4"), manual);
}

#[tokio::test]
async fn compares_two_sessions() {
    let file = NamedTempFile::new().unwrap();
    seed_session(&file, "before", 0.0);
    seed_session(&file, "after", 50.0);

    let (status, comparison) = send(
        app(&file),
        Method::GET,
        "/core-tuning/compare?base=before&target=after",
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(comparison["cores"][0]["loaded_effective_clock_mhz"], 50.0);
    assert_eq!(comparison["cores"][0]["hardware_error_count"], 0);
    assert_eq!(comparison["cores"][0]["bios_offset"], Value::Null);
    let missing = send(app(&file), Method::GET, "/core-tuning/compare?base=before&target=x", None).await;
    assert_eq!(missing.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn rejects_invalid_profiles_and_unknown_sessions() {
    let file = NamedTempFile::new().unwrap();
    seed_session(&file, SESSION, 0.0);
    let invalid = json!({ "core_offsets": { "0": 99999 } });

    let known = format!("/sessions/{SESSION}/tuning-profile");
    assert_eq!(send(app(&file), Method::PUT, &known, Some(invalid)).await.0, StatusCode::BAD_REQUEST);
    let unknown = "/sessions/missing/tuning-profile";
    assert_eq!(send(app(&file), Method::PUT, unknown, Some(json!({}))).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_local_pages_may_write_across_origins() {
    let file = NamedTempFile::new().unwrap();
    seed_session(&file, SESSION, 0.0);

    for (origin, allowed) in [
        ("http://localhost:1420", true),
        ("http://tauri.localhost", true),
        ("https://example.com", false),
        ("https://localhost.example.com", false),
    ] {
        let request = Request::builder()
            .method(Method::OPTIONS)
            .uri(format!("/sessions/{SESSION}/tuning-profile"))
            .header(header::ORIGIN, origin)
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "PUT")
            .body(Body::empty())
            .unwrap();
        let response = app(&file).oneshot(request).await.unwrap();
        let header = response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN);
        assert_eq!(header.is_some(), allowed, "{origin}");
    }
}

#[test]
fn finds_last_activity_of_incomplete_session() {
    let file = NamedTempFile::new().unwrap();
    seed_session(&file, SESSION, 0.0);
    let conn = open_database(file.path()).unwrap();

    let session = load_last_incomplete_session(&conn).unwrap().unwrap();

    assert_eq!(session.0, SESSION);
    assert_eq!(session.2, at(TOTAL_SECONDS - 1));
}
