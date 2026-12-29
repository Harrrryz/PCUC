use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CpuVendor {
    Amd,
    Intel,
    Other,
}

/// 决定适用哪些调校方法的几项特征；不按具体型号区分。
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Platform {
    pub vendor: CpuVendor,
    /// AMD 带 3D 缓存的型号。
    pub has_stacked_cache: bool,
    pub is_laptop: bool,
}

impl Platform {
    pub fn detect(cpu_name: &str) -> Self {
        Self { is_laptop: is_laptop(), ..Self::from_cpu_name(cpu_name) }
    }

    pub fn from_cpu_name(cpu_name: &str) -> Self {
        let name = cpu_name.to_ascii_lowercase();
        let vendor = if name.contains("amd") || name.contains("ryzen") {
            CpuVendor::Amd
        } else if name.contains("intel") {
            CpuVendor::Intel
        } else {
            CpuVendor::Other
        };
        Self { vendor, has_stacked_cache: vendor == CpuVendor::Amd && name.contains("x3d"), is_laptop: false }
    }
}

#[cfg(windows)]
fn is_laptop() -> bool {
    use windows::Win32::System::Power::{
        PlatformRoleMobile, PlatformRoleSlate, PowerDeterminePlatformRoleEx, POWER_PLATFORM_ROLE_V2,
    };
    // SAFETY: 只读取系统信息。
    let role = unsafe { PowerDeterminePlatformRoleEx(POWER_PLATFORM_ROLE_V2) };
    role == PlatformRoleMobile || role == PlatformRoleSlate
}

#[cfg(not(windows))]
fn is_laptop() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_cpus_without_a_model_list() {
        let classify = |name: &str| {
            let platform = Platform::from_cpu_name(name);
            (platform.vendor, platform.has_stacked_cache)
        };
        assert_eq!(classify("AMD Ryzen 9 9900X 12-Core Processor"), (CpuVendor::Amd, false));
        assert_eq!(classify("AMD Ryzen 7 7800X3D 8-Core Processor"), (CpuVendor::Amd, true));
        assert_eq!(classify("13th Gen Intel(R) Core(TM) i7-13700K"), (CpuVendor::Intel, false));
        assert_eq!(classify("Intel(R) Core(TM) Ultra 7 265K"), (CpuVendor::Intel, false));
        assert_eq!(classify("Snapdragon X Elite"), (CpuVendor::Other, false));
    }
}
