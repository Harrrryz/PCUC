use std::collections::BTreeMap;

use sysinfo::System;

pub fn take_process_snapshot(system: &mut System) -> BTreeMap<u32, String> {
    system.refresh_processes();
    system
        .processes()
        .iter()
        .map(|(pid, process)| (pid.as_u32(), process.name().to_string()))
        .collect()
}
