use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::config::AppConfig;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SamplingStatus {
    pub poll_interval_ms: u64,
    pub probe_enabled: bool,
    pub probe_interval_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DataSourceStatus {
    pub process_events: String,
    pub foreground_window: String,
    pub hardware_probe: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecorderRuntimeStatus {
    pub sampling: SamplingStatus,
    pub data_sources: DataSourceStatus,
}

pub type SharedRecorderRuntimeStatus = Arc<RwLock<RecorderRuntimeStatus>>;

impl RecorderRuntimeStatus {
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            sampling: SamplingStatus {
                poll_interval_ms: config.poll_interval_ms,
                probe_enabled: config.enable_probe,
                probe_interval_ms: config.enable_probe.then_some(config.probe_interval_ms),
            },
            data_sources: DataSourceStatus {
                process_events: "healthy".into(),
                foreground_window: "healthy".into(),
                hardware_probe: if config.enable_probe {
                    "unknown".into()
                } else {
                    "disabled".into()
                },
            },
        }
    }

    pub fn set_hardware_probe_status(&mut self, status: &str) {
        self.data_sources.hardware_probe = status.to_string();
    }
}
