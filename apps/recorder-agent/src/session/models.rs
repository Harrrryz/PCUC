use pcuc_contracts::{EventRecord, EventType, SessionSummary};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PersistedMetricSample {
    pub timestamp_utc: String,
    pub metric_key: String,
    pub metric_value: f64,
    pub unit: String,
    pub quality_flag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionTimeline {
    pub session_id: String,
    pub probe_status: String,
    pub end_reason: String,
    pub events: Vec<EventRecord>,
    pub metric_samples: Vec<PersistedMetricSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionExport {
    pub session: SessionSummary,
    pub events: Vec<EventRecord>,
    pub metric_samples: Vec<PersistedMetricSample>,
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

pub fn make_window_event(timestamp_utc: &str, title: String) -> EventRecord {
    make_event(
        timestamp_utc,
        EventType::ForegroundWindowChanged,
        "foreground-window".into(),
        0,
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
