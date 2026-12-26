use std::collections::BTreeMap;

use pcuc_contracts::{EventRecord, EventType};

use crate::events::process_watcher::ProcessSnapshot;
use crate::session::models::make_event;

pub fn diff_processes(
    timestamp_utc: &str,
    previous: &BTreeMap<u32, ProcessSnapshot>,
    current: &BTreeMap<u32, ProcessSnapshot>,
) -> Vec<EventRecord> {
    let mut events = Vec::new();

    for (pid, process) in previous {
        if !contains_same_process(current, pid, process) {
            events.push(make_event(
                timestamp_utc,
                EventType::ProcessExited,
                process.process_name.clone(),
                *pid,
                "process disappeared from snapshot".into(),
            ));
        }
    }

    for (pid, process) in current {
        if !contains_same_process(previous, pid, process) {
            events.push(make_event(
                timestamp_utc,
                EventType::ProcessStarted,
                process.process_name.clone(),
                *pid,
                "process appeared in snapshot".into(),
            ));
        }
    }

    events.sort_by(|a, b| a.process_name.cmp(&b.process_name));
    events
}

/// PID 会被系统复用，需要连同名称和启动时间一起判断是否为同一进程。
fn contains_same_process(
    snapshot: &BTreeMap<u32, ProcessSnapshot>,
    pid: &u32,
    process: &ProcessSnapshot,
) -> bool {
    snapshot.get(pid).is_some_and(|other| {
        other.process_name == process.process_name && other.start_time == process.start_time
    })
}
