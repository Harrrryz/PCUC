use std::collections::BTreeMap;

use recorder_agent::events::{
    process_identity::ResolvedProcessAppIdentity,
    process_watcher::{select_app_samples, AppSample, ProcessSnapshot},
};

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

fn select(snapshot: &BTreeMap<u32, ProcessSnapshot>, top_cpu: usize, top_memory: usize) -> Vec<AppSample> {
    select_app_samples(snapshot, top_cpu, top_memory, None, |_, _| None)
}

fn process(name: &str, has_window: bool, cpu_percent: f64, rss_bytes: u64) -> ProcessSnapshot {
    ProcessSnapshot {
        process_name: name.to_string(),
        start_time: 1,
        exe_path: None,
        parent_pid: None,
        has_window: Some(has_window),
        cpu_percent,
        rss_bytes,
    }
}

#[test]
fn selects_top_apps_and_every_windowed_app() {
    let selected = select(&sample_snapshot(), 1, 1);
    let reasons = selected
        .iter()
        .map(|sample| (sample.process_name.as_str(), sample.sample_reason.as_str()))
        .collect::<Vec<_>>();

    // updater.exe 没有窗口，也不在前列。
    assert_eq!(reasons, [("browser.exe", "top_memory,window"), ("game.exe", "top_cpu,window")]);
    assert_eq!(selected[1].exe_path.as_deref(), Some("C:/Games/game.exe"));
}

#[test]
fn ranks_multi_process_apps_by_their_total() {
    let mut snapshot = (0..120)
        .map(|index| (100 + index, process("chrome.exe", index == 7, 1.0, 10)))
        .collect::<BTreeMap<_, _>>();
    snapshot.insert(1, process("game.exe", false, 50.0, 500));

    let selected = select(&snapshot, 1, 1);

    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].process_count, Some(120));
    assert_eq!((selected[0].cpu_percent, selected[0].rss_bytes), (120.0, 1200));
    assert_eq!((selected[0].pid, selected[0].has_window), (107, Some(true)));
}

#[test]
fn adds_helper_processes_to_their_app_total() {
    let snapshot = BTreeMap::from([
        (1, process("music.exe", false, 1.0, 100)),
        (2, process("music-agent.exe", false, 30.0, 100)),
        (3, process("other.exe", false, 20.0, 150)),
    ]);
    let selected = select_app_samples(&snapshot, 1, 0, None, |pid, _| {
        (pid != 3).then(|| ResolvedProcessAppIdentity {
            group_key: "product:music".into(),
            group_label: "Music".into(),
        })
    });

    assert_eq!(selected.iter().map(|sample| sample.pid).collect::<Vec<_>>(), [2, 1]);
}
