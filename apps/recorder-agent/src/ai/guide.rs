use crate::hardware::platform::{CpuVendor, Platform};

const INSTRUCTIONS: &str = include_str!("knowledge/instructions.md");
const COMMON: &str = include_str!("knowledge/common.md");
const AMD: &str = include_str!("knowledge/amd.md");
const INTEL: &str = include_str!("knowledge/intel.md");
const LAPTOP: &str = include_str!("knowledge/laptop.md");
const UNKNOWN_CPU: &str = "# 不认识的 CPU\n\n没有这类 CPU 的调校资料。只能帮用户看数据，不要给降压或超频的具体步骤。\n";

/// 给 AI 的说明和调校资料；只附上这台电脑用得到的部分，避免把别家的方法用错。
pub fn build_guide(platform: Platform, about: &str) -> String {
    let vendor = match platform.vendor {
        CpuVendor::Amd => AMD,
        CpuVendor::Intel => INTEL,
        CpuVendor::Other => UNKNOWN_CPU,
    };
    let mut parts = vec![INSTRUCTIONS, COMMON, vendor];
    if platform.is_laptop {
        parts.push(LAPTOP);
    }
    let mut guide = parts.join("\n");
    if !about.is_empty() {
        guide.push_str("\n# 用户自己填写的情况\n\n");
        guide.push_str(about);
    }
    guide
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_only_the_methods_for_this_computer() {
        let guide = |name: &str| build_guide(Platform::from_cpu_name(name), "风冷");
        let (amd, intel, other) = (guide("AMD Ryzen 5"), guide("Intel Core i5"), guide("Snapdragon"));
        assert!(amd.contains("# AMD Ryzen") && !amd.contains("# Intel Core") && !amd.contains("# 这是笔记本"));
        assert!(intel.contains("# Intel Core") && !intel.contains("# AMD Ryzen"));
        assert!(other.contains("# 不认识的 CPU") && !other.contains("# AMD Ryzen"));
        assert!([amd, intel, other].iter().all(|guide| guide.contains("# 通用的调校方法") && guide.ends_with("风冷")));

        let laptop = Platform { is_laptop: true, ..Platform::from_cpu_name("AMD Ryzen 7") };
        assert!(build_guide(laptop, "").contains("# 这是笔记本"));
    }

    /// 资料讲方法，不能写成某个型号的答案。
    #[test]
    fn does_not_name_specific_cpu_models() {
        for text in [INSTRUCTIONS, COMMON, AMD, INTEL, LAPTOP] {
            for model in ["9900X", "9950X", "7800X3D", "9800X3D", "14900K", "265K"] {
                assert!(!text.contains(model), "{model}");
            }
        }
    }
}