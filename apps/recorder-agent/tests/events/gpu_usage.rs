use std::{collections::BTreeMap, thread, time::Duration};

use recorder_agent::events::{
    gpu_usage::{busiest_engine, combine_counters, GpuUsageMonitor},
    process_watcher::{select_app_samples, ProcessSnapshot},
};

fn counter(pid: u32, engine: &str, value: f64) -> (String, f64) {
    (format!("pid_{pid}_luid_0x0_0x1_phys_0_{engine}"), value)
}

fn process(name: &str) -> ProcessSnapshot {
    ProcessSnapshot {
        process_name: name.to_string(),
        start_time: 1,
        exe_path: None,
        parent_pid: None,
        has_window: Some(false),
        cpu_percent: 0.0,
        rss_bytes: 0,
    }
}

#[test]
fn reports_the_busiest_engine_like_task_manager() {
    let usage = combine_counters(
        [
            counter(7, "eng_0_engtype_3D", 12.0),
            counter(7, "eng_4_engtype_VideoDecode", 40.0),
            counter(8, "eng_0_engtype_3D", 0.0),
            ("_Total".to_string(), 52.0),
        ],
        [("pid_7_luid_0x0_0x1_phys_0".to_string(), 1024.0)],
    );

    assert_eq!(usage.len(), 1);
    assert_eq!(busiest_engine(&usage[&7].engines), Some(("VideoDecode", 40.0)));
    assert_eq!(usage[&7].dedicated_memory_bytes, 1024);
    assert_eq!(busiest_engine(&BTreeMap::new()), None);
}

#[test]
fn totals_gpu_usage_per_app_and_keeps_background_gpu_users() {
    let snapshot = BTreeMap::from([
        (1, process("chrome.exe")),
        (2, process("chrome.exe")),
        (3, process("miner.exe")),
        (4, process("idle.exe")),
    ]);
    let usage = combine_counters(
        [
            counter(1, "eng_0_engtype_3D", 10.0),
            counter(2, "eng_0_engtype_3D", 15.0),
            counter(2, "eng_4_engtype_VideoDecode", 20.0),
            counter(3, "eng_1_engtype_Compute_0", 90.0),
        ],
        [counter(1, "", 100.0), counter(2, "", 50.0)],
    );

    let samples = select_app_samples(&snapshot, 0, 0, Some(&usage), |_, _| None);

    assert_eq!(samples.len(), 2);
    assert_eq!((samples[0].gpu_percent, samples[0].gpu_engine.as_deref()), (Some(25.0), Some("3D")));
    assert_eq!(samples[0].gpu_memory_bytes, Some(150));
    assert_eq!((samples[1].process_name.as_str(), samples[1].sample_reason.as_str()), ("miner.exe", "top_gpu"));
    // 读不到显卡数据时记为未知，而不是 0。
    let without_gpu = select_app_samples(&snapshot, 1, 0, None, |_, _| None);
    assert_eq!(without_gpu[0].gpu_percent, None);
}

#[cfg(windows)]
#[test]
fn reads_counters_repeatedly_without_crashing() {
    let monitor = GpuUsageMonitor::start();
    thread::sleep(Duration::from_millis(2_500));

    // 没有显卡的机器读不到数据；读到时每个数值都应合理。
    for usage in monitor.latest().unwrap_or_default().values() {
        assert!(usage.engines.values().all(|percent| percent.is_finite() && *percent > 0.0));
    }
}
