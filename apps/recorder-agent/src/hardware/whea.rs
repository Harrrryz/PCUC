use anyhow::Context;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::hardware::topology::CpuTopology;

const GPU_COMPONENT: &str = "gpu";
const GPU_PROVIDERS: [&str; 2] = ["nvlddmkm", "Display"];

/// Windows 事件日志中的一条 WHEA 硬件错误，或显卡驱动报错。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HardwareError {
    pub record_id: u64,
    pub timestamp_utc: String,
    pub event_id: u32,
    /// `corrected`（已自动纠正）或 `error`。
    pub severity: String,
    /// `cpu`、`memory`、`pcie`、`gpu` 或 `other`。
    pub component: String,
    pub error_type: Option<String>,
    pub apic_id: Option<u32>,
    pub core_index: Option<u32>,
}

impl HardwareError {
    /// 显卡驱动报错和 CPU 的设置无关，要分开统计。
    pub fn is_gpu(&self) -> bool {
        self.component == GPU_COMPONENT
    }
}

pub fn parse_hardware_errors(xml: &str, topology: &CpuTopology) -> Vec<HardwareError> {
    xml.split("</Event>")
        .filter_map(|event| parse_hardware_error(event, topology))
        .collect()
}

fn parse_hardware_error(event: &str, topology: &CpuTopology) -> Option<HardwareError> {
    let event_id = element_text(event, "EventID")?.parse().ok()?;
    let record_id = element_text(event, "EventRecordID")?.parse().ok()?;
    let system_time = event.split_once("SystemTime=")?.1;
    let quote = system_time.chars().next()?;
    let timestamp = DateTime::parse_from_rfc3339(system_time[1..].split(quote).next()?).ok()?;
    let is_gpu = GPU_PROVIDERS
        .iter()
        .any(|name| event.contains(&format!("Provider Name='{name}'")) || event.contains(&format!("Provider Name=\"{name}\"")));
    let component = match event_id {
        _ if is_gpu => GPU_COMPONENT,
        18..=20 => "cpu",
        46 | 47 => "memory",
        17 => "pcie",
        _ => "other",
    };
    let apic_id = (component == "cpu")
        .then(|| data_text(event, "ApicId").and_then(parse_number))
        .flatten();

    Some(HardwareError {
        record_id,
        timestamp_utc: timestamp.with_timezone(&Utc).to_rfc3339(),
        event_id,
        severity: match element_text(event, "Level") {
            Some("3" | "4") => "corrected".to_string(),
            _ => "error".to_string(),
        },
        component: component.to_string(),
        error_type: data_text(event, "ErrorType").map(str::to_string),
        apic_id,
        core_index: apic_id.and_then(|apic_id| {
            topology
                .cores
                .iter()
                .find(|core| core.apic_core_id == apic_id >> topology.smt_shift)
                .map(|core| core.core_index)
        }),
    })
}

fn element_text<'a>(event: &'a str, name: &str) -> Option<&'a str> {
    let after_name = event.split_once(&format!("<{name}"))?.1;
    Some(after_name.split_once('>')?.1.split_once('<')?.0.trim())
}

fn data_text<'a>(event: &'a str, name: &str) -> Option<&'a str> {
    let after_name = ['\'', '"']
        .iter()
        .find_map(|quote| event.split_once(&format!("Name={quote}{name}{quote}>")))?
        .1;
    Some(after_name.split_once('<')?.0.trim())
}

fn parse_number(value: &str) -> Option<u32> {
    match value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => value.parse().ok(),
    }
}

/// 读取时间范围内的 WHEA 事件和显卡驱动报错的原文。
///
/// 4101 是 Windows 在显卡停止响应、重新启动驱动后记录的，各品牌的显卡都有；nvlddmkm 是 NVIDIA 驱动自己的记录。
pub fn query_event_xml(start: DateTime<Utc>, end: DateTime<Utc>) -> anyhow::Result<String> {
    query_system_log(
        "(Provider[@Name='Microsoft-Windows-WHEA-Logger'] \
          or (Provider[@Name='nvlddmkm'] and (Level=1 or Level=2 or Level=3)) \
          or (Provider[@Name='Display'] and EventID=4101))",
        start,
        end,
    )
}

/// 死机、断电等没有正常关机的重启，系统会在下次开机时记录。
pub fn has_unexpected_restart(start: DateTime<Utc>, end: DateTime<Utc>) -> anyhow::Result<bool> {
    let xml = query_system_log("Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=41", start, end)?;
    Ok(xml.contains("<Event "))
}

/// 读取系统日志不需要管理员权限。
#[cfg(windows)]
fn query_system_log(filter: &str, start: DateTime<Utc>, end: DateTime<Utc>) -> anyhow::Result<String> {
    let format = |time: DateTime<Utc>| time.to_rfc3339_opts(SecondsFormat::Millis, true);
    let query = format!(
        "*[System[{filter} and TimeCreated[@SystemTime>='{}' and @SystemTime<='{}']]]",
        format(start),
        format(end),
    );
    let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let output = std::process::Command::new(format!(r"{system_root}\System32\wevtutil.exe"))
        .args(["qe", "System", "/f:xml", &format!("/q:{query}")])
        .output()
        .context("failed to query system events")?;
    if !output.status.success() {
        anyhow::bail!("wevtutil failed: {}", String::from_utf8_lossy(&output.stderr).trim());
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(not(windows))]
fn query_system_log(_filter: &str, _start: DateTime<Utc>, _end: DateTime<Utc>) -> anyhow::Result<String> {
    Ok(String::new()).context("system events are only available on Windows")
}
