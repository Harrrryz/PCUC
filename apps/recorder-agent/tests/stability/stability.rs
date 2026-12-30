use std::{fs, sync::Arc};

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
        live::{prepare_live_session, set_paused, LIVE_SESSION_ID},
        tuning::TuningProfile,
        tuning_storage::save_tuning_profile,
    },
    stability::{
        corecycler::{build_config, LogParser},
        storage::{
            apply_event, create_test, finish_test, load_results, load_unfinished_test, recover_test, CoreOutcome,
        },
        tools::{find_tool, resolve_tool, user_folders},
        worker::parse_score,
        TestPlan, Tool, WorkerEvent,
    },
};
use rusqlite::Connection;
use serde_json::{json, Value};
use tempfile::{tempdir, NamedTempFile};
use tokio::sync::RwLock;
use tower::ServiceExt;

const NOW: &str = "2026-04-16T20:00:00+00:00";

fn seed(file: &NamedTempFile) -> Connection {
    let conn = open_database(file.path()).unwrap();
    let cores = [0, 6].map(|index| CpuCore { core_index: index, ccd_index: None, apic_core_id: index, core_type: None });
    prepare_live_session(&conn, NOW, &cores).unwrap();
    set_offset(&conn, -30);
    conn
}

fn set_offset(conn: &Connection, offset: i32) {
    let profile = TuningProfile { core_offsets: [(6, offset)].into(), ..Default::default() };
    save_tuning_profile(conn, LIVE_SESSION_ID, &profile).unwrap();
}

fn plan(core_seconds: u32) -> TestPlan {
    TestPlan { multi_seconds: None, core_seconds, cores: vec![6] }
}

fn run(conn: &Connection, core_seconds: u32, outcome: Option<WorkerEvent>) -> i64 {
    let test_id = create_test(conn, &plan(core_seconds), NOW).unwrap();
    for event in [Some(WorkerEvent::CoreStarted { core: 6 }), outcome].into_iter().flatten() {
        apply_event(conn, test_id, &event, NOW).unwrap();
    }
    test_id
}

fn error() -> Option<WorkerEvent> {
    Some(WorkerEvent::CoreError { core: 6, message: "rounding".into() })
}

fn outcome(conn: &Connection) -> Option<(CoreOutcome, u32)> {
    load_results(conn).unwrap().cores.first().map(|core| (core.outcome, core.seconds))
}

#[test]
fn reads_core_results_from_the_corecycler_log() {
    let log = r#"
              +++ 20:19:44 - Set to Core 9 (CPU 18)
20:19:44 - Set to Core 0 (CPU 1)
           Running for 2 minutes...
              +   Test completed in 00h 00m 01s
           Test completed in 00h 02m 00s
20:21:50 - Set to Core 6 (CPU 12)
ERROR: 20:22:10
ERROR: There has been an error while running Prime95!
ERROR: At Core 6 (CPU 12)
ERROR MESSAGE: FATAL ERROR: Rounding was 0.5, expected less than 0.4
20:22:20 - Set to Core 11 (CPU 22)
ERROR: At Core 11 (CPU 22)
ERROR MESSAGE: The Prime95 process doesn't use enough CPU power anymore
NOTE: A "CPULOAD" error is thrown when the stress test program doesn't fully utilize the tested core
FATAL ERROR: Could not find Prime95!"#;
    let mut parser = LogParser::default();
    let events = log.lines().filter_map(|line| parser.parse(line)).collect::<Vec<_>>();

    assert_eq!(
        events,
        [
            WorkerEvent::CoreStarted { core: 0 },
            WorkerEvent::CorePassed { core: 0 },
            WorkerEvent::CoreStarted { core: 6 },
            WorkerEvent::CoreError {
                core: 6,
                message: "FATAL ERROR: Rounding was 0.5, expected less than 0.4".into(),
            },
            WorkerEvent::CoreStarted { core: 11 },
            WorkerEvent::CoreError {
                core: 11,
                message: "The Prime95 process doesn't use enough CPU power anymore".into(),
            },
            WorkerEvent::CoreLowLoad { core: 11 },
            WorkerEvent::Failed { message: "CoreCycler error: Could not find Prime95!".into() },
        ]
    );
}

#[test]
fn never_lets_corecycler_change_offsets() {
    let config = build_config(
        "[General]\nruntimePerCore = 6m\n# coreTestOrder = x\ncoreTestOrder = Default\n[AutomaticTestMode]\nenableAutomaticAdjustment = 1\nmode = SSE",
        &[6, 11],
        120,
    );
    assert_eq!(
        config.lines().collect::<Vec<_>>(),
        [
            "[General]",
            "runtimePerCore = 120s",
            "# coreTestOrder = x",
            "coreTestOrder = 6, 11",
            "[AutomaticTestMode]",
            "enableAutomaticAdjustment = 0",
            "mode = SSE",
        ]
    );
}

#[test]
fn reads_the_final_cinebench_score() {
    assert_eq!(parse_score("CB 27813.23 (0.00)\r"), Some(27813.23));
    assert_eq!(parse_score("CB 0.00 (0.00)"), None);
    assert_eq!(parse_score("Values: {27752.252} -> Avg/Deviation: 27775.367/585.664"), None);
}

