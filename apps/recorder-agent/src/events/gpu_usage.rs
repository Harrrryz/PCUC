use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};

/// 一个进程的显卡占用，数据来源与任务管理器相同。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProcessGpuUsage {
    /// 每个硬件引擎的占用百分比，键为 PDH 实例名中的引擎部分。
    pub engines: BTreeMap<String, f64>,
    pub dedicated_memory_bytes: u64,
}

pub type GpuUsage = HashMap<u32, ProcessGpuUsage>;

/// 各引擎可以同时工作，与任务管理器一样取最忙的一个作为总占用。
pub fn busiest_engine(engines: &BTreeMap<String, f64>) -> Option<(&str, f64)> {
    engines
        .iter()
        .filter(|(_, percent)| **percent > 0.0)
        .max_by(|left, right| left.1.total_cmp(right.1))
        .map(|(engine, percent)| (engine_type(engine), percent.min(100.0)))
}

fn engine_type(engine: &str) -> &str {
    engine.split_once("engtype_").map_or(engine, |(_, engine_type)| engine_type)
}

/// 合并两个计数器的读数；实例名形如 `pid_1234_luid_0x0_0x1_phys_0_eng_3_engtype_3D`。
pub fn combine_counters(
    engine_utilization: impl IntoIterator<Item = (String, f64)>,
    dedicated_memory: impl IntoIterator<Item = (String, f64)>,
) -> GpuUsage {
    let mut usage = GpuUsage::new();
    for (instance, percent) in engine_utilization {
        if let Some((pid, engine)) = parse_instance(&instance).filter(|_| percent > 0.0) {
            *usage.entry(pid).or_default().engines.entry(engine.to_string()).or_default() += percent;
        }
    }
    for (instance, bytes) in dedicated_memory {
        if let Some((pid, _)) = parse_instance(&instance).filter(|_| bytes > 0.0) {
            usage.entry(pid).or_default().dedicated_memory_bytes += bytes as u64;
        }
    }
    usage
}

fn parse_instance(instance: &str) -> Option<(u32, &str)> {
    let (pid, rest) = instance.strip_prefix("pid_")?.split_once('_')?;
    Some((pid.parse().ok()?, rest))
}

/// 在独立线程中持续读取，避免拖慢进程采样。
pub struct GpuUsageMonitor {
    latest: Arc<Mutex<Option<GpuUsage>>>,
}

impl GpuUsageMonitor {
    pub fn start() -> Self {
        let latest = Arc::new(Mutex::new(None));
        #[cfg(windows)]
        windows_impl::spawn_reader(Arc::downgrade(&latest));
        Self { latest }
    }

    /// 最近一次读数；系统不支持或读取失败时为空。
    pub fn latest(&self) -> Option<GpuUsage> {
        self.latest.lock().ok()?.clone()
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::{
        sync::{Mutex, Weak},
        thread,
        time::Duration,
    };

    use anyhow::ensure;
    use windows::{
        core::{w, PCWSTR},
        Win32::System::Performance::{
            PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
            PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
            PDH_FMT_DOUBLE, PDH_MORE_DATA,
        },
    };

    use super::{combine_counters, GpuUsage};
    use crate::support::logging::log_warn;

    /// 每次要读几百个进程的计数器；占用是两次读取之间的平均值，间隔长一点不会漏掉。
    const READ_INTERVAL: Duration = Duration::from_secs(2);
    const RETRY_INTERVAL: Duration = Duration::from_secs(60);

    pub fn spawn_reader(latest: Weak<Mutex<Option<GpuUsage>>>) {
        thread::spawn(move || loop {
            let error = match GpuCounters::open() {
                Ok(counters) => loop {
                    thread::sleep(READ_INTERVAL);
                    let Some(latest) = latest.upgrade() else {
                        return;
                    };
                    match counters.read() {
                        Ok(usage) => *latest.lock().expect("gpu usage lock") = Some(usage),
                        Err(error) => {
                            *latest.lock().expect("gpu usage lock") = None;
                            break error;
                        }
                    }
                },
                Err(error) => error,
            };
            log_warn("gpu", &format!("per-app GPU usage not available, will retry: {error:#}"));
            thread::sleep(RETRY_INTERVAL);
        });
    }

    struct GpuCounters {
        query: isize,
        engine_utilization: isize,
        dedicated_memory: isize,
    }

    impl Drop for GpuCounters {
        fn drop(&mut self) {
            unsafe { PdhCloseQuery(self.query) };
        }
    }

    impl GpuCounters {
        fn open() -> anyhow::Result<Self> {
            let mut counters = Self { query: 0, engine_utilization: 0, dedicated_memory: 0 };
            unsafe {
                check("PdhOpenQuery", PdhOpenQueryW(PCWSTR::null(), 0, &mut counters.query))?;
                check(
                    "GPU Engine",
                    PdhAddEnglishCounterW(
                        counters.query,
                        w!(r"\GPU Engine(*)\Utilization Percentage"),
                        0,
                        &mut counters.engine_utilization,
                    ),
                )?;
                check(
                    "GPU Process Memory",
                    PdhAddEnglishCounterW(
                        counters.query,
                        w!(r"\GPU Process Memory(*)\Dedicated Usage"),
                        0,
                        &mut counters.dedicated_memory,
                    ),
                )?;
                // 占用率由相邻两次采集计算，这里先采集一次作为起点。
                check("PdhCollectQueryData", PdhCollectQueryData(counters.query))?;
            }
            Ok(counters)
        }

        fn read(&self) -> anyhow::Result<GpuUsage> {
            unsafe { check("PdhCollectQueryData", PdhCollectQueryData(self.query))? };
            Ok(combine_counters(
                read_instances(self.engine_utilization)?,
                read_instances(self.dedicated_memory)?,
            ))
        }
    }

    fn read_instances(counter: isize) -> anyhow::Result<Vec<(String, f64)>> {
        let item_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let mut buffer = Vec::<PDH_FMT_COUNTERVALUE_ITEM_W>::new();
        let mut byte_count = 0_u32;
        let mut item_count = 0_u32;
        // 进程随时可能增减，缓冲区不够时按新的大小重试。
        for _ in 0..4 {
            let items = (byte_count > 0).then_some(buffer.as_mut_ptr());
            let status = unsafe {
                PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut byte_count, &mut item_count, items)
            };
            if status != PDH_MORE_DATA {
                check("PdhGetFormattedCounterArray", status)?;
                if byte_count == 0 || items.is_none() {
                    return Ok(vec![]);
                }
                // SAFETY: 调用成功后，前 item_count 项和它们引用的名称都已写入 buffer。
                let items = unsafe { std::slice::from_raw_parts(buffer.as_ptr(), item_count as usize) };
                return Ok(items
                    .iter()
                    .filter(|item| {
                        matches!(item.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA)
                    })
                    .filter_map(|item| unsafe {
                        Some((item.szName.to_string().ok()?, item.FmtValue.Anonymous.doubleValue))
                    })
                    .collect());
            }
            buffer = Vec::with_capacity(byte_count as usize / item_size + 1);
        }
        anyhow::bail!("processes changed too quickly to read complete data")
    }

    fn check(operation: &str, status: u32) -> anyhow::Result<()> {
        ensure!(status == 0, "{operation} returned 0x{status:08X}");
        Ok(())
    }
}
