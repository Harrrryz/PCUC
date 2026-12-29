use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use sysinfo::{ProcessRefreshKind, System, UpdateKind};

use crate::events::gpu_usage::{busiest_engine, GpuUsage};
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
    /// 最忙的显卡引擎的占用；为空表示读不到。
    pub gpu_percent: Option<f64>,
    pub gpu_engine: Option<String>,
    pub gpu_memory_bytes: Option<u64>,
}

const MAX_GPU_APPS: usize = 5;
const MIN_GPU_PERCENT: f64 = 1.0;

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
    // 只读需要的内容；磁盘读写等信息要逐个进程查询，很慢。
    system.refresh_processes_specifics(
        ProcessRefreshKind::new().with_cpu().with_memory().with_exe(UpdateKind::OnlyIfNotSet),
    );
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

/// sysinfo 第一次见到进程时占用接近 0，启动时最忙的那一段会漏掉，这里用进程的累计 CPU 时间补上。
pub fn add_startup_cpu(
    current: &mut BTreeMap<u32, ProcessSnapshot>,
    previous: &BTreeMap<u32, ProcessSnapshot>,
    previous_poll_seconds: u64,
    elapsed: Duration,
    cpu_time_of: impl Fn(u32) -> Option<Duration>,
) {
    // 第一次扫描时所有进程都是新的，但它们早就启动了。
    if previous.is_empty() || elapsed.is_zero() {
        return;
    }
    for (pid, process) in current.iter_mut() {
        let is_known = previous.get(pid).is_some_and(|known| known.start_time == process.start_time);
        // 启动时间只精确到秒。
        if is_known || process.start_time < previous_poll_seconds {
            continue;
        }
        if let Some(cpu_time) = cpu_time_of(*pid) {
            process.cpu_percent = cpu_time.as_secs_f64() / elapsed.as_secs_f64() * 100.0;
        }
    }
}

/// 进程启动以来用掉的 CPU 时间。
#[cfg(windows)]
pub fn process_cpu_time(pid: u32) -> Option<Duration> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user);
        let _ = CloseHandle(handle);
        result.ok()?;
    }
    // FILETIME 的单位是 100 纳秒。
    let ticks = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    Some(Duration::from_nanos((ticks(kernel) + ticks(user)) * 100))
}

#[cfg(not(windows))]
pub fn process_cpu_time(_pid: u32) -> Option<Duration> {
    None
}

/// 先按软件合计全部进程，再选出 CPU、内存、显卡占用最高的软件，以及所有打开了窗口的软件。
pub fn select_app_samples(
    snapshot: &BTreeMap<u32, ProcessSnapshot>,
    top_cpu_count: usize,
    top_memory_count: usize,
    gpu_usage: Option<&GpuUsage>,
    mut resolve_identity: impl FnMut(u32, &ProcessSnapshot) -> Option<ResolvedProcessAppIdentity>,
) -> Vec<AppSample> {
    let mut samples = BTreeMap::<(String, String), AppSample>::new();
    let mut app_totals = BTreeMap::<String, (f64, u64)>::new();
    let mut representative_memory = HashMap::<u32, u64>::new();
    let mut sample_engines = BTreeMap::<(String, String), BTreeMap<String, f64>>::new();
    let mut app_gpu_percent = BTreeMap::<String, f64>::new();

    for (pid, process) in snapshot {
        let identity = resolve_identity(*pid, process);
        let app_key = identity
            .as_ref()
            .map_or_else(|| process.process_name.clone(), |identity| identity.group_key.clone());
        let total = app_totals.entry(app_key.clone()).or_default();
        total.0 += process.cpu_percent;
        total.1 = total.1.saturating_add(process.rss_bytes);

        let sample_key = (app_key, process.process_name.clone());
        let process_gpu = gpu_usage.and_then(|usage| usage.get(pid));
        if let Some(process_gpu) = process_gpu {
            let engines = sample_engines.entry(sample_key.clone()).or_default();
            for (engine, percent) in &process_gpu.engines {
                *engines.entry(engine.clone()).or_default() += percent;
            }
        }

        let sample = samples
            .entry(sample_key)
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
                    gpu_percent: gpu_usage.map(|_| 0.0),
                    gpu_engine: None,
                    gpu_memory_bytes: gpu_usage.map(|_| 0),
                }
            });
        sample.cpu_percent += process.cpu_percent;
        sample.rss_bytes = sample.rss_bytes.saturating_add(process.rss_bytes);
        sample.process_count = sample.process_count.map(|count| count + 1);
        let gpu_memory = process_gpu.map_or(0, |usage| usage.dedicated_memory_bytes);
        sample.gpu_memory_bytes = sample.gpu_memory_bytes.map(|total| total.saturating_add(gpu_memory));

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

    for (sample_key, engines) in &sample_engines {
        if let (Some(sample), Some((engine, percent))) = (samples.get_mut(sample_key), busiest_engine(engines)) {
            sample.gpu_percent = Some(percent);
            sample.gpu_engine = Some(engine.to_string());
            *app_gpu_percent.entry(sample_key.0.clone()).or_default() += percent;
        }
    }
    let mut gpu_apps = app_gpu_percent
        .into_iter()
        .filter(|(_, percent)| *percent >= MIN_GPU_PERCENT)
        .collect::<Vec<_>>();
    gpu_apps.sort_by(|left, right| right.1.total_cmp(&left.1));
    let top_gpu = gpu_apps.into_iter().take(MAX_GPU_APPS).map(|(key, _)| key).collect::<BTreeSet<_>>();

    let top_cpu = top_apps(&app_totals, top_cpu_count, |left, right| right.0.total_cmp(&left.0));
    let top_memory = top_apps(&app_totals, top_memory_count, |left, right| right.1.cmp(&left.1));
    samples
        .into_iter()
        .filter_map(|((app_key, _), mut sample)| {
            let reasons = [
                (top_cpu.contains(&app_key), "top_cpu"),
                (top_memory.contains(&app_key), "top_memory"),
                (top_gpu.contains(&app_key), "top_gpu"),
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
