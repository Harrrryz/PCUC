use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MetricSample {
    pub key: String,
    pub value: f64,
    pub unit: String,
    #[serde(default = "default_quality_flag")]
    pub quality_flag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProbeEnvelope {
    pub timestamp_utc: String,
    pub source: String,
    pub samples: Vec<MetricSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum EventType {
    ProcessStarted,
    ProcessExited,
    ForegroundWindowChanged,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EventRecord {
    pub timestamp_utc: String,
    pub event_type: EventType,
    pub process_name: String,
    pub pid: u32,
    pub details: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionSummary {
    pub session_id: String,
    pub started_at_utc: String,
    pub ended_at_utc: Option<String>,
    #[serde(default = "default_probe_status")]
    pub probe_status: String,
    #[serde(default = "default_end_reason")]
    pub end_reason: String,
}

fn default_quality_flag() -> String {
    "valid".to_string()
}

fn default_probe_status() -> String {
    "unknown".to_string()
}

fn default_end_reason() -> String {
    "running".to_string()
}
