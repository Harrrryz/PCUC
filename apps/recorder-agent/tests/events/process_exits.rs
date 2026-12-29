use std::collections::BTreeMap;
use std::time::Duration;

use recorder_agent::events::{
    process_exits::{CountedCpu, ExitedProcess},
    process_watcher::ProcessSnapshot,
};

const POLL: Duration = Duration::from_millis(500);

fn running(start_time: u64, cpu_percent: f64) -> ProcessSnapshot {
    ProcessSnapshot {
        process_name: "app.exe".into(),
        start_time,
        exe_path: None,
        parent_pid: None,
        has_window: Some(true),
        cpu_percent,
        rss_bytes: 1,
    }
}

fn exited(pid: u32, start_time: u64, lifetime_ms: u64, cpu_ms: u64) -> ExitedProcess {
    ExitedProcess {
        pid,
        start_time,
        process_name: "burst.exe".into(),
        exe_path: Some(r"C:\burst.exe".into()),
        parent_pid: Some(1),
        lifetime: Duration::from_millis(lifetime_ms),
        cpu_time: Duration::from_millis(cpu_ms),
    }
}

#[test]
fn counts_a_program_that_ran_between_two_scans() {
    let mut snapshot = BTreeMap::from([(1, running(1, 5.0))]);
    let mut counted = CountedCpu::default();
    counted.add_missed(&mut snapshot, vec![exited(7, 100, 300, 1_000)], POLL);

    // 0.5 秒里用了 1 秒 CPU，等于两个线程占满。
    assert_eq!(snapshot[&7].cpu_percent, 200.0);
    assert_eq!((snapshot[&7].process_name.as_str(), snapshot[&7].has_window), ("burst.exe", Some(false)));
    assert_eq!(snapshot[&1].cpu_percent, 5.0);
}

#[test]
fn adds_only_the_part_that_scans_did_not_see() {
    let known = BTreeMap::from([(1, running(1, 0.0))]);
    let seen = BTreeMap::from([(1, running(1, 0.0)), (7, running(100, 100.0))]);
    let mut counted = CountedCpu::default();
    counted.observe(&seen, &known, POLL);
    counted.observe(&seen, &seen, POLL);

    // 两次扫描一共算了 1 秒，实际用了 1.4 秒。
    let mut snapshot = known.clone();
    counted.add_missed(&mut snapshot, vec![exited(7, 100, 1_400, 1_400)], POLL);
    assert!((snapshot[&7].cpu_percent - 80.0).abs() < 1e-6, "{}", snapshot[&7].cpu_percent);

    // 已经全部算过的不再补。
    counted.observe(&seen, &known, POLL);
    let mut snapshot = known;
    counted.add_missed(&mut snapshot, vec![exited(7, 100, 500, 505)], POLL);
    assert!(!snapshot.contains_key(&7));
}

#[test]
fn never_credits_a_long_running_program_with_its_whole_life() {
    let known = BTreeMap::from([(7, running(100, 1.0))]);
    let mut counted = CountedCpu::default();
    counted.observe(&known, &BTreeMap::new(), POLL);
    counted.observe(&known, &known, POLL);

    let mut snapshot = BTreeMap::new();
    counted.add_missed(&mut snapshot, vec![exited(7, 100, 3_600_000, 900_000)], POLL);
    assert!(snapshot.is_empty());
}

#[test]
fn ignores_a_process_id_that_was_reused() {
    let mut snapshot = BTreeMap::from([(7, running(200, 3.0))]);
    CountedCpu::default().add_missed(&mut snapshot, vec![exited(7, 100, 300, 1_000)], POLL);
    assert_eq!(snapshot[&7], running(200, 3.0));
}

/// 需要管理员权限；没有权限时只确认会报错而不是卡住。
#[cfg(windows)]
#[test]
fn reports_the_cpu_time_of_real_programs() {
    use recorder_agent::events::process_exits::ProcessExitMonitor;

    let Ok(monitor) = ProcessExitMonitor::start("PCUC Process Exits Test") else {
        eprintln!("skipped: administrator rights are needed");
        return;
    };
    let script = "$e=(Get-Date).AddMilliseconds(400); while((Get-Date) -lt $e){}";
    let mut child = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", script])
        .spawn()
        .unwrap();
    let pid = child.id();
    child.wait().unwrap();
    std::thread::sleep(Duration::from_secs(1));

    let exited = monitor.drain().into_iter().find(|process| process.pid == pid).expect("no exit event");
    assert_eq!(exited.process_name.to_ascii_lowercase(), "powershell.exe");
    assert!(exited.exe_path.unwrap().to_ascii_lowercase().starts_with(r"c:\windows\"));
    assert_eq!(exited.parent_pid, Some(std::process::id()));
    assert!(exited.cpu_time > Duration::from_millis(300), "{:?}", exited.cpu_time);
    assert!(exited.cpu_time < exited.lifetime * 3, "{:?} in {:?}", exited.cpu_time, exited.lifetime);
}