//! 扫描全部进程。Windows 一次查询就能给出所有进程的 CPU 时间、内存和启动时间，
//! 不用再逐个打开几百个进程去问，录制器自己的占用才足够低。

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use crate::events::process_watcher::ProcessSnapshot;

/// CPU 时间以 100 纳秒为单位。
const TICKS_PER_SECOND: f64 = 10_000_000.0;

/// 系统返回的一个进程的原始数据。
#[derive(Debug, Clone, PartialEq)]
pub struct RawProcess {
    pub pid: u32,
    pub parent_pid: u32,
    /// 1601 年以来的 100 纳秒数。
    pub created: u64,
    pub cpu_ticks: u64,
    pub rss_bytes: u64,
    pub name: String,
}

struct KnownProcess {
    cpu_ticks: u64,
    exe_path: Option<String>,
}

/// 记住上次扫描的结果，用两次扫描之间增加的 CPU 时间计算占用。
#[derive(Default)]
pub struct ProcessScanner {
    known: HashMap<(u32, u64), KnownProcess>,
    scanned_at: Option<Instant>,
    #[cfg(windows)]
    buffer: Vec<u64>,
}

impl ProcessScanner {
    #[cfg(windows)]
    pub fn scan(&mut self) -> anyhow::Result<BTreeMap<u32, ProcessSnapshot>> {
        let processes = windows_impl::query_processes(&mut self.buffer)?;
        let now = Instant::now();
        let elapsed = self.scanned_at.replace(now).map(|scanned_at| now - scanned_at);
        let mut snapshot = self.update(processes, elapsed, windows_impl::query_exe_path);
        if let Some(window_pids) = crate::events::window_watcher::visible_window_pids() {
            for (pid, process) in &mut snapshot {
                process.has_window = Some(window_pids.contains(pid));
            }
        }
        Ok(snapshot)
    }

    #[cfg(not(windows))]
    pub fn scan(&mut self) -> anyhow::Result<BTreeMap<u32, ProcessSnapshot>> {
        anyhow::bail!("only supported on Windows")
    }

    /// `elapsed` 为空表示第一次扫描：所有进程都是新见到的，但它们早就启动了，不能把以前的占用算进来。
    pub fn update(
        &mut self,
        processes: Vec<RawProcess>,
        elapsed: Option<Duration>,
        exe_path_of: impl Fn(u32) -> Option<String>,
    ) -> BTreeMap<u32, ProcessSnapshot> {
        let mut previous = std::mem::take(&mut self.known);
        processes
            .into_iter()
            .map(|process| {
                let key = (process.pid, process.created);
                let known = previous.remove(&key);
                // 两次扫描之间才启动的程序，用掉的 CPU 全部算在这一次。
                let counted_ticks = known.as_ref().map_or(0, |known| known.cpu_ticks);
                let used_ticks = process.cpu_ticks.saturating_sub(counted_ticks);
                let cpu_percent = elapsed.filter(|elapsed| !elapsed.is_zero()).map_or(0.0, |elapsed| {
                    used_ticks as f64 / TICKS_PER_SECOND / elapsed.as_secs_f64() * 100.0
                });
                let exe_path = known.map_or_else(|| exe_path_of(process.pid), |known| known.exe_path);
                self.known
                    .insert(key, KnownProcess { cpu_ticks: process.cpu_ticks, exe_path: exe_path.clone() });
                (
                    process.pid,
                    ProcessSnapshot {
                        process_name: process.name,
                        start_time: unix_seconds(process.created),
                        exe_path,
                        parent_pid: (process.parent_pid != 0).then_some(process.parent_pid),
                        has_window: None,
                        cpu_percent,
                        rss_bytes: process.rss_bytes,
                    },
                )
            })
            .collect()
    }
}

fn unix_seconds(created: u64) -> u64 {
    /// 1601 年到 1970 年的秒数。
    const UNIX_EPOCH_SECONDS: u64 = 11_644_473_600;
    (created / TICKS_PER_SECOND as u64).saturating_sub(UNIX_EPOCH_SECONDS)
}

#[cfg(windows)]
pub(crate) use windows_impl::query_exe_path;

#[cfg(windows)]
mod windows_impl {
    use std::ffi::c_void;

