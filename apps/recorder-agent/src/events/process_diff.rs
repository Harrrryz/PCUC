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
        if !current.contains_key(pid) {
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
        if !previous.contains_key(pid) {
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
