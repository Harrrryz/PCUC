//! 每半秒扫描一次进程，运行时间更短的程序扫不到。Windows 在进程退出时会报告它一共用了多少 CPU，
//! 用来补上扫描漏掉的部分。

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use crate::events::process_watcher::ProcessSnapshot;

/// 没扫描到的程序都很短命；活得更久却没有记录，说明是扫描出了问题，不能把一生的占用算到这一刻。
const MAX_UNSEEN_LIFETIME: Duration = Duration::from_secs(5);
/// 扫描到的部分有少量误差，差得很小时不用补。
const MIN_MISSED_SECONDS: f64 = 0.01;

#[derive(Debug, Clone, PartialEq)]
pub struct ExitedProcess {
    pub pid: u32,
    /// 和 `ProcessSnapshot` 一样，精确到秒。
    pub start_time: u64,
    pub process_name: String,
    pub exe_path: Option<String>,
    pub parent_pid: Option<u32>,
    pub lifetime: Duration,
    pub cpu_time: Duration,
}

/// 从启动时就在记录的进程，到目前为止已经算过多少秒 CPU。
#[derive(Default)]
pub struct CountedCpu(HashMap<(u32, u64), f64>);

impl CountedCpu {
    /// 每次扫描后调用；录制器启动前就在运行的进程不知道之前用了多少，不参与。
    pub fn observe(
        &mut self,
        current: &BTreeMap<u32, ProcessSnapshot>,
        previous: &BTreeMap<u32, ProcessSnapshot>,
        elapsed: Duration,
    ) {
        let contains = |snapshot: &BTreeMap<u32, ProcessSnapshot>, pid: &u32, start_time: u64| {
            snapshot.get(pid).is_some_and(|process| process.start_time == start_time)
        };
        self.0.retain(|(pid, start_time), _| {
            contains(current, pid, *start_time) || contains(previous, pid, *start_time)
        });
        for (pid, process) in current {
            let seconds = process.cpu_percent / 100.0 * elapsed.as_secs_f64();
            let key = (*pid, process.start_time);
            if let Some(counted) = self.0.get_mut(&key) {
                *counted += seconds;
            } else if !previous.is_empty() && !contains(previous, pid, process.start_time) {
                self.0.insert(key, seconds);
            }
        }
    }

    /// 把刚退出的程序没算到的 CPU 占用补进这次扫描。
    pub fn add_missed(
        &mut self,
        snapshot: &mut BTreeMap<u32, ProcessSnapshot>,
        exited: Vec<ExitedProcess>,
        elapsed: Duration,
    ) {
        for process in exited {
            let counted = match self.0.remove(&(process.pid, process.start_time)) {
                Some(counted) => counted,
                None if process.lifetime <= MAX_UNSEEN_LIFETIME => 0.0,
                None => continue,
            };
            let missed = process.cpu_time.as_secs_f64() - counted;
            if missed < MIN_MISSED_SECONDS || elapsed.is_zero() {
                continue;
            }
            let cpu_percent = missed / elapsed.as_secs_f64() * 100.0;
            match snapshot.get_mut(&process.pid) {
                Some(running) if running.start_time == process.start_time => running.cpu_percent += cpu_percent,
                // 编号已经被新程序用上了。
                Some(_) => {}
                None => {
                    snapshot.insert(
                        process.pid,
                        ProcessSnapshot {
                            process_name: process.process_name,
                            start_time: process.start_time,
                            exe_path: process.exe_path,
                            parent_pid: process.parent_pid,
                            has_window: Some(false),
                            cpu_percent,
                            rss_bytes: 0,
                        },
                    );
                }
            }
        }
    }
}

#[cfg(windows)]
pub use windows_impl::ProcessExitMonitor;

#[cfg(not(windows))]
pub struct ProcessExitMonitor;

#[cfg(not(windows))]
impl ProcessExitMonitor {
    pub fn start(_session_name: &str) -> anyhow::Result<Self> {
        anyhow::bail!("only supported on Windows")
    }