    use anyhow::ensure;
    use windows::{
        core::PWSTR,
        Win32::{
            Foundation::{CloseHandle, UNICODE_STRING},
            System::Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
    };

    use super::RawProcess;

    const SYSTEM_PROCESS_INFORMATION_CLASS: u32 = 5;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
    const INITIAL_BUFFER_BYTES: usize = 1024 * 1024;
    /// 两次查询之间可能又有新进程，多留一些位置。
    const SPARE_BUFFER_BYTES: usize = 64 * 1024;
    const MAX_PATH_CHARS: usize = 32_768;
    const IDLE_PID: u32 = 0;
    const SYSTEM_PID: u32 = 4;

    /// ntdll 的 SYSTEM_PROCESS_INFORMATION，只写到用得上的字段；`windows` 库里的版本没有公开 CPU 时间。
    #[repr(C)]
    struct ProcessInformation {
        next_entry_offset: u32,
        thread_count: u32,
        private_working_set: i64,
        hard_fault_count: u32,
        peak_thread_count: u32,
        cycle_time: u64,
        create_time: i64,
        user_time: i64,
        kernel_time: i64,
        image_name: UNICODE_STRING,
        base_priority: i32,
        pid: usize,
        parent_pid: usize,
        handle_count: u32,
        session_id: u32,
        unique_process_key: usize,
        peak_virtual_size: usize,
        virtual_size: usize,
        page_fault_count: u32,
        peak_working_set: usize,
        working_set: usize,
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn NtQuerySystemInformation(class: u32, buffer: *mut c_void, size: u32, needed: *mut u32) -> i32;
    }

    pub fn query_processes(buffer: &mut Vec<u64>) -> anyhow::Result<Vec<RawProcess>> {
        if buffer.is_empty() {
            buffer.resize(INITIAL_BUFFER_BYTES / size_of::<u64>(), 0);
        }
        loop {
            let size = std::mem::size_of_val(buffer.as_slice());
            let mut needed = 0;
            let status = unsafe {
                NtQuerySystemInformation(
                    SYSTEM_PROCESS_INFORMATION_CLASS,
                    buffer.as_mut_ptr().cast(),
                    size as u32,
                    &mut needed,
                )
            };
            if status == STATUS_INFO_LENGTH_MISMATCH {
                let bytes = (needed as usize).max(size) + SPARE_BUFFER_BYTES;
                buffer.resize(bytes.div_ceil(size_of::<u64>()), 0);
                continue;
            }
            ensure!(status >= 0, "NtQuerySystemInformation returned 0x{status:08X}");
            return Ok(read_entries(buffer));
        }
    }

    fn read_entries(buffer: &[u64]) -> Vec<RawProcess> {
        let mut processes = Vec::with_capacity(512);
        let mut offset = 0;
        loop {
            // SAFETY: 查询成功后，从开头起每个 next_entry_offset 都指向下一条完整的记录，
            // 记录按 8 字节对齐；名称也在同一块缓冲区里。
            let entry = unsafe { &*buffer.as_ptr().cast::<u8>().add(offset).cast::<ProcessInformation>() };
            let pid = entry.pid as u32;
            processes.push(RawProcess {
                pid,
                parent_pid: entry.parent_pid as u32,
                created: entry.create_time.max(0) as u64,
                // 空闲进程的“CPU 时间”其实是 CPU 闲着的时间。
                cpu_ticks: if pid == IDLE_PID { 0 } else { (entry.kernel_time + entry.user_time).max(0) as u64 },
                rss_bytes: entry.working_set as u64,
                name: read_name(pid, &entry.image_name),
            });
            if entry.next_entry_offset == 0 {
                return processes;
            }
            offset += entry.next_entry_offset as usize;
        }
    }

    fn read_name(pid: u32, name: &UNICODE_STRING) -> String {
        match pid {
            IDLE_PID => return "Idle".into(),
            SYSTEM_PID => return "System".into(),
            _ if name.Buffer.is_null() => return format!("<no name> Process {pid}"),
            _ => {}
        }
        // SAFETY: Length 是字节数，指向的内容由系统写入。
        let letters = unsafe { std::slice::from_raw_parts(name.Buffer.0, name.Length as usize / 2) };
        String::from_utf16_lossy(letters)
    }

    pub fn query_exe_path(pid: u32) -> Option<String> {
        if pid == IDLE_PID || pid == SYSTEM_PID {
            return None;
        }
        let mut path = vec![0_u16; MAX_PATH_CHARS];
        let mut length = path.len() as u32;
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let result = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length);
            let _ = CloseHandle(handle);
            result.ok()?;
        }
        Some(String::from_utf16_lossy(&path[..length as usize])).filter(|path| !path.is_empty())
    }
}
