use std::collections::BTreeMap;

use pcuc_contracts::{EventRecord, EventType};

use crate::session::models::make_event;

pub fn diff_processes(
    timestamp_utc: &str,
    previous: &BTreeMap<u32, String>,
    current: &BTreeMap<u32, String>,
) -> Vec<EventRecord> {
    let mut events = Vec::new();

    for (pid, name) in previous {
        if !current.contains_key(pid) {
            events.push(make_event(
                timestamp_utc,
                EventType::ProcessExited,
                name.clone(),
                *pid,
                "process disappeared from snapshot".into(),
            ));
        }
    }

    for (pid, name) in current {
        if !previous.contains_key(pid) {
            events.push(make_event(
                timestamp_utc,
                EventType::ProcessStarted,
                name.clone(),
                *pid,
                "process appeared in snapshot".into(),
            ));
        }
    }

    events.sort_by(|a, b| a.process_name.cmp(&b.process_name));
    events
}
