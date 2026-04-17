use recorder_agent::config::{AppConfig, AppMode};

#[test]
fn parses_export_session_json_mode() {
    let config = AppConfig::from_args([
        "recorder-agent",
        "--db-path",
        "pcuc-phase1.db",
        "--export-session-json",
        "session-42",
    ]);

    assert_eq!(config.db_path, "pcuc-phase1.db");
    assert_eq!(
        config.mode,
        AppMode::ExportSessionJson {
            session_id: "session-42".into(),
        }
    );
}
