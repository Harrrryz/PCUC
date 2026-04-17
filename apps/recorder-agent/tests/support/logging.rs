use recorder_agent::support::logging::{format_log_line_at, LogLevel};

#[test]
fn formats_info_log_lines_with_timestamp_component_and_message() {
    let line = format_log_line_at(
        "2026-04-17T22:30:00Z",
        LogLevel::Info,
        "recorder",
        "session started: session-1",
    );

    assert_eq!(
        line,
        "2026-04-17T22:30:00Z [INFO] [recorder] session started: session-1"
    );
}

#[test]
fn formats_error_log_lines_with_timestamp_component_and_message() {
    let line = format_log_line_at(
        "2026-04-17T22:31:00Z",
        LogLevel::Error,
        "probe",
        "hardware probe stream failed",
    );

    assert_eq!(
        line,
        "2026-04-17T22:31:00Z [ERROR] [probe] hardware probe stream failed"
    );
}
