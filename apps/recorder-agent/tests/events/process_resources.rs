use std::collections::BTreeMap;
use std::time::Duration;

use recorder_agent::events::{
    process_identity::ResolvedProcessAppIdentity,
    process_watcher::{add_startup_cpu, process_cpu_time, select_app_samples, AppSample, ProcessSnapshot},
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

#[test]
fn counts_the_cpu_time_a_process_used_while_starting() {
    let known = process("known.exe", false, 5.0, 0);
    let started = |start_time| ProcessSnapshot { start_time, ..process("new.exe", false, 0.0, 0) };
    let previous = BTreeMap::from([(1, known.clone()), (2, known.clone())]);
    // 2 号被新程序重复使用；4 号早就启动了，只是之前没扫描到。
    let mut current = BTreeMap::from([(1, known), (2, started(100)), (3, started(101)), (4, started(50))]);
    let cpu_time = |pid| (pid != 3).then_some(Duration::from_millis(3_000));

    add_startup_cpu(&mut current, &previous, 100, Duration::from_secs(2), cpu_time);
    let percents = current.values().map(|process| process.cpu_percent).collect::<Vec<_>>();
    assert_eq!(percents, [5.0, 150.0, 0.0, 0.0]);

    let mut first_scan = BTreeMap::from([(2, started(100))]);
    add_startup_cpu(&mut first_scan, &BTreeMap::new(), 100, Duration::from_secs(2), cpu_time);
    assert_eq!(first_scan[&2].cpu_percent, 0.0);
}

#[cfg(windows)]
#[test]
fn reads_the_cpu_time_of_a_process() {
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_millis(100) {}
    let used = process_cpu_time(std::process::id()).unwrap();
    assert!(used > Duration::from_millis(30) && used < Duration::from_secs(60), "{used:?}");
}