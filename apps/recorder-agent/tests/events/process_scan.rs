use std::time::Duration;

use recorder_agent::events::process_scan::{ProcessScanner, RawProcess};

const POLL: Option<Duration> = Some(Duration::from_millis(500));
/// 2020-01-01 对应的 1601 年以来的 100 纳秒数。
const CREATED: u64 = 132_223_104_000_000_000;

fn raw(pid: u32, created: u64, cpu_ms: u64) -> RawProcess {
    RawProcess {
        pid,
        parent_pid: 0,
        created,
        cpu_ticks: cpu_ms * 10_000,
        rss_bytes: 1,
        name: format!("{pid}.exe"),
    }
}

#[test]
fn uses_the_cpu_time_added_since_the_last_scan() {
    let mut scanner = ProcessScanner::default();
    let first = scanner.update(vec![raw(1, CREATED, 60_000)], None, |_| None);
    // 第一次扫描不知道以前的占用是什么时候产生的。
    assert_eq!(first[&1].cpu_percent, 0.0);
    assert_eq!((first[&1].start_time, first[&1].parent_pid), (1_577_836_800, None));

    let second = scanner.update(vec![raw(1, CREATED, 61_000), raw(2, CREATED + 1, 250)], POLL, |_| None);
    assert_eq!(second[&1].cpu_percent, 200.0);
    // 刚启动的程序，启动时用掉的也要算上。
    assert_eq!(second[&2].cpu_percent, 50.0);
}

#[test]
fn treats_a_reused_process_id_as_a_new_program() {
    let mut scanner = ProcessScanner::default();
    scanner.update(vec![raw(1, CREATED, 60_000)], None, |_| Some("old.exe".into()));
    let reused = scanner.update(vec![raw(1, CREATED + 1, 100)], POLL, |_| Some("new.exe".into()));
    assert_eq!((reused[&1].cpu_percent, reused[&1].exe_path.as_deref()), (20.0, Some("new.exe")));
}

#[test]
fn looks_up_the_path_of_each_program_only_once() {
    let lookups = std::cell::Cell::new(0);
    let look_up = |_| {
        lookups.set(lookups.get() + 1);
        Some("app.exe".to_string())
    };
    let mut scanner = ProcessScanner::default();
    scanner.update(vec![raw(1, CREATED, 0)], None, look_up);
    let second = scanner.update(vec![raw(1, CREATED, 0)], POLL, look_up);
    assert_eq!((lookups.get(), second[&1].exe_path.as_deref()), (1, Some("app.exe")));
}

#[cfg(windows)]
#[test]
fn measures_this_program() {
    let mut scanner = ProcessScanner::default();
    let pid = std::process::id();
    let first = scanner.scan().unwrap();
    assert_eq!(first[&pid].exe_path.as_deref(), std::env::current_exe().unwrap().to_str());
    assert!(first[&pid].rss_bytes > 1024 * 1024);
    assert_eq!(first[&0].cpu_percent, 0.0);

    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_millis(300) {}
    let busy = scanner.scan().unwrap()[&pid].cpu_percent;
    // 系统按约 16 毫秒一格统计；其他测试同时在跑，会高于一个核心。
    assert!(busy > 50.0, "{busy}");

    std::thread::sleep(Duration::from_millis(300));
    assert!(scanner.scan().unwrap()[&0].cpu_percent == 0.0);
}