    pub fn drain(&self) -> Vec<ExitedProcess> {
        Vec::new()
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::{
        collections::HashMap,
        mem::size_of,
        sync::mpsc::{channel, Receiver, Sender},
        thread::JoinHandle,
        time::{Duration, Instant},
    };

    use anyhow::ensure;
    use windows::{
        core::{w, GUID, HSTRING, PCWSTR, PWSTR},
        Win32::{
            Foundation::ERROR_SUCCESS,
            Storage::FileSystem::QueryDosDeviceW,
            System::Diagnostics::Etw::{
                CloseTrace, ControlTraceW, EnableTraceEx2, OpenTraceW, ProcessTrace, StartTraceW, TdhGetProperty,
                TdhGetPropertySize, CONTROLTRACE_HANDLE, EVENT_CONTROL_CODE_ENABLE_PROVIDER, EVENT_RECORD,
                EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE,
                PROCESSTRACE_HANDLE, PROCESS_TRACE_MODE_EVENT_RECORD,
                PROCESS_TRACE_MODE_REAL_TIME, PROPERTY_DATA_DESCRIPTOR, TRACE_LEVEL_INFORMATION,
                WNODE_FLAG_TRACED_GUID,
            },
        },
    };

    use super::ExitedProcess;

    /// Microsoft-Windows-Kernel-Process
    const PROVIDER: GUID = GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716);
    const PROCESS_KEYWORD: u64 = 0x10;
    const START_EVENT: u16 = 1;
    const STOP_EVENT: u16 = 2;
    /// evntrace.h 里的 EVENT_TRACE_USE_MS_FLUSH_TIMER：刷新间隔按毫秒计算。
    const EVENT_TRACE_USE_MS_FLUSH_TIMER: u32 = 0x10;
    const FLUSH_INTERVAL_MS: u32 = 200;
    const MAX_NAME_CHARS: usize = 256;
    /// 1601 年到 1970 年的秒数。
    const UNIX_EPOCH_SECONDS: u64 = 11_644_473_600;
    const TICKS_PER_SECOND: u64 = 10_000_000;
    /// 启动事件丢了配对的退出事件时，避免一直增长。
    const MAX_PENDING_STARTS: usize = 10_000;

    struct Started {
        exe_path: Option<String>,
        parent_pid: Option<u32>,
    }

    struct Listener {
        exited: Sender<ExitedProcess>,
        started: HashMap<(u32, u64), Started>,
        cycles_per_second: f64,
        /// 例如 `\Device\HarddiskVolume3` 对应 `C:`。
        volumes: Vec<(String, String)>,
    }

    pub struct ProcessExitMonitor {
        session_name: HSTRING,
        exited: Receiver<ExitedProcess>,
        trace: PROCESSTRACE_HANDLE,
        thread: Option<JoinHandle<()>>,
        listener: *mut Listener,
    }

    // SAFETY: `listener` 只在监听线程里使用，这里保存指针只为了在它结束后释放。
    unsafe impl Send for ProcessExitMonitor {}

    impl ProcessExitMonitor {
        /// 需要管理员权限。
        pub fn start(session_name: &str) -> anyhow::Result<Self> {
            let session_name = HSTRING::from(session_name);
            // 上次没有正常退出时，同名的会话还在。
            stop_session(&session_name);

            let mut properties = SessionProperties::new();
            let mut session = CONTROLTRACE_HANDLE::default();
            let status = unsafe { StartTraceW(&mut session, &session_name, &mut properties.header) };
            ensure!(status == ERROR_SUCCESS, "StartTrace returned {}", status.0);
            Self::listen(session, session_name.clone()).inspect_err(|_| stop_session(&session_name))
        }

