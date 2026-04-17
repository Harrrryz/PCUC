use chrono::Utc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    fn as_str(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

pub fn format_log_line_at(timestamp_utc: &str, level: LogLevel, component: &str, message: &str) -> String {
    format!(
        "{timestamp_utc} [{}] [{component}] {message}",
        level.as_str()
    )
}

pub fn log_info(component: &str, message: &str) {
    emit(LogLevel::Info, component, message);
}

pub fn log_warn(component: &str, message: &str) {
    emit(LogLevel::Warn, component, message);
}

pub fn log_error(component: &str, message: &str) {
    emit(LogLevel::Error, component, message);
}

fn emit(level: LogLevel, component: &str, message: &str) {
    eprintln!(
        "{}",
        format_log_line_at(&Utc::now().to_rfc3339(), level, component, message)
    );
}
