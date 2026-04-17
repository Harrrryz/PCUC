use std::collections::BTreeMap;

use pcuc_contracts::EventType;
use recorder_agent::events::process_diff::diff_processes;

#[test]
fn process_diff_emits_started_and_exited() {
    let previous = BTreeMap::from([
        (100_u32, "explorer.exe".to_string()),
        (200_u32, "cmd.exe".to_string()),
    ]);
    let current = BTreeMap::from([
        (100_u32, "explorer.exe".to_string()),
        (300_u32, "notepad.exe".to_string()),
    ]);

    let events = diff_processes("2026-04-16T20:00:00Z", &previous, &current);

    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event_type, EventType::ProcessExited);
    assert_eq!(events[1].event_type, EventType::ProcessStarted);
}
