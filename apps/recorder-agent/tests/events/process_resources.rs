use std::collections::BTreeMap;

use recorder_agent::events::process_watcher::{select_process_samples, ProcessSnapshot};

fn sample_snapshot() -> BTreeMap<u32, ProcessSnapshot> {
    BTreeMap::from([
        (
            1001,
            ProcessSnapshot {
                process_name: "game.exe".to_string(),
                start_time: 1,
                exe_path: Some("C:/Games/game.exe".to_string()),
                parent_pid: Some(900),
                has_window: Some(true),
                cpu_percent: 78.5,
                rss_bytes: 512 * 1024 * 1024,
            },
        ),
        (
            1002,
            ProcessSnapshot {
                process_name: "browser.exe".to_string(),
                start_time: 1,
                exe_path: Some("C:/Program Files/Browser/browser.exe".to_string()),
                parent_pid: Some(901),
                has_window: Some(true),
                cpu_percent: 12.0,
                rss_bytes: 1024 * 1024 * 1024,
            },
        ),
        (
            1003,
            ProcessSnapshot {
                process_name: "updater.exe".to_string(),
                start_time: 1,
                exe_path: Some("C:/Updater/updater.exe".to_string()),
                parent_pid: Some(500),
                has_window: Some(false),
                cpu_percent: 55.0,
                rss_bytes: 128 * 1024 * 1024,
            },
        ),
    ])
}

#[test]
fn selects_top_cpu_and_memory_processes_without_duplicate_rows() {
    let selected = select_process_samples(&sample_snapshot(), 1, 2);

    assert_eq!(selected.len(), 2);
    assert_eq!(selected[0].pid, 1001);
    assert_eq!(selected[0].process_name, "game.exe");
    assert_eq!(selected[0].exe_path.as_deref(), Some("C:/Games/game.exe"));
    assert_eq!(selected[0].parent_pid, Some(900));
    assert_eq!(selected[0].has_window, Some(true));
    assert_eq!(selected[0].sample_reason, "top_cpu,top_memory");

    assert_eq!(selected[1].pid, 1002);
    assert_eq!(selected[1].process_name, "browser.exe");
    assert_eq!(
        selected[1].exe_path.as_deref(),
        Some("C:/Program Files/Browser/browser.exe")
    );
    assert_eq!(selected[1].parent_pid, Some(901));
    assert_eq!(selected[1].has_window, Some(true));
    assert_eq!(selected[1].sample_reason, "top_memory");
}

#[test]
fn merges_sampling_reasons_when_same_process_is_selected_twice() {
    let selected = select_process_samples(
        &BTreeMap::from([
            (
                1001,
                ProcessSnapshot {
                    process_name: "game.exe".to_string(),
                    start_time: 1,
                    exe_path: Some("C:/Games/game.exe".to_string()),
                    parent_pid: Some(900),
                    has_window: Some(true),
                    cpu_percent: 78.5,
                    rss_bytes: 2 * 1024 * 1024 * 1024,
                },
            ),
            (
                1002,
                ProcessSnapshot {
                    process_name: "browser.exe".to_string(),
                    start_time: 1,
                    exe_path: Some("C:/Program Files/Browser/browser.exe".to_string()),
                    parent_pid: Some(901),
                    has_window: Some(true),
                    cpu_percent: 12.0,
                    rss_bytes: 1024 * 1024 * 1024,
                },
            ),
        ]),
        1,
        1,
    );

    let game = selected.iter().find(|sample| sample.pid == 1001).expect("game sample");

    assert_eq!(game.process_name, "game.exe");
    assert_eq!(game.exe_path.as_deref(), Some("C:/Games/game.exe"));
    assert_eq!(game.parent_pid, Some(900));
    assert_eq!(game.has_window, Some(true));
    assert_eq!(game.sample_reason, "top_cpu,top_memory");
}
