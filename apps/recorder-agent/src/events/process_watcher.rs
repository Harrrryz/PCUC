use std::collections::{BTreeMap, BTreeSet, HashMap};

use sysinfo::System;

use crate::events::process_identity::{resolve_process_app_identity, ResolvedProcessAppIdentity};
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

/// 同一软件中同名进程的合计样本，以有窗口的进程（没有则取内存最大的）作为代表。
#[derive(Debug, Clone, PartialEq)]
pub struct AppSample {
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
    pub process_count: Option<u32>,
}

/// 读取软件信息较慢，同一进程只解析一次。
#[derive(Default)]
pub struct AppIdentityCache(HashMap<(u32, u64), Option<ResolvedProcessAppIdentity>>);

impl AppIdentityCache {
    pub fn resolve(&mut self, pid: u32, process: &ProcessSnapshot) -> Option<ResolvedProcessAppIdentity> {
        self.0
            .entry((pid, process.start_time))
            .or_insert_with(|| {
                resolve_process_app_identity(pid, process.exe_path.as_deref(), &process.process_name)
                    .filter(|identity| !is_windows_component_label(&identity.group_label))
            })
            .clone()
    }

    pub fn retain_running(&mut self, snapshot: &BTreeMap<u32, ProcessSnapshot>) {
        self.0.retain(|(pid, start_time), _| {
            snapshot.get(pid).is_some_and(|process| process.start_time == *start_time)
        });
    }
}

/// 系统自带程序共用同一个产品名，合并后无法区分任务管理器、记事本等，因此按进程名统计。
fn is_windows_component_label(label: &str) -> bool {
    let label = label.to_ascii_lowercase();
    label.contains("windows") && label.contains("operating system")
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

/// 先按软件合计全部进程，再选出 CPU、内存占用最高的软件，以及所有打开了窗口的软件。
pub fn select_app_samples(
    snapshot: &BTreeMap<u32, ProcessSnapshot>,
    top_cpu_count: usize,
    top_memory_count: usize,
    mut resolve_identity: impl FnMut(u32, &ProcessSnapshot) -> Option<ResolvedProcessAppIdentity>,
) -> Vec<AppSample> {
    let mut samples = BTreeMap::<(String, String), AppSample>::new();
    let mut app_totals = BTreeMap::<String, (f64, u64)>::new();
    let mut representative_memory = HashMap::<u32, u64>::new();

    for (pid, process) in snapshot {
        let identity = resolve_identity(*pid, process);
        let app_key = identity
            .as_ref()
            .map_or_else(|| process.process_name.clone(), |identity| identity.group_key.clone());
        let total = app_totals.entry(app_key.clone()).or_default();
        total.0 += process.cpu_percent;
        total.1 = total.1.saturating_add(process.rss_bytes);

        let sample = samples
            .entry((app_key, process.process_name.clone()))
            .or_insert_with(|| {
                representative_memory.insert(*pid, process.rss_bytes);
                AppSample {
                    process_name: process.process_name.clone(),
                    pid: *pid,
                    exe_path: process.exe_path.clone(),
                    parent_pid: process.parent_pid,
                    has_window: process.has_window,
                    cpu_percent: 0.0,
                    rss_bytes: 0,
                    sample_reason: String::new(),
                    app_group_key: identity.as_ref().map(|identity| identity.group_key.clone()),
                    app_group_label: identity.map(|identity| identity.group_label),
                    process_count: Some(0),
                }
            });
        sample.cpu_percent += process.cpu_percent;
        sample.rss_bytes = sample.rss_bytes.saturating_add(process.rss_bytes);
        sample.process_count = sample.process_count.map(|count| count + 1);

        let rank = |has_window: Option<bool>, memory: u64| (has_window == Some(true), memory);
        let current_memory = representative_memory.get(&sample.pid).copied().unwrap_or(0);
        if rank(process.has_window, process.rss_bytes) > rank(sample.has_window, current_memory) {
            representative_memory.insert(*pid, process.rss_bytes);
            sample.pid = *pid;
            sample.exe_path = process.exe_path.clone();
            sample.parent_pid = process.parent_pid;
            sample.has_window = process.has_window;
        }
    }

    let top_cpu = top_apps(&app_totals, top_cpu_count, |left, right| right.0.total_cmp(&left.0));
    let top_memory = top_apps(&app_totals, top_memory_count, |left, right| right.1.cmp(&left.1));
    samples
        .into_iter()
        .filter_map(|((app_key, _), mut sample)| {
            let reasons = [
                (top_cpu.contains(&app_key), "top_cpu"),
                (top_memory.contains(&app_key), "top_memory"),
                (sample.has_window == Some(true), "window"),
            ];
            sample.sample_reason = reasons
                .into_iter()
                .filter_map(|(selected, reason)| selected.then_some(reason))
                .collect::<Vec<_>>()
                .join(",");
            (!sample.sample_reason.is_empty()).then_some(sample)
        })
        .collect()
}

fn top_apps(
    totals: &BTreeMap<String, (f64, u64)>,
    count: usize,
    compare: impl Fn(&(f64, u64), &(f64, u64)) -> std::cmp::Ordering,
) -> BTreeSet<String> {
    let mut ordered = totals.iter().collect::<Vec<_>>();
    ordered.sort_by(|left, right| compare(left.1, right.1));
    ordered.into_iter().take(count).map(|(key, _)| key.clone()).collect()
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