        fn listen(session: CONTROLTRACE_HANDLE, session_name: HSTRING) -> anyhow::Result<Self> {
            let status = unsafe {
                EnableTraceEx2(
                    session,
                    &PROVIDER,
                    EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
                    TRACE_LEVEL_INFORMATION as u8,
                    PROCESS_KEYWORD,
                    0,
                    0,
                    None,
                )
            };
            ensure!(status == ERROR_SUCCESS, "EnableTrace returned {}", status.0);

            let (sender, exited) = channel();
            let listener = Box::into_raw(Box::new(Listener {
                exited: sender,
                started: HashMap::new(),
                cycles_per_second: measure_cycles_per_second(),
                volumes: list_volumes(),
            }));
            let mut logfile = EVENT_TRACE_LOGFILEW {
                LoggerName: PWSTR(session_name.as_ptr().cast_mut()),
                Context: listener.cast(),
                ..Default::default()
            };
            logfile.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
            logfile.Anonymous2.EventRecordCallback = Some(on_event);
            let trace = unsafe { OpenTraceW(&mut logfile) };
            if trace.Value == u64::MAX {
                // SAFETY: 没有打开成功，不会再有回调用到它。
                drop(unsafe { Box::from_raw(listener) });
                anyhow::bail!("OpenTrace failed: {}", windows::core::Error::from_win32());
            }
            let thread = std::thread::spawn(move || {
                // 一直阻塞到会话停止。
                let _ = unsafe { ProcessTrace(&[trace], None, None) };
            });
            Ok(Self { session_name, exited, trace, thread: Some(thread), listener })
        }

        /// 上次调用之后退出的进程。
        pub fn drain(&self) -> Vec<ExitedProcess> {
            self.exited.try_iter().collect()
        }
    }

    impl Drop for ProcessExitMonitor {
        fn drop(&mut self) {
            stop_session(&self.session_name);
            let _ = unsafe { CloseTrace(self.trace) };
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            // SAFETY: 监听线程已经结束，不会再有回调用到它。
            drop(unsafe { Box::from_raw(self.listener) });
        }
    }

    /// 系统会把会话名称写到结构后面，要留出位置。
    #[repr(C)]
    struct SessionProperties {
        header: EVENT_TRACE_PROPERTIES,
        name: [u16; MAX_NAME_CHARS],
    }

    impl SessionProperties {
        fn new() -> Self {
            let mut header = EVENT_TRACE_PROPERTIES::default();
            header.Wnode.BufferSize = size_of::<Self>() as u32;
            header.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
            // 时间戳用系统时间；没有用到，只是必须选一种。
            header.Wnode.ClientContext = 2;
            header.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_USE_MS_FLUSH_TIMER;
            header.FlushTimer = FLUSH_INTERVAL_MS;
            header.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
            Self { header, name: [0; MAX_NAME_CHARS] }
        }
    }

    fn stop_session(session_name: &HSTRING) {
        let mut properties = SessionProperties::new();
        let _ = unsafe {
            ControlTraceW(
                CONTROLTRACE_HANDLE::default(),
                session_name,
                &mut properties.header,
                EVENT_TRACE_CONTROL_STOP,
            )
        };
    }

    unsafe extern "system" fn on_event(event: *mut EVENT_RECORD) {
        // SAFETY: 回调期间事件有效；`UserContext` 是 `listen` 里放进去的，只有这个线程在用。
        let (record, listener) = unsafe { (&*event, &mut *(*event).UserContext.cast::<Listener>()) };
        if record.EventHeader.ProviderId != PROVIDER {
            return;
        }
        let _ = match record.EventHeader.EventDescriptor.Id {
            START_EVENT => listener.on_start(record),
            STOP_EVENT => listener.on_stop(record),
            _ => None,
        };
    }

    impl Listener {
        fn on_start(&mut self, event: &EVENT_RECORD) -> Option<()> {
            let key = (read_u32(event, w!("ProcessID"))?, read_u64(event, w!("CreateTime"))?);
            let image = read_property(event, w!("ImageName"))?;
            let image = image.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
            let image = String::from_utf16_lossy(&image.take_while(|letter| *letter != 0).collect::<Vec<_>>());
            if self.started.len() >= MAX_PENDING_STARTS {
                self.started.clear();
            }
            let started = Started {
                exe_path: to_drive_path(&image, &self.volumes),
                parent_pid: read_u32(event, w!("ParentProcessID")),
            };
            self.started.insert(key, started);
            Some(())
        }

