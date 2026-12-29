//! AI 可以查询的数据，以及开始和停止测试。只提供整理好的结果，不包含窗口标题和文件路径。

use std::{collections::BTreeMap, path::PathBuf};

use anyhow::Context;
use chrono::{DateTime, Duration, Local, Utc};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    ai::database::{describe_database, query_database},
    db::open_existing_database,
    hardware::{board::read_board_name, platform::Platform},
    session::{
        analysis::load_recording_analysis,
        app_usage::load_app_usage,
        fans::load_fan_behavior,
        live::LIVE_SESSION_ID,
        metric_series::{load_metric_series, MetricFilter, MetricSeriesSet},
        models::ReviewTimeRange,
        readings::{count_busy_cores, find_first, list_fans, CONTROL_PREFIX, CPU_POWER_KEYS},
        derived::load_derived_signals,
        relations::{compare_related, Dimension, Situation},
        review::CPU_TEMPERATURE_KEYS,
        storage::{list_sessions, load_review_window, load_session_activity, load_session_summary},
        tuning_storage::{load_core_tuning_report, load_cpu_cores, load_tuning_profile},
        usage_profile::{load_usage_profile, simulate_fan_curve, FanCurve, STRESS_PROGRAMS},
    },
    stability::{
        manager::{StabilityError, StabilityManager},
        TestPlan,
    },
};

/// 实时数据最多保留 24 小时，默认看全部，这样才像平时的使用情况。
const MAX_LIVE_HOURS: f64 = 24.0;
/// 查核心要读很多数据，默认和调校页一样只看最近一段。
const DEFAULT_CORE_HOURS: f64 = 2.0;
const LATEST_SECONDS: i64 = 15;
const MAX_RECORDINGS: usize = 20;
const MAX_APPS: usize = 10;
const MAX_RISES: usize = 10;
const LATEST_KEYS: &str = "cpu.package.temp,raw.temperature.core_(tctl_tdie),cpu.package.power,cpu.ppt.power,cpu.ppt.limit,cpu.tdc.current,cpu.tdc.limit,cpu.edc.current,cpu.edc.limit,cpu.temp.limit,cpu.clock.limit,gpu.core.temp,gpu.load,gpu.package.power,raw.fan.*,raw.control.*,raw.temperature.motherboard";

#[derive(Clone)]
pub struct ToolContext {
    pub db_path: PathBuf,
    pub cpu_name: String,
    pub platform: Platform,
    pub stability: StabilityManager,
    /// 只看不录时不能测试。
    pub is_read_only: bool,
}

