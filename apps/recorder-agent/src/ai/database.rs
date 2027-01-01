//! 让 AI 直接查询数据库：先看结构，再自己写只读的 SQL。

use std::{collections::BTreeMap, path::Path, time::{Duration, Instant}};

use rusqlite::{
    hooks::{AuthAction, AuthContext, Authorization},
    types::ValueRef,
    Connection,
};
use serde_json::{json, Value};

use crate::support::language::tr;
use crate::db::open_existing_database;

const MAX_ROWS: usize = 200;
const MAX_RESULT_CHARS: usize = 30_000;
const MAX_DURATION: Duration = Duration::from_secs(10);
/// 每执行这么多步检查一次是否超时。
const STEPS_PER_CHECK: i32 = 10_000;
/// 保存着 key 和本机路径，和调校无关。
const HIDDEN_TABLES: [&str; 2] = ["ai_settings", "test_tools"];
/// 窗口标题和文件路径，查询时一律显示为空。
const HIDDEN_COLUMNS: [&str; 2] = ["details", "exe_path"];

const NOTES: &str = "\
SQLite 数据库，只读。时间都是 UTC（和当地时间的差见 get_overview 的 utc_offset），格式是 ISO 8601 文本（例如 2026-12-29T00:20:11.32+00:00），可以直接比较大小；计算时间差用 julianday()。

常用的两个视图：
- telemetry(session_id, timestamp_utc, key, value, unit, quality_flag)：硬件读数，约每秒一次。key 见 metric_keys，只用 quality_flag = 'valid' 的。同一时刻的不同 key 时间戳相同，可以按 timestamp_utc 关联。
- process_samples(session_id, timestamp_utc, process_name, app_group_label, pid, has_window, cpu_percent, rss_bytes, process_count, gpu_percent, gpu_engine, gpu_memory_bytes)：约每半秒一次，每次只记录占用靠前的软件，没有出现的可以当作接近 0。cpu_percent 以一个线程占满为 100，除以线程数才是整颗 CPU 的占比；gpu_percent 是整张卡的占比。它和 telemetry 的时间戳不同，关联时按秒对齐：substr(timestamp_utc, 1, 19)。

其他表：
- sessions：每条录制。session_id = 'live' 是最近 24 小时的实时数据，其他是保存的录制。
- events：event_type 为 ForegroundWindowChanged 时，process_name 是切换到的前台软件；ProcessStarted 和 ProcessExited 是软件启动和退出。
- hardware_errors：系统报告的硬件错误（WHEA）；component = 'gpu' 的是显卡驱动报错，和 CPU 的设置无关。
- session_cpu_cores：核心和 CCD 的对应关系；core_type 只有 Intel 混合架构才有，performance 是 P 核，efficient 是 E 核。
- session_tuning_profiles：profile_json 里的 core_offsets 是当时的 CO 降压值，用 json_extract 读取。
- stability_tests、stability_core_results：稳定性测试和每个核心的结果，outcome 有 passed、error、low_load、crashed。

注意：
- 一定要限定 session_id，查实时数据时还要限定时间，否则会很慢。
- 数据很多，先用 AVG、MAX、COUNT 或按分钟分组汇总，不要直接取原始数据。
- 频率看 effective_clock（实际在干活的频率）或 clock（瞬时频率）；核心忙不忙看 c0_residency，没有时看线程负载。不同电脑的指标名称不同，以 metric_keys 为准，风扇名称也是。
- vid 和 raw.voltage.core_*_vid 的读数不可靠，不要用。raw.voltage.vcore 是所有核心共用的主板电压。
- 窗口标题（details）和文件路径（exe_path）出于隐私显示为空。

示例，按分钟看温度和风扇：
SELECT substr(timestamp_utc, 1, 16) AS minute,
       ROUND(AVG(CASE WHEN key = 'cpu.package.temp' THEN value END), 1) AS temp_c,
       ROUND(AVG(CASE WHEN key = 'raw.fan.cpu_fan' THEN value END)) AS rpm
FROM telemetry
WHERE session_id = 'live' AND timestamp_utc >= strftime('%Y-%m-%dT%H:%M:%S', 'now', '-1 hour')
  AND key IN ('cpu.package.temp', 'raw.fan.cpu_fan')
GROUP BY minute";