        fn on_stop(&mut self, event: &EVENT_RECORD) -> Option<()> {
            let pid = read_u32(event, w!("ProcessID"))?;
            let created = read_u64(event, w!("CreateTime"))?;
            let started = self.started.remove(&(pid, created));
            let ended = read_u64(event, w!("ExitTime"))?;
            let cycles = read_u64(event, w!("CPUCycleCount"))?;
            // 事件里的名称可能被截短，优先用启动时的完整路径。
            let short_name = read_property(event, w!("ImageName")).unwrap_or_default();
            let short_name = short_name.split(|letter| *letter == 0).next().unwrap_or_default();
            let exe_path = started.as_ref().and_then(|started| started.exe_path.clone());
            let process_name = exe_path
                .as_deref()
                .and_then(|path| path.rsplit('\\').next())
                .map_or_else(|| String::from_utf8_lossy(short_name).into_owned(), str::to_string);
            let _ = self.exited.send(ExitedProcess {
                pid,
                start_time: (created / TICKS_PER_SECOND).saturating_sub(UNIX_EPOCH_SECONDS),
                process_name,
                exe_path,
                parent_pid: started.and_then(|started| started.parent_pid),
                lifetime: Duration::from_nanos(ended.saturating_sub(created) * 100),
                cpu_time: Duration::from_secs_f64(cycles as f64 / self.cycles_per_second),
            });
            Some(())
        }
    }

    /// 不同版本的 Windows 事件格式不同，按名称读取。
    fn read_property(event: &EVENT_RECORD, name: PCWSTR) -> Option<Vec<u8>> {
        let descriptor =
            [PROPERTY_DATA_DESCRIPTOR { PropertyName: name.0 as u64, ArrayIndex: u32::MAX, ..Default::default() }];
        let mut size = 0;
        unsafe {
            if TdhGetPropertySize(event, None, &descriptor, &mut size) != ERROR_SUCCESS.0 {
                return None;
            }
            let mut value = vec![0; size as usize];
            (TdhGetProperty(event, None, &descriptor, &mut value) == ERROR_SUCCESS.0).then_some(value)
        }
    }

    fn read_u32(event: &EVENT_RECORD, name: PCWSTR) -> Option<u32> {
        Some(u32::from_le_bytes(read_property(event, name)?.try_into().ok()?))
    }

    fn read_u64(event: &EVENT_RECORD, name: PCWSTR) -> Option<u64> {
        Some(u64::from_le_bytes(read_property(event, name)?.try_into().ok()?))
    }

    /// Windows 用固定频率的时间戳计数器统计进程的周期数，和核心的实际频率无关。
    fn measure_cycles_per_second() -> f64 {
        let count = || unsafe { std::arch::x86_64::_rdtsc() };
        let (started_at, first) = (Instant::now(), count());
        std::thread::sleep(Duration::from_millis(100));
        let (elapsed, last) = (started_at.elapsed(), count());
        last.wrapping_sub(first) as f64 / elapsed.as_secs_f64()
    }

    fn list_volumes() -> Vec<(String, String)> {
        ('A'..='Z')
            .filter_map(|letter| {
                let drive = format!("{letter}:");
                let mut target = [0_u16; 1024];
                let length = unsafe { QueryDosDeviceW(&HSTRING::from(drive.as_str()), Some(&mut target)) };
                let device = target[..length as usize].split(|letter| *letter == 0).next()?;
                (!device.is_empty()).then(|| (String::from_utf16_lossy(device), drive))
            })
            .collect()
    }

    fn to_drive_path(image: &str, volumes: &[(String, String)]) -> Option<String> {
        volumes.iter().find_map(|(device, drive)| {
            let rest = image.strip_prefix(device.as_str())?;
            rest.starts_with('\\').then(|| format!("{drive}{rest}"))
        })
    }
}
