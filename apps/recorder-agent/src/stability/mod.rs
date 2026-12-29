//! 稳定性测试：用 Cinebench R23 跑多核，用 CoreCycler 逐个核心加压。
//!
//! 录制器以管理员权限运行，而测试工具是下载来的程序，所以下载和测试都放在
//! 普通权限的工作进程里（见 `launcher`），录制器只接收它报告的进度。

pub mod corecycler;
pub mod launcher;
pub mod manager;
pub mod storage;
pub mod tools;
pub mod worker;

use crate::support::language::{tr, Language};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const WORKER_ARGUMENT: &str = "--stability-worker";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    Cinebench,
    Corecycler,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TestPlan {
    /// 多核测试的时长；为空时不跑多核。
    pub multi_seconds: Option<u32>,
    pub core_seconds: u32,
    /// 为空时不跑单核。
    pub cores: Vec<u32>,
}

impl TestPlan {
    pub fn validate(&self) -> Result<(), &'static str> {
        const SECONDS: std::ops::RangeInclusive<u32> = 60..=3_600;
        let mut unique = self.cores.clone();
        unique.sort_unstable();
        unique.dedup();
        if self.multi_seconds.is_none() && self.cores.is_empty() {
            return Err(tr("Nothing was selected to test", "没有选择要测试的内容"));
        }
        if unique.len() != self.cores.len() {
            return Err(tr("The same core is listed twice", "核心重复"));
        }
        if !SECONDS.contains(&self.core_seconds) || self.multi_seconds.is_some_and(|value| !SECONDS.contains(&value)) {
            return Err(tr("Test length must be between 1 minute and 1 hour", "测试时长要在 1 分钟到 1 小时之间"));
        }
        Ok(())
    }
}

/// 交给工作进程的任务，通过标准输入传入；标准输入关闭表示停止。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "job", rename_all = "snake_case")]
pub enum WorkerJob {
    Test { plan: TestPlan, cinebench: Option<PathBuf>, corecycler: Option<PathBuf> },
    Download { tool: Tool },
}

/// 工作进程和录制器是两个程序，出错时要用同一种语言说明。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkerRequest {
    pub language: Language,
    pub job: WorkerJob,
}

/// 工作进程通过标准输出报告的进度，每行一条。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum WorkerEvent {
    MultiStarted,
    Score { value: f64 },
    CoreStarted { core: u32 },
    CorePassed { core: u32 },
    /// 算错、程序崩溃或系统报告了硬件错误。
    CoreError { core: u32, message: String },
    /// 核心没有跑满，不能算测过，也不一定是核心不稳定。
    CoreLowLoad { core: u32 },
    Downloading { percent: u8 },
    Downloaded { path: PathBuf },
    Failed { message: String },
    Finished,
}