#[test]
fn keeps_failures_until_the_offset_changes() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed(&file);
    let passed = || Some(WorkerEvent::CorePassed { core: 6 });

    run(&conn, 360, passed());
    run(&conn, 120, passed());
    assert_eq!(outcome(&conn), Some((CoreOutcome::Passed, 360)));
    run(&conn, 360, Some(WorkerEvent::CoreLowLoad { core: 6 }));
    assert_eq!(outcome(&conn), Some((CoreOutcome::Passed, 360)));
    run(&conn, 120, error());
    run(&conn, 360, passed());
    let core = load_results(&conn).unwrap().cores.remove(0);
    assert_eq!((core.outcome, core.message.as_deref(), core.bios_offset), (CoreOutcome::Error, Some("rounding"), Some(-30)));

    set_offset(&conn, -25);
    run(&conn, 120, passed());
    assert_eq!(outcome(&conn), Some((CoreOutcome::Passed, 120)));
}

#[test]
fn blames_the_running_core_only_after_a_crash() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed(&file);

    let interrupted = run(&conn, 120, None);
    assert_eq!(load_unfinished_test(&conn).unwrap(), Some((interrupted, NOW.to_string())));
    recover_test(&conn, interrupted, false, None).unwrap();
    assert_eq!(load_unfinished_test(&conn).unwrap(), None);
    assert_eq!(outcome(&conn), None);

    let crashed = run(&conn, 120, None);
    recover_test(&conn, crashed, true, Some("recording")).unwrap();
    let results = load_results(&conn).unwrap();
    let last_test = results.last_test.unwrap();
    assert_eq!((last_test.status.as_str(), last_test.crashed_core), ("crashed", Some(6)));
    assert_eq!(results.cores[0].outcome, CoreOutcome::Crashed);
    assert_eq!(results.session_ids, ["recording"]);
}

#[test]
fn stopping_keeps_finished_cores_and_the_score() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed(&file);
    let test_id = run(&conn, 120, Some(WorkerEvent::CorePassed { core: 6 }));
    for event in [WorkerEvent::Score { value: 27813.23 }, WorkerEvent::CoreStarted { core: 0 }] {
        apply_event(&conn, test_id, &event, NOW).unwrap();
    }
    finish_test(&conn, test_id, "stopped", None, None).unwrap();

    let results = load_results(&conn).unwrap();
    assert_eq!(results.cores.iter().map(|core| core.core_index).collect::<Vec<_>>(), [6]);
    assert_eq!(results.score.unwrap().value, 27813.23);
}

#[test]
fn finds_corecycler_in_a_folder_only_when_complete() {
    let directory = tempdir().unwrap();
    let root = directory.path().join("CoreCycler-v0.11");
    let script = root.join("script-corecycler.ps1");
    fs::create_dir_all(root.join(r"test_programs\p95")).unwrap();
    fs::create_dir_all(root.join("tools")).unwrap();
    fs::write(&script, "").unwrap();
    fs::write(root.join(r"test_programs\p95\prime95.exe"), "").unwrap();
    assert_eq!(resolve_tool(Tool::Corecycler, directory.path()), None);

    fs::write(root.join(r"tools\APICID.exe"), "").unwrap();
    assert_eq!(resolve_tool(Tool::Corecycler, directory.path()), Some(script.clone()));
    assert_eq!(resolve_tool(Tool::Corecycler, &script), Some(script));

    // 没有版本信息的同名文件不是 R23。
    fs::write(directory.path().join("Cinebench.exe"), "").unwrap();
    assert_eq!(resolve_tool(Tool::Cinebench, directory.path()), None);
}

#[cfg(windows)]
#[test]
fn asks_windows_where_the_user_folders_are() {
    let folders = user_folders();
    println!("{folders:?} {:?}", Tool::ALL.map(|tool| find_tool(tool, None)));
    assert_eq!(folders.len(), 3);
    assert!(folders.iter().all(|folder| folder.is_absolute()));
}

#[test]
fn rejects_unreasonable_plans() {
    assert!(plan(120).validate().is_ok());
    assert!(plan(5).validate().is_err());
    assert!(TestPlan { cores: vec![6, 6], ..plan(120) }.validate().is_err());
    assert!(TestPlan { cores: vec![], ..plan(120) }.validate().is_err());
    assert!(TestPlan { multi_seconds: Some(9_999), ..plan(120) }.validate().is_err());
}

#[tokio::test]
async fn explains_why_a_test_cannot_start() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed(&file);
    let request = |method: &str, uri: &str, body: Value| {
        let status = RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"]));
        let app = build_router(file.path().to_path_buf(), Arc::new(RwLock::new(status)));
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        async move {
            let response = app.oneshot(request).await.unwrap();
            let status = response.status().as_u16();
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            (status, String::from_utf8(body.to_vec()).unwrap())
        }
    };
    let start = |core: u32| json!({ "multi_seconds": null, "core_seconds": 120, "cores": [core] });

    assert_eq!(request("POST", "/stability/start", start(3)).await, (409, "There is no such core".into()));
    set_paused(&conn, true).unwrap();
    assert_eq!(request("POST", "/stability/start", start(6)).await, (409, "Logging is paused. Resume logging first.".into()));
    let missing = json!({ "path": file.path() });
    assert_eq!(request("PUT", "/stability/tools/corecycler", missing).await, (409, "CoreCycler isn't here".into()));
    let (status, body) = request("GET", "/stability", Value::Null).await;
    let body = serde_json::from_str::<Value>(&body).unwrap();
    assert_eq!((status, &body["active"], &body["last_test"]), (200, &Value::Null, &Value::Null));
}
