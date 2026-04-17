#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppMode {
    Record,
    ExportSessionJson { session_id: String },
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub poll_interval_ms: u64,
    pub print_events: bool,
    pub db_path: String,
    pub api_port: u16,
    pub enable_probe: bool,
    pub probe_command: String,
    pub probe_interval_ms: u64,
    pub probe_batch_count: usize,
    pub mode: AppMode,
}

impl AppConfig {
    pub fn from_env() -> Self {
        Self::from_args(std::env::args())
    }

    pub fn from_args<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut config = Self {
            poll_interval_ms: 500,
            print_events: false,
            db_path: "pcuc-phase0.db".into(),
            api_port: 8787,
            enable_probe: true,
            probe_command: "dotnet".into(),
            probe_interval_ms: 1000,
            probe_batch_count: 3,
            mode: AppMode::Record,
        };

        let mut args = args.into_iter().map(Into::into).skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--print-events" => config.print_events = true,
                "--no-probe" => config.enable_probe = false,
                "--export-session-json" => {
                    if let Some(value) = args.next() {
                        config.mode = AppMode::ExportSessionJson { session_id: value };
                    }
                }
                "--poll-interval-ms" => {
                    if let Some(value) = args.next() {
                        config.poll_interval_ms = value.parse().unwrap_or(config.poll_interval_ms);
                    }
                }
                "--db-path" => {
                    if let Some(value) = args.next() {
                        config.db_path = value;
                    }
                }
                "--api-port" => {
                    if let Some(value) = args.next() {
                        config.api_port = value.parse().unwrap_or(config.api_port);
                    }
                }
                "--probe-command" => {
                    if let Some(value) = args.next() {
                        config.probe_command = value;
                    }
                }
                "--probe-interval-ms" => {
                    if let Some(value) = args.next() {
                        config.probe_interval_ms = value.parse().unwrap_or(config.probe_interval_ms);
                    }
                }
                "--probe-batch-count" => {
                    if let Some(value) = args.next() {
                        config.probe_batch_count = value.parse().unwrap_or(config.probe_batch_count);
                    }
                }
                _ => {}
            }
        }

        config
    }
}
