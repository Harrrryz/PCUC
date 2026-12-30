use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Intel 混合架构里的两种核心，频率和用途都不同，不能互相比较。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum CoreType {
    Performance,
    Efficient,
}

impl CoreType {
    pub fn id(self) -> &'static str {
        match self {
            Self::Performance => "performance",
            Self::Efficient => "efficient",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        [Self::Performance, Self::Efficient].into_iter().find(|core_type| core_type.id() == id)
    }

    /// CPUID 0x1A 的 EAX 高 8 位。
    pub fn from_cpuid(eax: u32) -> Option<Self> {
        match eax >> 24 {
            0x40 => Some(Self::Performance),
            0x20 => Some(Self::Efficient),
            _ => None,
        }
    }
}

/// 逻辑处理器的 CPUID 拓扑信息。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogicalProcessor {
    pub apic_id: u32,
    pub smt_shift: u32,
    pub l3_sharing_threads: Option<u32>,
    pub core_type: Option<CoreType>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CpuCore {
    /// 从 0 开始的连续编号，与 `cpu.core.N.*` 指标一致。
    pub core_index: u32,
    pub ccd_index: Option<u32>,
    /// 硬件核心编号；CCD 有屏蔽核心时会跳号，可用于和 BIOS 编号对照。
    pub apic_core_id: u32,
    /// 只有混合架构才有。
    #[serde(default)]
    pub core_type: Option<CoreType>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CpuTopology {
    pub cores: Vec<CpuCore>,
    pub smt_shift: u32,
}

pub fn build_topology(processors: &[LogicalProcessor]) -> CpuTopology {
    CpuTopology {
        cores: build_cores(processors),
        smt_shift: processors.first().map_or(0, |processor| processor.smt_shift),
    }
}

fn build_cores(processors: &[LogicalProcessor]) -> Vec<CpuCore> {
    let mut l3_domains = BTreeMap::<u32, (Option<u32>, Option<CoreType>)>::new();
    for processor in processors {
        let l3_domain = processor
            .l3_sharing_threads
            .map(|threads| processor.apic_id / threads.max(1).next_power_of_two());
        l3_domains.insert(processor.apic_id >> processor.smt_shift, (l3_domain, processor.core_type));
    }

    let mut known_domains = l3_domains.values().filter_map(|(domain, _)| *domain).collect::<Vec<_>>();
    known_domains.sort_unstable();
    known_domains.dedup();

    l3_domains
        .into_iter()
        .enumerate()
        .map(|(index, (apic_core_id, (l3_domain, core_type)))| CpuCore {
            core_index: index as u32,
            ccd_index: l3_domain
                .and_then(|domain| known_domains.iter().position(|known| *known == domain))
                .map(|position| position as u32),
            apic_core_id,
            core_type,
        })
        .collect()
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub fn detect_topology() -> CpuTopology {
    // 需要把线程依次固定到每个逻辑处理器，放在独立线程里执行以免影响调用方。
    std::thread::spawn(|| build_topology(&read_logical_processors()))
        .join()
        .unwrap_or_default()
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn detect_topology() -> CpuTopology {
    CpuTopology::default()
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[allow(unused_unsafe)]
fn read_logical_processors() -> Vec<LogicalProcessor> {
    use std::arch::x86_64::{__cpuid, __cpuid_count};
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadAffinityMask};

    const TOPOLOGY_LEAF: u32 = 0xB;
    const FEATURE_LEAF: u32 = 7;
    const HYBRID_FEATURE: u32 = 1 << 15;
    const CORE_TYPE_LEAF: u32 = 0x1A;
    const AMD_CACHE_LEAF: u32 = 0x8000_001D;
    const AMD_VENDOR_EBX: u32 = u32::from_le_bytes(*b"Auth");

    let vendor = unsafe { __cpuid(0) };
    let has_amd_cache_leaf =
        vendor.ebx == AMD_VENDOR_EBX && unsafe { __cpuid(0x8000_0000) }.eax >= AMD_CACHE_LEAF;
    let is_hybrid = vendor.eax >= CORE_TYPE_LEAF
        && unsafe { __cpuid_count(FEATURE_LEAF, 0) }.edx & HYBRID_FEATURE != 0;
    if vendor.eax < TOPOLOGY_LEAF {
        return vec![];
    }

    (0..usize::BITS)
        .filter_map(|index| {
            if unsafe { SetThreadAffinityMask(GetCurrentThread(), 1_usize << index) } == 0 {
                return None;
            }
            std::thread::yield_now();

            let topology = unsafe { __cpuid_count(TOPOLOGY_LEAF, 0) };
            Some(LogicalProcessor {
                apic_id: topology.edx,
                smt_shift: topology.eax & 0x1F,
                l3_sharing_threads: has_amd_cache_leaf.then(|| {
                    let l3 = unsafe { __cpuid_count(AMD_CACHE_LEAF, 3) };
                    ((l3.eax >> 14) & 0xFFF) + 1
                }),
                core_type: is_hybrid
                    .then(|| unsafe { __cpuid_count(CORE_TYPE_LEAF, 0) }.eax)
                    .and_then(CoreType::from_cpuid),
            })
        })
        .collect()
}
