const BUNDLED_PROBE_PATH: &str = "hardware-probe/PCUCHardwareProbe.exe";

/// 发布包自带探针程序；开发环境没有时通过 `dotnet run` 启动。
fn default_probe_command() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|path| Some(path.parent()?.join(BUNDLED_PROBE_PATH)))
        .filter(|path| path.is_file())
        .map_or_else(|| "dotnet".to_string(), |path| path.to_string_lossy().into_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppMode {
    Record,
    /// 只提供读取接口，不录制。
    Serve,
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
    pub tuning_profile_path: Option<String>,
    /// 启动时删除早于该天数的录制；为空时不清理。
    pub retain_days: Option<u32>,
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
            api_port: 18787,
            enable_probe: true,
            probe_command: default_probe_command(),
            probe_interval_ms: 1000,
            probe_batch_count: 3,
            tuning_profile_path: None,
            retain_days: None,
            mode: AppMode::Record,
        };

        let mut args = args.into_iter().map(Into::into).skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--print-events" => config.print_events = true,
                "--no-probe" => config.enable_probe = false,
                "--serve" => config.mode = AppMode::Serve,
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
                "--tuning-profile" => config.tuning_profile_path = args.next(),
                "--retain-days" => {
                    config.retain_days = args
                        .next()
                        .and_then(|value| value.parse().ok())
                        .filter(|days| *days > 0);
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
