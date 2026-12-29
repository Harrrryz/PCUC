use std::{collections::BTreeMap, time::Duration};

use anyhow::{ensure, Context};
use serde::Deserialize;
use tokio::{process::Command, time::timeout};

use crate::{hardware::topology::CpuCore, probe::bootstrap::build_probe_args};

const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// 探针读到的偏移；`slot` 是 CCD 内的物理位置，屏蔽的核心会跳号。
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
pub struct CoreOffsetSlot {
    pub ccd: u32,
    pub slot: u32,
    pub offset: i32,
}

/// 读取 CPU 当前生效的逐核心偏移。需要在持续采样的探针启动前调用，避免同时访问 SMU。
pub async fn read_core_offsets(
    probe_command: &str,
    cores: &[CpuCore],
) -> anyhow::Result<BTreeMap<u32, i32>> {
    let output = Command::new(probe_command)
        .args(build_probe_args(probe_command, &["--read-core-offsets"]))
        .kill_on_drop(true)
        .output();
    let output = timeout(READ_TIMEOUT, output).await.context("timed out")??;
    ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr).trim());
    let slots = serde_json::from_slice::<Vec<CoreOffsetSlot>>(&output.stdout).context("unexpected probe output")?;
    assign_offsets_to_cores(&slots, cores)
}

/// 按 CCD 内的先后顺序对应到连续的核心编号；数量对不上时宁可不用，也不猜。
pub fn assign_offsets_to_cores(
    slots: &[CoreOffsetSlot],
    cores: &[CpuCore],
) -> anyhow::Result<BTreeMap<u32, i32>> {
    let mut slots = slots.to_vec();
    slots.sort_by_key(|slot| (slot.ccd, slot.slot));
    let mut cores = cores.iter().collect::<Vec<_>>();
    cores.sort_by_key(|core| (core.ccd_index, core.core_index));

    let is_matching = !slots.is_empty()
        && slots.len() == cores.len()
        && slots.iter().zip(&cores).all(|(slot, core)| core.ccd_index == Some(slot.ccd));
    ensure!(is_matching, "read {} offsets, which does not match {} cores", slots.len(), cores.len());
    Ok(slots
        .iter()
        .zip(cores)
        .map(|(slot, core)| (core.core_index, slot.offset))
        .collect())
}
