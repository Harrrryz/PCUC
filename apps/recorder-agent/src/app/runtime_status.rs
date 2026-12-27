use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sysinfo::{CpuRefreshKind, RefreshKind, System};
use tokio::sync::RwLock;

use crate::{
    config::{AppConfig, AppMode},
    events::window_watcher::has_interactive_desktop,
};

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
pub struct RuntimeTruthStatus {
    pub host_os: String,
    pub host_is_windows: bool,
    pub capture_mode: String,
    pub cpu_name: String,
    pub foreground_window_support: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecorderRuntimeStatus {
    pub sampling: SamplingStatus,
    pub data_sources: DataSourceStatus,
    pub runtime: RuntimeTruthStatus,
}

pub type SharedRecorderRuntimeStatus = Arc<RwLock<RecorderRuntimeStatus>>;

impl RecorderRuntimeStatus {
    pub fn from_config(config: &AppConfig) -> Self {
        let runtime = RuntimeTruthStatus::detect();
        if config.mode == AppMode::Serve {
            return Self::read_only(config, runtime);
        }

        Self {
            sampling: SamplingStatus {
                poll_interval_ms: config.poll_interval_ms,
                probe_enabled: config.enable_probe,
                probe_interval_ms: config.enable_probe.then_some(config.probe_interval_ms),
            },
            data_sources: DataSourceStatus {
                process_events: "healthy".into(),
                foreground_window: if runtime.foreground_window_support == "native" {
                    "healthy".into()
                } else {
                    "degraded".into()
                },
                hardware_probe: if config.enable_probe {
                    "unknown".into()
                } else {
                    "disabled".into()
                },
            },
            runtime,
        }
    }

    pub fn is_read_only(&self) -> bool {
        self.data_sources.process_events == "disabled"
    }

    /// 只看不录模式：没有任何采集在运行。
    fn read_only(config: &AppConfig, runtime: RuntimeTruthStatus) -> Self {
        Self {
            sampling: SamplingStatus {
                poll_interval_ms: config.poll_interval_ms,
                probe_enabled: false,
                probe_interval_ms: None,
            },
            data_sources: DataSourceStatus {
                process_events: "disabled".into(),
                foreground_window: "disabled".into(),
                hardware_probe: "disabled".into(),
            },
            runtime,
        }
    }

    pub fn set_hardware_probe_status(&mut self, status: &str) {
        self.data_sources.hardware_probe = status.to_string();
    }
}

impl RuntimeTruthStatus {
    fn detect() -> Self {
        let host_is_windows = cfg!(windows);

        Self {
            host_os: std::env::consts::OS.to_string(),
            host_is_windows,
            capture_mode: if host_is_windows {
                "windows-host".into()
            } else {
                "non-windows-preview".into()
            },
            cpu_name: detect_cpu_name(),
            foreground_window_support: if has_interactive_desktop() {
                "native".into()
            } else {
                "degraded".into()
            },
        }
    }
}

fn detect_cpu_name() -> String {
    System::new_with_specifics(RefreshKind::new().with_cpu(CpuRefreshKind::new()))
        .cpus()
        .first()
        .map(|cpu| cpu.brand().trim().to_string())
        .unwrap_or_default()
}
