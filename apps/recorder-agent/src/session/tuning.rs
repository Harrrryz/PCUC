use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    hardware::{topology::CpuCore, whea::HardwareError},
    session::models::PersistedTelemetrySample,
};

/// 主板测得的 Vcore，是所有核心共用的供电电压。
pub const BOARD_VCORE_KEY: &str = "raw.voltage.vcore";
const LOADED_THRESHOLD_PERCENT: f64 = 80.0;
const MIN_LOADED_SAMPLES_FOR_COMPARISON: usize = 5;
const MIN_PEER_CORES: usize = 3;
const LOW_CLOCK_RATIO: f64 = 0.97;
const MAX_CORE_INDEX: u32 = 1023;
const MAX_ABSOLUTE_OFFSET: i32 = 1000;

/// 用户手动填写的 BIOS 设置，核心编号与 `cpu.core.N.*` 一致（从 0 开始）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct TuningProfile {
    pub note: String,
    pub core_offsets: BTreeMap<u32, i32>,
}

impl TuningProfile {
    pub fn validate(&self) -> Result<(), String> {
        for (core_index, offset) in &self.core_offsets {
            if *core_index > MAX_CORE_INDEX || offset.abs() > MAX_ABSOLUTE_OFFSET {
                return Err(format!("invalid core offset: core {core_index} = {offset}"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CoreTuningEntry {
    pub core_index: u32,
    pub ccd_index: Option<u32>,
    pub apic_core_id: Option<u32>,
    pub bios_offset: Option<i32>,
    pub sample_count: usize,
    /// 核心活跃占比达到阈值的样本数；`loaded_*` 只统计这些样本。
    pub loaded_sample_count: usize,
    pub loaded_effective_clock_mhz: Option<f64>,
    /// 逐核心 VID；硬件读数不可信时为空。
    pub loaded_vid_volts: Option<f64>,
    /// 该核心满载期间的主板 Vcore。供电由所有核心共用，单核心测试时才有对比意义。
    pub loaded_board_vcore_volts: Option<f64>,
    pub loaded_power_watts: Option<f64>,
    pub max_effective_clock_mhz: Option<f64>,
    pub max_temperature_c: Option<f64>,
    pub hardware_error_count: usize,
    /// 满载有效频率明显低于同一 CCD 的中位数；样本不足时为空。
    pub clock_below_peers: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CoreTuningReport {
    pub session_id: String,
    pub loaded_threshold_percent: f64,
    pub profile: TuningProfile,
    pub cores: Vec<CoreTuningEntry>,
    /// 无法对应到具体核心的硬件错误，例如内存或 PCIe 错误。
    pub unassigned_hardware_error_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CoreTuningDelta {
    pub core_index: u32,
    pub base: Option<CoreTuningEntry>,
    pub target: Option<CoreTuningEntry>,
    pub bios_offset: Option<i32>,
    pub loaded_effective_clock_mhz: Option<f64>,
    pub loaded_vid_volts: Option<f64>,
    pub loaded_board_vcore_volts: Option<f64>,
    pub loaded_power_watts: Option<f64>,
    pub max_effective_clock_mhz: Option<f64>,
    pub max_temperature_c: Option<f64>,
    pub hardware_error_count: Option<i64>,
}

/// 各差值均为 `target - base`，任意一侧缺数据时为空。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CoreTuningComparison {
    pub base_session_id: String,
    pub target_session_id: String,
    pub cores: Vec<CoreTuningDelta>,
}

#[derive(Default)]
struct CoreSample {
    c0_residency: Option<f64>,
    thread_load: Option<f64>,
    effective_clock: Option<f64>,
    vid: Option<f64>,
    power: Option<f64>,
    temperature: Option<f64>,
}

impl CoreSample {
    fn is_loaded(&self) -> bool {
        self.c0_residency
            .or(self.thread_load)
            .is_some_and(|load| load >= LOADED_THRESHOLD_PERCENT)
    }
}

pub fn build_core_tuning_report(
    session_id: &str,
    telemetry: &[PersistedTelemetrySample],
    cores: &[CpuCore],
    errors: &[HardwareError],
    profile: TuningProfile,
) -> CoreTuningReport {
    let samples = group_core_samples(telemetry);
    let board_vcore = telemetry
        .iter()
        .filter(|sample| sample.key == BOARD_VCORE_KEY && sample.quality_flag == "valid")
        .map(|sample| (sample.timestamp_utc.as_str(), sample.value))
        .collect::<BTreeMap<_, _>>();
    let mut entries = cores
        .iter()
        .map(|core| {
            let entry = CoreTuningEntry {
                core_index: core.core_index,
                ccd_index: core.ccd_index,
                apic_core_id: Some(core.apic_core_id),
                ..CoreTuningEntry::default()
            };
            (core.core_index, entry)
        })
        .collect::<BTreeMap<_, _>>();
    for core_index in samples.keys().chain(profile.core_offsets.keys()) {
        entries.entry(*core_index).or_insert_with(|| CoreTuningEntry {
            core_index: *core_index,
            ..CoreTuningEntry::default()
        });
    }

    for (core_index, entry) in &mut entries {
        entry.bios_offset = profile.core_offsets.get(core_index).copied();
        entry.hardware_error_count = errors
            .iter()
            .filter(|error| error.core_index == Some(*core_index))
            .count();

        let Some(core_samples) = samples.get(core_index) else {
            continue;
        };
        let loaded = core_samples
            .values()
            .filter(|sample| sample.is_loaded())
            .collect::<Vec<_>>();
        entry.sample_count = core_samples.len();
        entry.loaded_sample_count = loaded.len();
        entry.loaded_effective_clock_mhz = average(loaded.iter().filter_map(|s| s.effective_clock));
        entry.loaded_vid_volts = average(loaded.iter().filter_map(|s| s.vid));
        entry.loaded_board_vcore_volts = average(
            core_samples
                .iter()
                .filter(|(_, sample)| sample.is_loaded())
                .filter_map(|(timestamp_utc, _)| board_vcore.get(timestamp_utc).copied()),
        );
        entry.loaded_power_watts = average(loaded.iter().filter_map(|s| s.power));
        entry.max_effective_clock_mhz = maximum(core_samples.values().filter_map(|s| s.effective_clock));
        entry.max_temperature_c = maximum(core_samples.values().filter_map(|s| s.temperature));
    }

    let mut cores = entries.into_values().collect::<Vec<_>>();
    mark_low_clocks(&mut cores);

    CoreTuningReport {
        session_id: session_id.to_string(),
        loaded_threshold_percent: LOADED_THRESHOLD_PERCENT,
        profile,
        cores,
        unassigned_hardware_error_count: errors
            .iter()
            .filter(|error| error.core_index.is_none())
            .count(),
    }
}

pub fn compare_core_tuning(base: &CoreTuningReport, target: &CoreTuningReport) -> CoreTuningComparison {
    let mut pairs = BTreeMap::<u32, (Option<&CoreTuningEntry>, Option<&CoreTuningEntry>)>::new();
    for core in &base.cores {
        pairs.entry(core.core_index).or_default().0 = Some(core);
    }
    for core in &target.cores {
        pairs.entry(core.core_index).or_default().1 = Some(core);
    }

    CoreTuningComparison {
        base_session_id: base.session_id.clone(),
        target_session_id: target.session_id.clone(),
        cores: pairs
            .into_iter()
            .map(|(core_index, (base, target))| {
                let delta = |read: fn(&CoreTuningEntry) -> Option<f64>| {
                    Some(target.and_then(read)? - base.and_then(read)?)
                };
                CoreTuningDelta {
                    core_index,
                    bios_offset: target
                        .and_then(|core| core.bios_offset)
                        .zip(base.and_then(|core| core.bios_offset))
                        .map(|(target, base)| target - base),
                    loaded_effective_clock_mhz: delta(|core| core.loaded_effective_clock_mhz),
                    loaded_vid_volts: delta(|core| core.loaded_vid_volts),
                    loaded_board_vcore_volts: delta(|core| core.loaded_board_vcore_volts),
                    loaded_power_watts: delta(|core| core.loaded_power_watts),
                    max_effective_clock_mhz: delta(|core| core.max_effective_clock_mhz),
                    max_temperature_c: delta(|core| core.max_temperature_c),
                    hardware_error_count: target.zip(base).map(|(target, base)| {
                        target.hardware_error_count as i64 - base.hardware_error_count as i64
                    }),
                    base: base.cloned(),
                    target: target.cloned(),
                }
            })
            .collect(),
    }
}

fn group_core_samples(
    telemetry: &[PersistedTelemetrySample],
) -> BTreeMap<u32, BTreeMap<&str, CoreSample>> {
    let mut grouped = BTreeMap::<u32, BTreeMap<&str, CoreSample>>::new();
    for sample in telemetry.iter().filter(|sample| sample.quality_flag == "valid") {
        let Some((core_index, metric)) = parse_core_key(&sample.key) else {
            continue;
        };
        let core = grouped
            .entry(core_index)
            .or_default()
            .entry(sample.timestamp_utc.as_str())
            .or_default();
        match metric {
            "c0_residency" => core.c0_residency = Some(sample.value),
            "effective_clock" => core.effective_clock = Some(sample.value),
            "vid" => core.vid = Some(sample.value),
            "power" => core.power = Some(sample.value),
            "temp" => core.temperature = Some(sample.value),
            _ if metric.starts_with("thread.") => {
                core.thread_load = Some(core.thread_load.unwrap_or(0.0).max(sample.value));
            }
            _ => {}
        }
    }
    grouped
}

/// 解析 `cpu.core.3.effective_clock` 为 `(3, "effective_clock")`。
pub fn parse_core_key(key: &str) -> Option<(u32, &str)> {
    let (core_index, metric) = key.strip_prefix("cpu.core.")?.split_once('.')?;
    Some((core_index.parse().ok()?, metric))
}

fn mark_low_clocks(cores: &mut [CoreTuningEntry]) {
    let mut clocks_by_ccd = BTreeMap::<Option<u32>, Vec<f64>>::new();
    for core in cores.iter() {
        if let Some(clock) = comparable_clock(core) {
            clocks_by_ccd.entry(core.ccd_index).or_default().push(clock);
        }
    }

    for core in cores {
        let Some(clock) = comparable_clock(core) else {
            continue;
        };
        let peers = clocks_by_ccd.get_mut(&core.ccd_index).expect("ccd group exists");
        if peers.len() >= MIN_PEER_CORES {
            peers.sort_by(f64::total_cmp);
            core.clock_below_peers = Some(clock < peers[peers.len() / 2] * LOW_CLOCK_RATIO);
        }
    }
}

fn comparable_clock(core: &CoreTuningEntry) -> Option<f64> {
    core.loaded_effective_clock_mhz
        .filter(|_| core.loaded_sample_count >= MIN_LOADED_SAMPLES_FOR_COMPARISON)
}

fn average(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, count) = values.fold((0.0, 0usize), |(sum, count), value| (sum + value, count + 1));
    (count > 0).then(|| sum / count as f64)
}

fn maximum(values: impl Iterator<Item = f64>) -> Option<f64> {
    values.reduce(f64::max)
}
