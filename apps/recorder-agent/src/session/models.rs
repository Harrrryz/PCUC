use pcuc_contracts::{EventRecord, EventType, SessionSummary};
use serde::{Deserialize, Serialize};

use crate::{hardware::whea::HardwareError, session::tuning::CoreTuningReport};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ReviewTimeRange {
    pub start_at_utc: Option<String>,
    pub end_at_utc: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReviewTimeBounds {
    pub start_at_utc: String,
    pub end_at_utc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReviewMetricPoint {
    pub timestamp_utc: String,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReviewMetricSeries {
    pub key: String,
    pub unit: String,
    pub points: Vec<ReviewMetricPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReviewMetricSummary {
    pub key: String,
    pub unit: String,
    pub display_label: String,
    pub category_label: String,
    pub latest_value: f64,
    pub min_value: f64,
    pub max_value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReviewOverview {
    pub session_id: String,
    pub probe_status: String,
    pub end_reason: String,
    pub started_at_utc: String,
    pub ended_at_utc: Option<String>,
    pub bounds: ReviewTimeBounds,
    pub minimap_metric: Option<ReviewMetricSeries>,
    pub metric_summaries: Vec<ReviewMetricSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReviewMarker {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub details: String,
    pub process_name: String,
    pub pid: Option<u32>,
    pub timestamp_utc: String,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReviewAnomalySpan {
    pub id: String,
    pub label: String,
    pub start_at_utc: String,
    pub end_at_utc: String,
    pub severity: String,
    pub device: Device,
    pub start_value: f64,
    pub peak_value: f64,
    /// 升温期间有效频率最高的核心。
    pub peak_core_index: Option<u32>,
    pub peak_core_clock_mhz: Option<f64>,
    /// 异常发生时正在使用的软件和窗口标题。
    pub foreground_app: Option<String>,
    pub foreground_title: Option<String>,
    /// 与升温前相比占用上涨最多的软件，CPU 升温看 CPU，显卡升温看显卡；为空表示没有可对比的进程数据。
    pub usage_increases: Option<Vec<AppUsageIncrease>>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    Cpu,
    Gpu,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppUsageIncrease {
    pub app: String,
    /// CPU 按单个核心计算，多线程程序可以超过 100；显卡按整张卡计算。
    pub increase_percent: f64,
}

/// 前台软件及其内部活动，例如浏览器的网页、编辑器的项目。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ForegroundActivity {
    pub app: String,
    pub title: String,
    pub start_at_utc: String,
    pub end_at_utc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReviewWindow {
    pub session_id: String,
    pub bounds: ReviewTimeBounds,
    pub metric_series: Vec<ReviewMetricSeries>,
    pub metric_summaries: Vec<ReviewMetricSummary>,
    pub markers: Vec<ReviewMarker>,
    pub foreground_activity: Vec<ForegroundActivity>,
    pub anomaly_spans: Vec<ReviewAnomalySpan>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppLaneSegment {
    pub id: String,
    pub start_at_utc: String,
    pub end_at_utc: String,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppLane {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub instance_count: Option<u32>,
    pub is_app_like: Option<bool>,
    pub segments: Vec<AppLaneSegment>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppLaneCollection {
    pub session_id: String,
    pub bounds: ReviewTimeBounds,
    pub lanes: Vec<AppLane>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RankingEntry {
    pub id: String,
    pub label: String,
    pub value_label: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RankingGroup {
    pub id: String,
    pub title: String,
    pub status: String,
    pub empty_state: String,
    pub entries: Vec<RankingEntry>,
    /// 不参与排名、但有助于理解数据的说明。
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RankingPanel {
    pub session_id: String,
    pub bounds: ReviewTimeBounds,
    pub groups: Vec<RankingGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnalysisMetricSummary {
    pub bounds: ReviewTimeBounds,
    pub items: Vec<ReviewMetricSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnalysisEvidenceRef {
    pub id: String,
    pub kind: String,
    pub source: String,
    pub label: String,
    pub start_at_utc: Option<String>,
    pub end_at_utc: Option<String>,
    pub metric_key: Option<String>,
    pub process_name: Option<String>,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnalysisAnomalyCandidate {
    pub id: String,
    pub label: String,
    pub severity: String,
    pub start_at_utc: String,
    pub end_at_utc: String,
    pub evidence_ref_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnalysisBundle {
    pub session_summary: SessionSummary,
    pub metric_summary: AnalysisMetricSummary,
    pub anomaly_candidates: Vec<AnalysisAnomalyCandidate>,
    pub evidence_refs: Vec<AnalysisEvidenceRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PersistedTelemetrySample {
    pub timestamp_utc: String,
    pub key: String,
    pub value: f64,
    pub unit: String,
    pub quality_flag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PersistedProcessSample {
    pub timestamp_utc: String,
    pub process_name: String,
    pub pid: u32,
    pub exe_path: Option<String>,
    pub parent_pid: Option<u32>,
    pub has_window: Option<bool>,
    pub cpu_percent: f64,
    pub rss_bytes: u64,
    pub sample_reason: String,
    #[serde(skip_serializing, skip_deserializing, default)]
    pub app_group_key: Option<String>,
    #[serde(skip_serializing, skip_deserializing, default)]
    pub app_group_label: Option<String>,
    /// 按软件合计的进程数；为空表示旧录制中的单个进程样本。
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub process_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub gpu_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub gpu_engine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub gpu_memory_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionTimeline {
    pub session_id: String,
    pub probe_status: String,
    pub end_reason: String,
    pub events: Vec<EventRecord>,
    pub telemetry: Vec<PersistedTelemetrySample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionTimelineResponse {
    #[serde(flatten)]
    pub timeline: SessionTimeline,
    pub process_samples: Vec<PersistedProcessSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionExport {
    pub session: SessionSummary,
    pub events: Vec<EventRecord>,
    pub telemetry: Vec<PersistedTelemetrySample>,
    pub process_samples: Vec<PersistedProcessSample>,
    pub hardware_errors: Vec<HardwareError>,
    pub core_tuning: CoreTuningReport,
    pub analysis_bundle: AnalysisBundle,
}

pub fn make_event(
    timestamp_utc: &str,
    event_type: EventType,
    process_name: String,
    pid: u32,
    details: String,
) -> EventRecord {
    EventRecord {
        timestamp_utc: timestamp_utc.to_string(),
        event_type,
        process_name,
        pid,
        details,
    }
}

pub fn make_window_event(
    timestamp_utc: &str,
    title: String,
    process_name: Option<String>,
    pid: Option<u32>,
) -> EventRecord {
    make_event(
        timestamp_utc,
        EventType::ForegroundWindowChanged,
        process_name.unwrap_or_else(|| "foreground-window".into()),
        pid.unwrap_or(0),
        title,
    )
}

pub fn parse_event_type(value: &str) -> EventType {
    match value {
        "ProcessStarted" => EventType::ProcessStarted,
        "ProcessExited" => EventType::ProcessExited,
        "ForegroundWindowChanged" => EventType::ForegroundWindowChanged,
        _ => EventType::ForegroundWindowChanged,
    }
}

pub fn make_session_summary(
    session_id: String,
    started_at_utc: String,
    ended_at_utc: Option<String>,
    probe_status: String,
    end_reason: String,
) -> SessionSummary {
    SessionSummary {
        session_id,
        started_at_utc,
        ended_at_utc,
        probe_status,
        end_reason,
    }
}