/// 说明、各表的字段，以及实际记录过的指标。
pub fn describe_database(conn: &Connection) -> anyhow::Result<Value> {
    let tables = conn
        .prepare("SELECT name FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' ORDER BY name")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut columns = BTreeMap::new();
    for table in tables.into_iter().filter(|table| !HIDDEN_TABLES.contains(&table.as_str())) {
        let names = conn
            .prepare("SELECT name FROM pragma_table_info(?1)")?
            .query_map([&table], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        columns.insert(table, names.join(", "));
    }

    let mut keys = BTreeMap::<String, String>::new();
    let mut statement = conn.prepare("SELECT key, unit FROM metrics")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let (key, unit) = (row.get::<_, String>(0)?, row.get::<_, String>(1)?);
        let known = keys.entry(collapse_core_number(&key)).or_default();
        // 旧数据没有记录单位。
        if known.is_empty() && unit != "Unknown" {
            *known = unit;
        }
    }
    let metric_keys = keys.into_iter().map(|(key, unit)| format!("{key} {unit}").trim_end().to_string());
    Ok(json!({
        "notes": NOTES,
        "columns": columns,
        "metric_keys_note": "{n} 是核心编号，从 0 开始",
        "metric_keys": metric_keys.collect::<Vec<_>>(),
    }))
}

/// 每个核心都有同样的指标，合并成一条说明。
fn collapse_core_number(key: &str) -> String {
    match key.strip_prefix("cpu.core.").and_then(|rest| rest.split_once('.')) {
        Some((core, metric)) if core.parse::<u32>().is_ok() => format!("cpu.core.{{n}}.{metric}"),
        _ => key.to_string(),
    }
}

/// 出错时的原文会返回给 AI，让它自己改正。
pub fn query_database(db_path: &Path, sql: &str) -> anyhow::Result<Value> {
    // 单独打开一个连接，限制只对它生效。
    let conn = open_existing_database(db_path)?;
    conn.authorizer(Some(authorize));
    let started_at = Instant::now();
    conn.progress_handler(STEPS_PER_CHECK, Some(move || started_at.elapsed() > MAX_DURATION));

    let explain = |error: rusqlite::Error| match error.sqlite_error_code() {
        Some(rusqlite::ErrorCode::OperationInterrupted) => {
            anyhow::anyhow!(tr("Stopped: the query took over 10 seconds. Limit session_id and the time range, or aggregate first.", "查询超过 10 秒，已停止。请限定 session_id 和时间，或先汇总"))
        }
        Some(rusqlite::ErrorCode::AuthorizationForStatementDenied) => anyhow::anyhow!(tr("Only SELECT is allowed, and this table can't be read", "只能用 SELECT 查询，且不能读取这张表")),
        _ => error.into(),
    };
    let mut statement = conn.prepare(sql).map_err(explain)?;
    let columns = statement.column_names().into_iter().map(str::to_string).collect::<Vec<_>>();
    let mut rows = statement.query([]).map_err(explain)?;
    let mut result = Vec::<Value>::new();
    let mut length = 0;
    let mut is_truncated = false;
    while let Some(row) = rows.next().map_err(explain)? {
        let values = (0..columns.len()).map(|index| row.get_ref(index).map(to_json)).collect::<Result<Vec<_>, _>>()?;
        let values = Value::Array(values);
        length += values.to_string().len();
        if result.len() == MAX_ROWS || length > MAX_RESULT_CHARS {
            is_truncated = true;
            break;
        }
        result.push(values);
    }
    let mut answer = json!({ "columns": columns, "rows": result });
    if is_truncated {
        answer["note"] = json!("结果太多，后面的没有显示。请汇总或缩小范围");
    }
    Ok(answer)
}

/// 录制器有管理员权限，所以只放行查询本身：不能写入，也不能用 ATTACH 打开别的文件。
fn authorize(context: AuthContext<'_>) -> Authorization {
    match context.action {
        AuthAction::Read { table_name, .. } if is_in(&HIDDEN_TABLES, table_name) => Authorization::Deny,
        AuthAction::Read { column_name, .. } if is_in(&HIDDEN_COLUMNS, column_name) => Authorization::Ignore,
        AuthAction::Read { .. } | AuthAction::Select | AuthAction::Function { .. } | AuthAction::Recursive => {
            Authorization::Allow
        }
        _ => Authorization::Deny,
    }
}

fn is_in(names: &[&str], name: &str) -> bool {
    names.iter().any(|hidden| hidden.eq_ignore_ascii_case(name))
}

fn to_json(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(value) => json!(value),
        ValueRef::Real(value) => json!(value),
        ValueRef::Text(value) => json!(String::from_utf8_lossy(value)),
        ValueRef::Blob(_) => json!("（二进制数据）"),
    }
}
