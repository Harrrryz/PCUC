use std::collections::{BTreeMap, BTreeSet};

use sysinfo::System;

use crate::events::process_identity::resolve_process_app_identity;
use crate::events::window_watcher::visible_window_pids;

#[derive(Debug, Clone, PartialEq)]
pub struct ProcessSnapshot {
    pub process_name: String,
    pub start_time: u64,
    pub exe_path: Option<String>,
    pub parent_pid: Option<u32>,
    pub has_window: Option<bool>,
    pub cpu_percent: f64,
    pub rss_bytes: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProcessSample {
    pub process_name: String,
    pub pid: u32,
    pub exe_path: Option<String>,
    pub parent_pid: Option<u32>,
    pub has_window: Option<bool>,
    pub cpu_percent: f64,
    pub rss_bytes: u64,
    pub sample_reason: String,
    pub app_group_key: Option<String>,
    pub app_group_label: Option<String>,
}

pub fn take_process_snapshot(system: &mut System) -> BTreeMap<u32, ProcessSnapshot> {
    system.refresh_processes();
    let mut snapshot = system
        .processes()
        .iter()
        .map(|(pid, process)| {
            (
                pid.as_u32(),
                ProcessSnapshot {
                    process_name: process.name().to_string(),
                    start_time: process.start_time(),
                    exe_path: process
                        .exe()
                        .map(|path| path.to_string_lossy().to_string())
                        .filter(|path| !path.is_empty()),
                    parent_pid: process.parent().map(|pid| pid.as_u32()),
                    has_window: None,
                    cpu_percent: process.cpu_usage() as f64,
                    rss_bytes: process.memory(),
                },
            )
        })
        .collect::<BTreeMap<_, _>>();
    apply_visible_window_hints(&mut snapshot, visible_window_pids().as_ref());
    snapshot
}

pub fn select_process_samples(
    snapshot: &BTreeMap<u32, ProcessSnapshot>,
    top_cpu_count: usize,
    top_memory_count: usize,
) -> Vec<ProcessSample> {
    let mut selected = BTreeMap::<u32, ProcessSample>::new();

    let mut by_cpu = snapshot
        .iter()
        .map(|(pid, process)| (*pid, process))
        .collect::<Vec<_>>();
    by_cpu.sort_by(|left, right| {
        right
            .1
            .cpu_percent
            .partial_cmp(&left.1.cpu_percent)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.1.process_name.cmp(&right.1.process_name))
    });

    for (pid, process) in by_cpu.into_iter().take(top_cpu_count) {
        selected
            .entry(pid)
            .and_modify(|sample| merge_sample_reason(&mut sample.sample_reason, "top_cpu"))
            .or_insert_with(|| ProcessSample {
                process_name: process.process_name.clone(),
                pid,
                exe_path: process.exe_path.clone(),
                parent_pid: process.parent_pid,
                has_window: process.has_window,
                cpu_percent: process.cpu_percent,
                rss_bytes: process.rss_bytes,
                sample_reason: "top_cpu".to_string(),
                app_group_key: None,
                app_group_label: None,
            });
    }

    let mut by_memory = snapshot
        .iter()
        .map(|(pid, process)| (*pid, process))
        .collect::<Vec<_>>();
    by_memory.sort_by(|left, right| {
        right
            .1
            .rss_bytes
            .cmp(&left.1.rss_bytes)
            .then_with(|| left.1.process_name.cmp(&right.1.process_name))
    });

    for (pid, process) in by_memory.into_iter().take(top_memory_count) {
        selected
            .entry(pid)
            .and_modify(|sample| merge_sample_reason(&mut sample.sample_reason, "top_memory"))
            .or_insert_with(|| ProcessSample {
                process_name: process.process_name.clone(),
                pid,
                exe_path: process.exe_path.clone(),
                parent_pid: process.parent_pid,
                has_window: process.has_window,
                cpu_percent: process.cpu_percent,
                rss_bytes: process.rss_bytes,
                sample_reason: "top_memory".to_string(),
                app_group_key: None,
                app_group_label: None,
            });
    }

    let mut samples = selected.into_values().collect::<Vec<_>>();
    for sample in &mut samples {
        if let Some(identity) = resolve_process_app_identity(
            sample.pid,
            sample.exe_path.as_deref(),
            &sample.process_name,
        ) {
            sample.app_group_key = Some(identity.group_key);
            sample.app_group_label = Some(identity.group_label);
        }
    }

    samples
}

fn merge_sample_reason(current: &mut String, next: &str) {
    if current.split(',').any(|value| value == next) {
        return;
    }

    current.push(',');
    current.push_str(next);
}

fn apply_visible_window_hints(
    snapshot: &mut BTreeMap<u32, ProcessSnapshot>,
    visible_window_pids: Option<&BTreeSet<u32>>,
) {
    let Some(visible_window_pids) = visible_window_pids else {
        return;
    };

    for (pid, process) in snapshot.iter_mut() {
        process.has_window = Some(visible_window_pids.contains(pid));
    }
}