pub fn tool_definitions() -> Value {
    let session = json!({
        "type": "object",
        "properties": {
            "recording_id": {
                "type": "string",
                "description": "录制编号，从 get_overview 里取。不填表示最近的实时数据。"
            },
            "hours": { "type": "number", "description": "实时数据看最近几小时，最多 24。不填时 get_cores 和 get_derived_signals 是 2，其他是 24。看录制时不用填。" }
        }
    });
    let curve_point = json!({
        "type": "object",
        "properties": { "temperature_c": { "type": "number" }, "duty_percent": { "type": "number" } },
        "required": ["temperature_c", "duty_percent"]
    });
    let tool = |name: &str, description: &str, parameters: &Value| {
        json!({ "type": "function", "function": { "name": name, "description": description, "parameters": parameters } })
    };
    json!([
        tool(
            "get_overview",
            "CPU 和主板型号、BIOS 偏移、现在的温度功耗和风扇、R23 分数、每个核心的单核测试结果、正在进行的测试、录制列表。一般先查这个。",
            &json!({ "type": "object", "properties": {} })
        ),
        tool(
            "get_cores",
            "每个核心的偏移、满载频率、最高频率、温度、功耗、硬件错误，以及全核满载时碰到功耗、电流、温度上限的时间。",
            &session
        ),
        tool(
            "get_analysis",
            "整段数据的统计：每个核心忙碌时在各频率段停留的秒数（band_seconds 比 band_edges_mhz 多一段，第一段是低于最小的分界，最后一段是高于最大的分界）、各项上限的最高值、不同功耗下的温度、不同频率下的电压、各前台软件的平均功耗和温度。比较两次录制时分别查询。",
            &session
        ),
        tool(
            "get_fans",
            "每个风扇在不同温度下的转速和百分比、重负载稳定后不同转速对应的温度、转速忽快忽慢的程度。",
            &session
        ),
        tool(
            "get_usage_profile",
            "平时怎么用电脑：空闲、一两个核心忙、多个核心忙各占多少时间，以及对应的功耗、温度和风扇；测试时单核跑满和全核跑满的情况；突然升温有多频繁、升多高、持续多久；风扇突然加速的次数；最常用和最占 CPU 的软件。平时的统计已经去掉跑分和压力测试的时间。",
            &session
        ),
        tool(
            "get_derived_signals",
            "几项数据合起来才能看出的信息：每个核心满载时的实际频率和标称频率之比；功耗里核心和核心以外各占多少；持续负载开始后，温度几秒内升多少、之后慢慢升多少。",
            &session
        ),
        tool(
            "compare_related",
            "把同一时刻的数据对齐后分组比较，用来看几项数据之间的关系，例如功耗相同时忙的核心数不同，温度和风扇差多少。每组给出温度、功耗、风扇、最高核心频率和主板电压。",
            &json!({
                "type": "object",
                "properties": {
                    "group_by": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 2,
                        "items": { "type": "string", "enum": ["busy_cores", "power", "fan_duty", "highest_clock", "foreground_app", "gpu_power"] },
                        "description": "按哪一两项分组。想排除某项的影响，就把它也选上，例如 power 加 busy_cores。"
                    },
                    "situation": { "type": "string", "enum": ["everyday", "tests"], "description": "平时使用，或跑分和压力测试期间。不填是平时。" },
                    "recording_id": { "type": "string", "description": "录制编号，不填表示最近的实时数据。" },
                    "hours": { "type": "number", "description": "实时数据看最近几小时，不填是 24。" }
                },
                "required": ["group_by"]
            })
        ),
        tool(
            "simulate_fan_curve",
            "用记录下来的真实温度，推算换成新的风扇曲线后转速会怎么变，并和现在比较。",
            &json!({
                "type": "object",
                "properties": {
                    "fan_name": { "type": "string", "description": "风扇名称，见 get_usage_profile 的 available_fans。不填会自动选 CPU 风扇，分不清时会报错。" },
                    "points": { "type": "array", "items": curve_point, "description": "温度从低到高，中间按直线过渡。" },
                    "step_up_seconds": { "type": "number", "description": "升速时间，0 到 60 秒，越大越不跟着瞬间升温跑。" },
                    "step_down_seconds": { "type": "number", "description": "降速时间，0 到 60 秒。" },
                    "hours": { "type": "number", "description": "用最近几小时的温度，不填是 24。" }
                },
                "required": ["points", "step_up_seconds", "step_down_seconds"]
            })
        ),
        tool("get_temperature_rises", "温度突然升高的时刻，以及当时变忙的软件。", &session),
        tool(
            "get_database_structure",
            "数据库的说明、所有表的字段和全部指标名称。写 SQL 之前先看这个，一次对话看一次就够了。",
            &json!({ "type": "object", "properties": {} })
        ),
        tool(
            "query_database",
            "用一条只读的 SELECT 查询整个数据库，最多返回 200 行，最长 10 秒。",
            &json!({
                "type": "object",
                "properties": { "sql": { "type": "string", "description": "一条 SQLite 的 SELECT 语句。" } },
                "required": ["sql"]
            })
        ),
        tool(
            "start_test",
            "开始稳定性测试，会自动录制。只有用户明确要求测试时才能用。多核用 Cinebench R23，单核用 CoreCycler 逐个核心加压。",
            &json!({
                "type": "object",
                "properties": {
                    "content": { "type": "string", "enum": ["both", "multi", "single"], "description": "多核加单核、只测多核、只测单核。" },
                    "duration": { "type": "string", "enum": ["quick", "full"], "description": "quick：多核 5 分钟，单核每个 2 分钟。full：多核 10 分钟，单核每个 6 分钟。" },
                    "cores": { "type": "array", "items": { "type": "integer" }, "description": "单核要测的核心编号，不填表示全部。" }
                },
                "required": ["content", "duration"]
            })
        ),
        tool("stop_test", "停止正在进行的稳定性测试。", &json!({ "type": "object", "properties": {} })),
    ])
}

