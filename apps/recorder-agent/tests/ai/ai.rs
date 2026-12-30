use std::sync::{Arc, Mutex};

use axum::{
    body::{to_bytes, Body},
    extract::State,
    http::{HeaderMap, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use recorder_agent::{
    ai::{
        data::{run_tool, ToolContext},
        settings::{load_connector, load_settings, save_settings, AiSettingsUpdate},
    },
    api::build_router,
    app::runtime_status::RecorderRuntimeStatus,
    config::AppConfig,
    db::open_database,
    hardware::{platform::Platform, topology::CpuCore},
    session::{
        live::{prepare_live_session, set_paused, LIVE_SESSION_ID},
        storage::{insert_event, insert_telemetry_sample},
    },
    stability::manager::StabilityManager,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use tempfile::NamedTempFile;
use tokio::{net::TcpListener, sync::RwLock};
use tower::ServiceExt;

const KEY: &str = "sk-test-0123456789";

fn update(base_url: &str, api_key: Option<&str>) -> AiSettingsUpdate {
    AiSettingsUpdate {
        base_url: base_url.into(),
        model: "test-model".into(),
        about: "风冷，想安静".into(),
        api_key: api_key.map(str::to_string),
    }
}

fn seed(file: &NamedTempFile) -> Connection {
    let conn = open_database(file.path()).unwrap();
    let now = chrono::Utc::now();
    let core = CpuCore { core_index: 0, ccd_index: Some(0), apic_core_id: 0, core_type: None };
    prepare_live_session(&conn, &now.to_rfc3339(), &[core]).unwrap();
    insert_event(&conn, LIVE_SESSION_ID, &now.to_rfc3339(), "ForegroundWindowChanged", "chrome.exe", 1, "私人标题")
        .unwrap();
    for second in 0..10 {
        let at = (now - chrono::Duration::seconds(10 - second)).to_rfc3339();
        for (key, value, unit) in [("cpu.package.temp", 50.123, "C"), ("raw.fan.cpu_fan", 950.0, "RPM")] {
            insert_telemetry_sample(&conn, LIVE_SESSION_ID, &at, key, value, unit, "valid").unwrap();
        }
    }
    conn
}

fn context(file: &NamedTempFile) -> ToolContext {
    ToolContext {
        db_path: file.path().to_path_buf(),
        cpu_name: "Ryzen".into(),
        platform: Platform::from_cpu_name("AMD Ryzen"),
        stability: StabilityManager::new(file.path().to_path_buf()),
        is_read_only: false,
    }
}

#[test]
fn queries_the_whole_database_without_writing_or_leaking() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed(&file);
    conn.execute("INSERT INTO ai_settings(id, base_url, model, about, api_key) VALUES (1, 'u', 'm', '', 'secret')", [])
        .unwrap();
    let context = context(&file);
    let query = |sql: &str| run_tool(&context, "query_database", &json!({ "sql": sql }).to_string());

    let structure = run_tool(&context, "get_database_structure", "{}");
    assert!(structure["columns"]["telemetry"].as_str().unwrap().contains("timestamp_utc"));
    assert!(structure["columns"]["ai_settings"].is_null());
    assert!(structure["metric_keys"].as_array().unwrap().contains(&json!("raw.fan.cpu_fan RPM")));

    let average = query("SELECT key, ROUND(AVG(value), 1) FROM telemetry WHERE session_id = 'live' GROUP BY key ORDER BY key");
    assert_eq!(average["rows"], json!([["cpu.package.temp", 50.1], ["raw.fan.cpu_fan", 950.0]]));
    // 标题显示为空，不管直接查还是换个写法。
    for sql in [
        "SELECT process_name, details FROM events WHERE event_type = 'ForegroundWindowChanged' AND process_name = 'chrome.exe'",
        "WITH e AS (SELECT process_name AS a, upper(details) AS b FROM events) SELECT a, b FROM e WHERE a = 'chrome.exe'",
    ] {
        assert_eq!(query(sql)["rows"], json!([["chrome.exe", null]]), "{sql}");
    }
    for sql in [
        "SELECT api_key FROM ai_settings",
        "SELECT * FROM (SELECT hex(api_key) FROM ai_settings)",
        "DELETE FROM sessions",
        "UPDATE live_state SET is_paused = 1",
        "ATTACH DATABASE 'C:/other.db' AS other",
        "PRAGMA journal_mode = DELETE",
        "CREATE TEMP TABLE t(a)",
        "SELECT nothing FROM telemetry",
    ] {
        assert!(query(sql)["error"].is_string(), "{sql}");
    }

    let many = query("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000) SELECT i FROM n");
    assert_eq!(many["rows"].as_array().unwrap().len(), 200);
    assert!(many["note"].is_string());
}

/// 这里只测被拒绝的情况，真正开始会占满这台电脑。
#[test]
fn explains_why_a_requested_test_did_not_start() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed(&file);
    let context = context(&file);
    let start = |context: &ToolContext, cores: &str| {
        let arguments = format!(r#"{{"content":"single","duration":"quick","cores":{cores}}}"#);
        run_tool(context, "start_test", &arguments)["error"].as_str().unwrap().to_string()
    };

    assert_eq!(start(&context, "[7]"), "There is no such core");
    assert_eq!(start(&context, "[0,0]"), "The same core is listed twice");
    set_paused(&conn, true).unwrap();
    assert_eq!(start(&context, "[]"), "Logging is paused. Resume logging first.");
    assert!(start(&ToolContext { is_read_only: true, ..context.clone() }, "[0]").contains("view-only"));
    assert!(run_tool(&context, "start_test", r#"{"content":"everything"}"#)["error"].is_string());
    assert_eq!(run_tool(&context, "stop_test", "{}")["stopped"], true);
}

#[cfg(windows)]
#[test]
fn encrypts_the_key_and_never_sends_it_to_another_server() {
    let file = NamedTempFile::new().unwrap();
    let conn = open_database(file.path()).unwrap();
    assert_eq!(load_settings(&conn).unwrap().base_url, "https://api.deepseek.com");
    assert!(load_connector(&conn).unwrap().is_err());

    let address = "https://api.deepseek.com/";
    save_settings(&conn, update(address, Some(&format!(" {KEY}\n")))).unwrap().unwrap();
    save_settings(&conn, update(address, None)).unwrap().unwrap();
    assert!(load_settings(&conn).unwrap().has_key);
    let connector = load_connector(&conn).unwrap().ok().unwrap();
    assert_eq!(connector.api_key.as_deref(), Some(KEY));
    assert_eq!(connector.chat_url.as_str(), "https://api.deepseek.com/chat/completions");
    let stored = conn.query_row("SELECT api_key FROM ai_settings", [], |row| row.get::<_, Vec<u8>>(0)).unwrap();
    assert!(!stored.windows(KEY.len()).any(|part| part == KEY.as_bytes()));

    assert!(save_settings(&conn, update("https://evil.example", None)).unwrap().is_err());
    assert!(save_settings(&conn, update("http://api.deepseek.com", Some(KEY))).unwrap().is_err());
    assert_eq!(load_settings(&conn).unwrap().base_url, "https://api.deepseek.com");
    // 本机的模型不需要 key，也不会收到原来的 key。
    save_settings(&conn, update("http://localhost:11434/v1", None)).unwrap().unwrap();
    assert_eq!(load_connector(&conn).unwrap().ok().unwrap().api_key, None);
}

#[test]
fn tools_leave_out_window_titles_and_explain_mistakes() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed(&file);
    let context = context(&file);
    let run = |name: &str, arguments: &str| run_tool(&context, name, arguments);

    let overview = run("get_overview", "");
    assert_eq!(overview["cpu"], "Ryzen");
    let unreadable = overview["cannot_read"].as_array().unwrap();
    assert!(unreadable.contains(&json!("风扇百分比")) && !unreadable.contains(&json!("Fan speed")));
    assert_eq!(overview["current_readings"]["cpu.package.temp"], "50.1 C");
    assert_eq!(run("get_fans", "{}")["fans"][0]["by_temperature"][0]["rpm"], 950.0);
    for name in ["get_cores", "get_analysis", "get_temperature_rises"] {
        let result = run(name, "{}");
        assert!(result["error"].is_null(), "{name}: {result}");
        assert!(!result.to_string().contains("私人标题"));
    }
    assert!(run("get_cores", r#"{"recording_id":"missing"}"#)["error"].as_str().unwrap().contains("No such recording"));
    assert!(run("delete_everything", "{}")["error"].is_string());
    drop(conn);
}

type Requests = Arc<Mutex<Vec<(HeaderMap, Value)>>>;

/// 第一次要求查询数据，第二次回答；把一个汉字拆在两段里发送。
async fn fake_ai(State(requests): State<Requests>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let round = {
        let mut requests = requests.lock().unwrap();
        requests.push((headers, body.clone()));
        requests.len()
    };
    let line = |delta: Value, reason: Value| {
        format!("data: {}\n\n", json!({ "choices": [{ "delta": delta, "finish_reason": reason }] }))
    };
    let text = match (body["model"].as_str(), round) {
        (Some("broke"), _) => return (StatusCode::PAYMENT_REQUIRED, "").into_response(),
        (Some("cut"), _) => line(json!({ "content": "说到一半" }), Value::Null),
        (_, 1) => [
            line(json!({ "reasoning_content": "先看" }), Value::Null),
            line(json!({ "reasoning_content": "概况" }), Value::Null),
            line(json!({ "tool_calls": [{ "index": 0, "id": "c1", "function": { "name": "get_overview", "arguments": "{" } }] }), Value::Null),
            line(json!({ "tool_calls": [{ "index": 0, "function": { "arguments": "}" } }] }), json!("tool_calls")),
            "data: [DONE]\n\n".to_string(),
        ]
        .concat(),
        _ => [
            line(json!({ "content": "现在" }), Value::Null),
            line(json!({ "content": "50°C" }), json!("stop")),
            "data: [DONE]\n\n".to_string(),
        ]
        .concat(),
    };
    let bytes = text.into_bytes();
    let middle = bytes.iter().position(|byte| *byte >= 0x80).map_or(1, |index| index + 1);
    let parts = [bytes[..middle].to_vec(), bytes[middle..].to_vec()].map(Ok::<_, std::io::Error>);
    Body::from_stream(futures_util::stream::iter(parts)).into_response()
}

async fn start_fake_ai() -> (String, Requests) {
    let requests = Requests::default();
    let app = Router::new().route("/v1/chat/completions", post(fake_ai)).with_state(requests.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, requests)
}

async fn ask(file: &NamedTempFile, messages: Value) -> (u16, Vec<Value>, String) {
    let status = RecorderRuntimeStatus::from_config(&AppConfig::from_args(["recorder-agent"]));
    let request = Request::post("/ai/chat")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "messages": messages }).to_string()))
        .unwrap();
    let response = build_router(file.path().to_path_buf(), Arc::new(RwLock::new(status))).oneshot(request).await.unwrap();
    let code = response.status().as_u16();
    let text = String::from_utf8(to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap();
    let events = text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
    (code, events, text)
}

#[tokio::test]
async fn answers_after_looking_up_data_and_returns_the_full_history() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed(&file);
    let (address, requests) = start_fake_ai().await;
    save_settings(&conn, update(&address, None)).unwrap().unwrap();
    let question = json!({ "role": "user", "content": "现在多热？" });

    let (_, events, _) = ask(&file, json!([question])).await;

    let types = events.iter().map(|event| event["type"].as_str().unwrap()).collect::<Vec<_>>();
    assert_eq!(types, ["thinking", "message", "message", "text", "text", "done"]);
    let messages = events[5]["messages"].as_array().unwrap();
    // 查询开始和结束时各通知一次，内容和最后的记录一致。
    assert_eq!([&events[1]["message"], &events[2]["message"]], [&messages[0], &messages[1]]);
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["reasoning_content"], "先看概况");
    assert_eq!(messages[0]["tool_calls"][0]["function"], json!({ "name": "get_overview", "arguments": "{}" }));
    assert_eq!((&messages[1]["role"], &messages[1]["tool_call_id"]), (&json!("tool"), &json!("c1")));
    assert!(messages[1]["content"].as_str().unwrap().contains("50.1 C"));
    assert_eq!(messages[2], json!({ "role": "assistant", "content": "现在50°C" }));

    let requests = requests.lock().unwrap();
    assert!(requests[0].1["messages"][0]["content"].as_str().unwrap().contains("风冷，想安静"));
    // 第二次请求带上了完整的思考和查询结果。
    assert_eq!(requests[1].1["messages"].as_array().unwrap()[1..], [question, messages[0].clone(), messages[1].clone()]);
    assert!(!requests[0].0.contains_key("authorization"));
}

#[tokio::test]
async fn explains_failures_in_plain_words() {
    let file = NamedTempFile::new().unwrap();
    let conn = seed(&file);
    let question = json!([{ "role": "user", "content": "?" }]);
    assert_eq!(ask(&file, question.clone()).await.0, 409);

    let (address, _) = start_fake_ai().await;
    for (model, message) in [("broke", "out of credit"), ("cut", "Lost the connection")] {
        save_settings(&conn, AiSettingsUpdate { model: model.into(), ..update(&address, None) }).unwrap().unwrap();
        let (_, events, _) = ask(&file, question.clone()).await;
        let last = events.last().unwrap();
        assert_eq!(last["type"], "error");
        assert!(last["message"].as_str().unwrap().contains(message), "{last}");
    }
    let system = json!([{ "role": "system", "content": "x" }, { "role": "user", "content": "?" }]);
    assert_eq!(ask(&file, system).await.0, 400);
}
