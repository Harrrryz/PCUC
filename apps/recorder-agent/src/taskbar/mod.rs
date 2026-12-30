//! 任务栏右下角的数字。录制器一直在后台运行，手里就有最新读数，由它显示不需要另开程序。

pub mod icon;
pub mod settings;
#[cfg(windows)]
mod window;

use pcuc_contracts::MetricSample;
use serde::{Deserialize, Serialize};

use crate::session::{readings::CPU_POWER_KEYS, review::{CPU_TEMPERATURE_KEYS, GPU_TEMPERATURE_KEY}};
#[cfg(windows)]
pub use window::Taskbar;

const GPU_POWER_KEY: &str = "gpu.package.power";
const TEMPERATURE_LIMIT_KEY: &str = "cpu.temp.limit";
/// 离温度上限这么近时变红。
const HOT_MARGIN_C: f64 = 5.0;
const NO_READING: &str = "–";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarItem {
    CpuTemperature,
    CpuPower,
    GpuTemperature,
    GpuPower,
}

impl TaskbarItem {
    pub const ALL: [Self; 4] = [Self::CpuTemperature, Self::CpuPower, Self::GpuTemperature, Self::GpuPower];

    fn read(self, samples: &[MetricSample]) -> Option<f64> {
        match self {
            Self::CpuTemperature => read(samples, &CPU_TEMPERATURE_KEYS),
            Self::CpuPower => read(samples, &CPU_POWER_KEYS),
            Self::GpuTemperature => read(samples, &[GPU_TEMPERATURE_KEY]),
            Self::GpuPower => read(samples, &[GPU_POWER_KEY]),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Cpu,
    Gpu,
    Hot,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskbarNumber {
    pub item: TaskbarItem,
    pub text: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskbarView {
    pub numbers: Vec<TaskbarNumber>,
    /// 鼠标停在数字上时显示。
    pub tooltip: String,
}

impl TaskbarView {
    /// 探针停了的时候传入空的读数，显示成横线，不留着旧数字。
    pub fn new(items: &[TaskbarItem], samples: &[MetricSample]) -> Self {
        let is_hot = TaskbarItem::CpuTemperature
            .read(samples)
            .zip(read(samples, &[TEMPERATURE_LIMIT_KEY]))
            .is_some_and(|(temperature, limit)| temperature >= limit - HOT_MARGIN_C);
        let numbers = items
            .iter()
            .map(|&item| TaskbarNumber {
                item,
                text: format_number(item.read(samples)),
                tone: match item {
                    TaskbarItem::CpuTemperature if is_hot => Tone::Hot,
                    TaskbarItem::CpuTemperature | TaskbarItem::CpuPower => Tone::Cpu,
                    TaskbarItem::GpuTemperature | TaskbarItem::GpuPower => Tone::Gpu,
                },
            })
            .collect();
        let device = |name: &str, temperature: TaskbarItem, power: TaskbarItem| {
            let (temperature, power) = (temperature.read(samples), power.read(samples));
            (temperature.is_some() || power.is_some())
                .then(|| format!("{name} {} °C · {} W", format_number(temperature), format_number(power)))
        };
        let lines = [
            device("CPU", TaskbarItem::CpuTemperature, TaskbarItem::CpuPower),
            device("GPU", TaskbarItem::GpuTemperature, TaskbarItem::GpuPower),
        ];
        let tooltip = lines.into_iter().flatten().collect::<Vec<_>>().join("\n");
        Self { numbers, tooltip: if tooltip.is_empty() { "PCUC".into() } else { tooltip } }
    }
}

fn format_number(value: Option<f64>) -> String {
    value.map_or_else(|| NO_READING.to_string(), |value| format!("{value:.0}"))
}

fn read(samples: &[MetricSample], keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| {
        samples.iter().find(|sample| sample.key == *key && sample.quality_flag == "valid").map(|sample| sample.value)
    })
}

#[cfg(not(windows))]
pub struct Taskbar;

#[cfg(not(windows))]
impl Taskbar {
    pub fn start(_api_port: u16) -> anyhow::Result<Self> {
        anyhow::bail!("only supported on Windows")
    }

    pub fn show(&mut self, _view: TaskbarView) {}
}
