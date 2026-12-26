use std::collections::BTreeMap;

use pcuc_contracts::EventType;
use recorder_agent::events::{
    process_diff::diff_processes,
    process_watcher::ProcessSnapshot,
};

#[test]
fn process_diff_emits_started_and_exited() {
    let previous = BTreeMap::from([
        (
            100_u32,
            ProcessSnapshot {
                process_name: "explorer.exe".to_string(),
                start_time: 1,
                exe_path: Some("C:/Windows/explorer.exe".to_string()),
                parent_pid: Some(4),
                has_window: Some(true),
                cpu_percent: 0.0,
                rss_bytes: 0,
            },
        ),
        (
            200_u32,
            ProcessSnapshot {
                process_name: "cmd.exe".to_string(),
                start_time: 1,
                exe_path: Some("C:/Windows/System32/cmd.exe".to_string()),
                parent_pid: Some(100),
                has_window: Some(true),
                cpu_percent: 0.0,
                rss_bytes: 0,
            },
        ),
    ]);
    let current = BTreeMap::from([
        (
            100_u32,
            ProcessSnapshot {
                process_name: "explorer.exe".to_string(),
                start_time: 1,
                exe_path: Some("C:/Windows/explorer.exe".to_string()),
                parent_pid: Some(4),
                has_window: Some(true),
                cpu_percent: 0.0,
                rss_bytes: 0,
            },
        ),
        (
            300_u32,
            ProcessSnapshot {
                process_name: "notepad.exe".to_string(),
                start_time: 1,
                exe_path: Some("C:/Windows/System32/notepad.exe".to_string()),
                parent_pid: Some(100),
                has_window: Some(true),
                cpu_percent: 0.0,
                rss_bytes: 0,
            },
        ),
    ]);

    let events = diff_processes("2026-04-16T20:00:00Z", &previous, &current);

    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event_type, EventType::ProcessExited);
    assert_eq!(events[1].event_type, EventType::ProcessStarted);
}

#[test]
fn process_diff_detects_reused_pid() {
    let snapshot = |start_time| {
        BTreeMap::from([(
            100_u32,
            ProcessSnapshot {
                process_name: "cmd.exe".to_string(),
                start_time,
                exe_path: None,
                parent_pid: None,
                has_window: None,
                cpu_percent: 0.0,
                rss_bytes: 0,
            },
        )])
    };

    let events = diff_processes("2026-04-16T20:00:00Z", &snapshot(1), &snapshot(2));

    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event_type, EventType::ProcessExited);
    assert_eq!(events[1].event_type, EventType::ProcessStarted);
    assert!(diff_processes("2026-04-16T20:00:00Z", &snapshot(1), &snapshot(1)).is_empty());
}