/// 显示在界面上，让用户知道 AI 在看什么。
pub fn describe_tool(name: &str) -> &'static str {
    match name {
        "get_overview" => "查看电脑概况",
        "get_cores" => "查看每个核心",
        "get_analysis" => "查看整段统计",
        "get_fans" => "查看风扇",
        "get_temperature_rises" => "查看升温",
        "get_usage_profile" => "查看平时的使用情况",
        "get_derived_signals" => "综合分析几项数据",
        "compare_related" => "对比几项数据的关系",
        "simulate_fan_curve" => "模拟风扇曲线",
        "get_database_structure" => "查看数据库结构",
        "query_database" => "查询数据库",
        "start_test" => "开始测试",
        "stop_test" => "停止测试",
        _ => "查询数据",
    }
}

/// 出错时返回说明，让 AI 自己改正或告诉用户。
pub fn run_tool(context: &ToolContext, name: &str, arguments: &str) -> Value {
    query(context, name, arguments).unwrap_or_else(|error| json!({ "error": format!("{error:#}") }))
}

fn query(context: &ToolContext, name: &str, arguments: &str) -> anyhow::Result<Value> {
    let conn = open_existing_database(&context.db_path)?;
    match name {
        "get_overview" => return overview(&conn, context),
        "get_database_structure" => return describe_database(&conn),
        "query_database" => {
            let arguments = serde_json::from_str::<Value>(arguments)?;
            let sql = arguments["sql"].as_str().context("缺少 sql")?;
            return query_database(&context.db_path, sql);
        }
        "start_test" => return start_test(&conn, context, serde_json::from_str(arguments)?),
        "stop_test" => {
            context.stability.stop();
            return Ok(json!({ "stopped": true }));
        }
        _ => {}
    }
    let arguments = serde_json::from_str::<Value>(arguments).unwrap_or(Value::Null);
    let session_id = match arguments["recording_id"].as_str().map(str::trim) {
        None | Some("") => LIVE_SESSION_ID,
        Some(id) => id,
    };
    anyhow::ensure!(load_session_summary(&conn, session_id)?.is_some(), "没有这条录制，请先用 get_overview 查看编号");
    let default_hours = if matches!(name, "get_cores" | "get_derived_signals") { DEFAULT_CORE_HOURS } else { MAX_LIVE_HOURS };
    let hours = arguments["hours"].as_f64().unwrap_or(default_hours).clamp(0.1, MAX_LIVE_HOURS);
    // 使用习惯和偏移无关，不用避开偏移的变化。
    let depends_on_offsets = !matches!(name, "get_usage_profile" | "simulate_fan_curve" | "get_fans" | "compare_related");
    let range = range_of(&conn, session_id, hours, depends_on_offsets)?;
    let result = match name {
        "get_cores" => cores(&conn, session_id, &range)?,
        "get_analysis" => analysis(&conn, session_id, &range)?,
        "get_fans" => json!({ "fans": load_fan_behavior(&conn, session_id, &range)? }),
        "get_temperature_rises" => temperature_rises(&conn, session_id, &range)?,
        "get_usage_profile" => usage_profile(&conn, session_id, &range)?,
        "get_derived_signals" => serde_json::to_value(load_derived_signals(&conn, session_id, &range)?)?,
        "compare_related" => {
            let request = serde_json::from_value::<RelationRequest>(arguments.clone())?;
            anyhow::ensure!((1..=2).contains(&request.group_by.len()), "group_by 要选一到两项");
            json!({
                "groups": compare_related(&conn, session_id, &range, &request.group_by, request.situation)?,
                "note": "只统计情况稳定几秒以上的时刻。is_reliable 为 false 的组数据太少，不要据此下结论。",
            })
        }
        "simulate_fan_curve" => {
            let curve = serde_json::from_value::<FanCurve>(arguments.clone())?;
            match simulate_fan_curve(&conn, session_id, &range, &curve)? {
                Ok(simulation) => serde_json::to_value(simulation)?,
                Err(message) => anyhow::bail!(message),
            }
        }
        _ => anyhow::bail!("没有这个查询：{name}"),
    };
    Ok(shorten_numbers(result))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum TestContent {
    Both,
    Multi,
    Single,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum TestDuration {
    Quick,
    Full,
}

#[derive(Deserialize)]
struct RelationRequest {
    group_by: Vec<Dimension>,
    #[serde(default)]
    situation: Situation,
}

#[derive(Deserialize)]
struct TestRequest {
    content: TestContent,
    duration: TestDuration,
    #[serde(default)]
    cores: Vec<u32>,
}

/// 时长和界面上的“快速”“完整”一致。
fn start_test(conn: &Connection, context: &ToolContext, request: TestRequest) -> anyhow::Result<Value> {
    anyhow::ensure!(!context.is_read_only, "现在是只看不录模式，不能测试");
    let (multi_seconds, core_seconds) = match request.duration {
        TestDuration::Quick => (300, 120),
        TestDuration::Full => (600, 360),
    };
    let cores = match request.content {
        TestContent::Multi => Vec::new(),
        _ if request.cores.is_empty() => {
            load_cpu_cores(conn, LIVE_SESSION_ID)?.into_iter().map(|core| core.core_index).collect()
        }
        _ => request.cores,
    };
    let plan = TestPlan {
        multi_seconds: (!matches!(request.content, TestContent::Single)).then_some(multi_seconds),
        core_seconds,
        cores,
    };
    match context.stability.start_test(plan) {
        Ok(()) => Ok(json!({ "started": true, "running_test": context.stability.status()?.active })),
        Err(StabilityError::Rejected(message)) => anyhow::bail!(message),
        Err(StabilityError::Internal(error)) => Err(error),
    }
}

/// 看核心和电压时不跨越偏移的变化，否则会把两种设置混在一起。
fn range_of(conn: &Connection, session_id: &str, hours: f64, depends_on_offsets: bool) -> anyhow::Result<ReviewTimeRange> {
    if session_id != LIVE_SESSION_ID {
        return Ok(ReviewTimeRange::default());
    }
    let now = Utc::now();
    let earliest = now - Duration::seconds((hours * 3_600.0) as i64);
    let changed_at = load_tuning_profile(conn, session_id)?
        .offsets_since_utc
        .filter(|_| depends_on_offsets)
        .and_then(|value| DateTime::parse_from_rfc3339(&value).ok())
        .map(|value| value.with_timezone(&Utc));
    let start = changed_at.map_or(earliest, |changed_at| changed_at.max(earliest));
    Ok(ReviewTimeRange { start_at_utc: Some(start.to_rfc3339()), end_at_utc: Some(now.to_rfc3339()) })
}

/// 用户说的“昨晚”“下午”都是当地时间。
fn to_local(utc: &str) -> String {
    DateTime::parse_from_rfc3339(utc)
        .map(|at| at.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

fn usage_profile(conn: &Connection, session_id: &str, range: &ReviewTimeRange) -> anyhow::Result<Value> {
    let Some(profile) = load_usage_profile(conn, session_id, range)? else {
        anyhow::bail!("数据不到 5 分钟，看不出平时的使用情况");
    };
    // 有的软件显示的是产品名，例如 PRIME95 Application。
    let is_everyday = |app: &str| {
        let app = app.to_lowercase();
        !STRESS_PROGRAMS.iter().any(|program| app.contains(program))
    };
    let busiest = load_app_usage(conn, session_id, range)?.map(|report| report.apps).unwrap_or_default();
    let busiest = busiest
        .iter()
        .filter(|app| is_everyday(&app.app))
        .take(MAX_APPS)
        .map(|app| json!({ "app": app.app, "average_percent_of_whole_cpu": app.average_percent }))
        .collect::<Vec<_>>();
    let mut result = serde_json::to_value(profile)?;
    result["load_note"] = json!("load 是同时忙的核心数（占用 50% 以上算忙），can_read_core_load 为 false 时没有意义。during_tests 是跑分和压力测试期间：1-2 cores 是单核跑满，6+ cores 是全核跑满。没人用电脑的时间也算在内，会摊薄每小时的次数；要看正在使用时的情况，把 hours 设成用户在用的那几个小时。");
    result["busiest_apps"] = json!(busiest);
    result["foreground_apps"] = foreground_apps(conn, session_id, range)?;
    Ok(result)
}

fn foreground_apps(conn: &Connection, session_id: &str, range: &ReviewTimeRange) -> anyhow::Result<Value> {
    let Some((_, activities)) = load_session_activity(conn, session_id, range)? else {
        return Ok(Value::Null);
    };
    let mut minutes = BTreeMap::<String, f64>::new();
    for activity in activities {
        let parse = |value: &str| DateTime::parse_from_rfc3339(value).map(|at| at.timestamp_millis());
        if let (Ok(start), Ok(end)) = (parse(&activity.start_at_utc), parse(&activity.end_at_utc)) {
            *minutes.entry(activity.app).or_default() += (end - start) as f64 / 60_000.0;
        }
    }
    let mut minutes = minutes.into_iter().collect::<Vec<_>>();
    minutes.sort_by(|left, right| right.1.total_cmp(&left.1));
    minutes.truncate(MAX_APPS);
    Ok(minutes.into_iter().map(|(app, minutes)| json!({ "app": app, "minutes": minutes })).collect())
}

fn overview(conn: &Connection, context: &ToolContext) -> anyhow::Result<Value> {
    let now = Utc::now();
    let recent = ReviewTimeRange {
        start_at_utc: Some((now - Duration::seconds(LATEST_SECONDS)).to_rfc3339()),
        end_at_utc: Some(now.to_rfc3339()),
    };
    let latest = load_metric_series(conn, LIVE_SESSION_ID, &recent, &MetricFilter::parse(Some(LATEST_KEYS)))?;
    let all = load_metric_series(conn, LIVE_SESSION_ID, &recent, &MetricFilter::default())?;
    let readings = latest
        .series()
        .iter()
        .filter_map(|series| {
            Some((series.key.clone(), json!(format!("{:.1} {}", series.points.last()?.1, series.unit))))
        })
        .collect::<serde_json::Map<_, _>>();
    let profile = load_tuning_profile(conn, LIVE_SESSION_ID)?;
    let tests = context.stability.status()?;
    let results = tests.results;
    let recordings = list_sessions(conn)?
        .into_iter()
        .filter(|session| session.probe_status != "disabled")
        .take(MAX_RECORDINGS)
        .map(|session| {
            json!({
                "recording_id": session.session_id,
                "started_at_local": to_local(&session.started_at_utc),
                "ended_at_local": session.ended_at_utc.as_deref().map(to_local),
                "ended_normally": session.end_reason == "completed",
                "is_stability_test": results.session_ids.contains(&session.session_id),
            })
        })
        .collect::<Vec<_>>();
    Ok(shorten_numbers(json!({
        "now_local": now.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S").to_string(),
        "utc_offset": Local::now().offset().to_string(),
        "cpu": context.cpu_name,
        "platform": context.platform,
        "motherboard": read_board_name(),
        "cannot_read": list_unreadable(&all, !profile.core_offsets.is_empty()),
        "bios_core_offsets": profile.core_offsets,
        "bios_note": profile.note,
        "current_readings": readings,
        "r23_multi_core_score": results.score,
        "single_core_tests": results.cores,
        "last_stability_test": results.last_test,
        "running_test": tests.active,
        "recordings": recordings,
    })))
}

/// 不同电脑能读到的数据不同，明确告诉 AI 缺什么，免得它编。
fn list_unreadable(metrics: &MetricSeriesSet, has_offsets: bool) -> Vec<&'static str> {
    let has = |suffix: &str| {
        metrics.series().iter().any(|series| series.key.starts_with("cpu.core.") && series.key.ends_with(suffix))
    };
    let fans = list_fans(metrics);
    let has_duty = fans.iter().any(|fan| metrics.find(&format!("{CONTROL_PREFIX}{fan}")).is_some());
    [
        (find_first(metrics, &CPU_TEMPERATURE_KEYS).is_some(), "CPU 温度"),
        (find_first(metrics, &CPU_POWER_KEYS).is_some(), "CPU 功耗"),
        (metrics.find("cpu.ppt.limit").is_some(), "功耗和电流上限"),
        (metrics.find("cpu.temp.limit").is_some(), "CPU 的温度上限"),
        (metrics.find("cpu.clock.limit").is_some(), "CPU 允许的最高频率"),
        (count_busy_cores(metrics).is_some(), "每个核心的占用"),
        (has(".clock"), "每个核心的频率"),
        (has(".temp"), "每个核心的温度"),
        (has_offsets, "降压设置（核心偏移）"),
        (!fans.is_empty(), "风扇转速"),
        (has_duty, "风扇百分比"),
    ]
    .into_iter()
    .filter_map(|(is_readable, name)| (!is_readable).then_some(name))
    .collect()
}

fn cores(conn: &Connection, session_id: &str, range: &ReviewTimeRange) -> anyhow::Result<Value> {
    let mut report =
        load_core_tuning_report(conn, session_id, range.start_at_utc.as_deref(), range.end_at_utc.as_deref())?;
    // VID 读数常常明显偏低，界面上也不显示。
    for core in report.iter_mut().flat_map(|report| &mut report.cores) {
        core.loaded_vid_volts = None;
    }
    Ok(serde_json::to_value(report)?)
}

fn analysis(conn: &Connection, session_id: &str, range: &ReviewTimeRange) -> anyhow::Result<Value> {
    let Some(mut analysis) = load_recording_analysis(conn, session_id, range)? else {
        return Ok(Value::Null);
    };
    analysis.foreground_apps.truncate(MAX_APPS);
    for app in &mut analysis.foreground_apps {
        app.switches.clear();
    }
    Ok(serde_json::to_value(analysis)?)
}

fn temperature_rises(conn: &Connection, session_id: &str, range: &ReviewTimeRange) -> anyhow::Result<Value> {
    let filter = MetricFilter::parse(Some("cpu.package.temp,gpu.core.temp"));
    let mut rises =
        load_review_window(conn, session_id, range, &filter, 4)?.map(|window| window.anomaly_spans).unwrap_or_default();
    let count = rises.len();
    rises.sort_by(|left, right| {
        (right.peak_value - right.start_value).total_cmp(&(left.peak_value - left.start_value))
    });
    rises.truncate(MAX_RISES);
    // 只挑需要的字段，窗口标题不发给 AI。
    let biggest = rises
        .iter()
        .map(|rise| {
            json!({
                "at_local": to_local(&rise.start_at_utc),
                "device": rise.device,
                "from_c": rise.start_value,
                "to_c": rise.peak_value,
                "foreground_app": rise.foreground_app,
                "apps_that_got_busier": rise.usage_increases,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({ "count": count, "biggest": biggest }))
}

/// 去掉多余的小数和空值，减少发送的内容。
fn shorten_numbers(value: Value) -> Value {
    match value {
        Value::Number(number) if number.is_f64() => {
            let number = number.as_f64().unwrap_or_default();
            // 电压这类小数值需要更多位数。
            let scale = if number.abs() < 10.0 { 1_000.0 } else { 10.0 };
            json!((number * scale).round() / scale)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(shorten_numbers).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(key, value)| (key, shorten_numbers(value)))
                .collect(),
        ),
        other => other,
    }
}
