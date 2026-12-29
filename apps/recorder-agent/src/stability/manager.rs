use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

use chrono::Utc;
use rusqlite::Connection;
use serde::Serialize;

use crate::support::language::tr;
use crate::{
    db::{open_existing_database, open_existing_database_for_write},
    session::{
        live::{finish_recording, load_live_state, start_recording, LIVE_SESSION_ID},
        tuning_storage::load_cpu_cores,
    },
    stability::{
        corecycler::DELAY_BETWEEN_CORES_SECONDS,
        launcher::{start_worker, Worker},
        storage::{apply_event, create_test, finish_test, load_results, load_tool_path, save_tool_path, StabilityResults},
        tools::{find_tool, resolve_tool},
        TestPlan, Tool, WorkerEvent, WorkerJob,
    },
    support::logging::{log_error, log_info},
};

/// `Rejected` 的内容直接显示给用户。
#[derive(Debug)]
pub enum StabilityError {
    Rejected(String),
    Internal(anyhow::Error),
}

impl<E: Into<anyhow::Error>> From<E> for StabilityError {
    fn from(error: E) -> Self {
        Self::Internal(error.into())
    }
}

fn reject<T>(message: impl Into<String>) -> Result<T, StabilityError> {
    Err(StabilityError::Rejected(message.into()))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActiveStatus {
    Test {
        /// 多核测试时为空。
        core: Option<u32>,
        remaining_seconds: u32,
    },
    Download { tool: Tool, percent: u8 },
}

#[derive(Debug, Clone, Serialize)]
pub struct StabilityStatus {
    pub active: Option<ActiveStatus>,
    pub download_error: Option<String>,
    #[serde(flatten)]
    pub results: StabilityResults,
}

enum Job {
    Test { plan: TestPlan, core: Option<u32>, done_cores: usize, phase_started_at: Instant },
    Download { tool: Tool, percent: u8 },
}

struct Active {
    job: Job,
    /// 关闭后工作进程就会停止；为空表示已经要求停止。
    input: Option<Box<dyn Write + Send>>,
}

#[derive(Default)]
struct State {
    active: Option<Active>,
    download_error: Option<String>,
}

/// 同一时间只运行一项测试或下载。
#[derive(Clone)]
pub struct StabilityManager {
    db_path: PathBuf,
    state: Arc<Mutex<State>>,
}

impl StabilityManager {
    pub fn new(db_path: PathBuf) -> Self {
        Self { db_path, state: Arc::default() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn status(&self) -> anyhow::Result<StabilityStatus> {
        let results = load_results(&open_existing_database(&self.db_path)?)?;
        let state = self.state();
        Ok(StabilityStatus {
            active: state.active.as_ref().map(|active| active.job.status()),
            download_error: state.download_error.clone(),
            results,
        })
    }

    /// 每种工具的位置，没有找到时为空。
    pub fn tools(&self) -> anyhow::Result<BTreeMap<&'static str, Option<PathBuf>>> {
        let conn = open_existing_database(&self.db_path)?;
        Tool::ALL.into_iter().map(|tool| Ok((tool.id(), locate(&conn, tool)?))).collect()
    }

    pub fn set_tool(&self, tool: Tool, path: &Path) -> Result<(), StabilityError> {
        let Some(found) = resolve_tool(tool, path) else {
            return reject(match tool {
                Tool::Cinebench => tr("Cinebench R23 isn't here (other versions such as 2024 won't work)", "这里没有 Cinebench R23（2024 等其他版本不能用）"),
                Tool::Corecycler => tr("CoreCycler isn't here", "这里没有 CoreCycler"),
            });
        };
        save_tool_path(&open_existing_database_for_write(&self.db_path)?, tool, &found)?;
        Ok(())
    }

    pub fn start_test(&self, plan: TestPlan) -> Result<(), StabilityError> {
        if let Err(message) = plan.validate() {
            return reject(message);
        }
        let mut state = self.state();
        if state.active.is_some() {
            return reject(tr("A test or download is running. Please wait for it to finish.", "正在测试或下载，请等它结束"));
        }
        let conn = open_existing_database_for_write(&self.db_path)?;
        let live = load_live_state(&conn)?;
        if live.is_paused {
            return reject(tr("Logging is paused. Resume logging first.", "现在暂停了记录，请先继续记录"));
        }
        let known_cores = load_cpu_cores(&conn, LIVE_SESSION_ID)?;
        if plan.cores.iter().any(|core| !known_cores.iter().any(|known| known.core_index == *core)) {
            return reject(tr("There is no such core", "没有这个核心"));
        }
        let cinebench = locate(&conn, Tool::Cinebench)?;
        let corecycler = locate(&conn, Tool::Corecycler)?;
        if plan.multi_seconds.is_some() && cinebench.is_none() {
            return reject(tr("Cinebench R23 not found. Download it in settings.", "没有找到 Cinebench R23，请到设置里下载"));
        }
        if !plan.cores.is_empty() && corecycler.is_none() {
            return reject(tr("CoreCycler not found. Download it in settings.", "没有找到 CoreCycler，请到设置里下载"));
        }

        let now_utc = Utc::now().to_rfc3339();
        let worker = match start_worker(&WorkerJob::Test { plan: plan.clone(), cinebench, corecycler }) {
            Ok(worker) => worker,
            Err(error) => return reject(format!("{error:#}")),
        };
        let test_id = create_test(&conn, &plan, &now_utc)?;
        // 已经在录制时沿用那一条，结束后也不替用户停止。
        let own_recording = live.recording_since_utc.is_none().then_some(now_utc);
        if let Some(started_at_utc) = &own_recording {
            start_recording(&conn, started_at_utc)?;
        }
        log_info("stability", &format!("stability test {test_id} started"));

        let Worker { input, output } = worker;
        state.active = Some(Active {
            job: Job::Test { plan, core: None, done_cores: 0, phase_started_at: Instant::now() },
            input: Some(input),
        });
        let manager = self.clone();
        std::thread::spawn(move || {
            let ending = manager.follow(output, |event| {
                apply_event(&conn, test_id, event, &Utc::now().to_rfc3339())
            });
            if let Err(error) = manager.end_test(&conn, test_id, own_recording.as_deref(), &ending) {
                log_error("stability", &format!("saving the test result failed: {error:#}"));
            }
            manager.state().active = None;
        });
        Ok(())
    }

    fn end_test(
        &self,
        conn: &Connection,
        test_id: i64,
        own_recording: Option<&str>,
        ending: &Ending,
    ) -> anyhow::Result<()> {
        // 用户可能中途自己停止并重新开始了录制，那一条不归测试管。
        let is_own = own_recording.is_some() && load_live_state(conn)?.recording_since_utc.as_deref() == own_recording;
        let session_id = if is_own {
            finish_recording(conn, Some(&Utc::now().to_rfc3339()), "completed")?
        } else {
            None
        };
        let (status, message) = match ending {
            Ending::Finished => ("completed", None),
            Ending::Stopped => ("stopped", None),
            Ending::Failed(message) => ("failed", Some(message.as_str())),
        };
        finish_test(conn, test_id, status, message, session_id.as_deref())?;
        log_info("stability", &format!("stability test {test_id} ended: {status}"));
        Ok(())
    }

    pub fn start_download(&self, tool: Tool) -> Result<(), StabilityError> {
        let mut state = self.state();
        if state.active.is_some() {
            return reject(tr("A test or download is running. Please wait for it to finish.", "正在测试或下载，请等它结束"));
        }
        let Worker { input, output } = match start_worker(&WorkerJob::Download { tool }) {
            Ok(worker) => worker,
            Err(error) => return reject(format!("{error:#}")),
        };
        state.download_error = None;
        state.active = Some(Active { job: Job::Download { tool, percent: 0 }, input: Some(input) });
        let manager = self.clone();
        std::thread::spawn(move || {
            let ending = manager.follow(output, |event| {
                if let WorkerEvent::Downloaded { path } = event {
                    save_tool_path(&open_existing_database_for_write(&manager.db_path)?, tool, path)?;
                }
                Ok(())
            });
            let mut state = manager.state();
            if let Ending::Failed(message) = ending {
                state.download_error = Some(message);
            }
            state.active = None;
        });
        Ok(())
    }

    pub fn stop(&self) {
        if let Some(active) = &mut self.state().active {
            active.input = None;
        }
    }

    /// 读到工作进程退出为止。
    fn follow(
        &self,
        output: Box<dyn std::io::Read + Send>,
        mut handle: impl FnMut(&WorkerEvent) -> anyhow::Result<()>,
    ) -> Ending {
        let mut ending = Ending::Failed(tr("The test process exited unexpectedly", "测试进程意外退出").to_string());
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            let Ok(event) = serde_json::from_str::<WorkerEvent>(&line) else {
                continue;
            };
            if let Err(error) = handle(&event) {
                log_error("stability", &format!("handling progress failed: {error:#}"));
            }
            match event {
                WorkerEvent::Finished => ending = Ending::Finished,
                WorkerEvent::Failed { message } => ending = Ending::Failed(message),
                event => {
                    if let Some(active) = &mut self.state().active {
                        active.job.advance(&event);
                    }
                }
            }
        }
        let was_stopped = self.state().active.as_ref().is_some_and(|active| active.input.is_none());
        if was_stopped && !matches!(ending, Ending::Finished) {
            Ending::Stopped
        } else {
            ending
        }
    }
}

enum Ending {
    Finished,
    Stopped,
    Failed(String),
}

impl Job {
    fn advance(&mut self, event: &WorkerEvent) {
        match (self, event) {
            (Self::Test { phase_started_at, .. }, WorkerEvent::MultiStarted) => *phase_started_at = Instant::now(),
            (Self::Test { plan, core, done_cores, phase_started_at }, WorkerEvent::CoreStarted { core: started }) => {
                *done_cores = plan.cores.iter().position(|planned| planned == started).unwrap_or(*done_cores);
                *core = Some(*started);
                *phase_started_at = Instant::now();
            }
            (Self::Download { percent, .. }, WorkerEvent::Downloading { percent: current }) => *percent = *current,
            _ => {}
        }
    }

    fn status(&self) -> ActiveStatus {
        match self {
            Self::Test { plan, core, done_cores, phase_started_at } => ActiveStatus::Test {
                core: *core,
                remaining_seconds: remaining_seconds(
                    plan,
                    core.map(|_| *done_cores),
                    phase_started_at.elapsed().as_secs() as u32,
                ),
            },
            Self::Download { tool, percent } => ActiveStatus::Download { tool: *tool, percent: *percent },
        }
    }
}

/// `done_cores` 为空表示还在跑多核。
fn remaining_seconds(plan: &TestPlan, done_cores: Option<usize>, elapsed_seconds: u32) -> u32 {
    let core_count = plan.cores.len() as u32;
    let per_core = plan.core_seconds + DELAY_BETWEEN_CORES_SECONDS;
    match done_cores {
        None => plan.multi_seconds.unwrap_or(0).saturating_sub(elapsed_seconds) + core_count * per_core,
        Some(done) => {
            plan.core_seconds.saturating_sub(elapsed_seconds) + core_count.saturating_sub(done as u32 + 1) * per_core
        }
    }
}

fn locate(conn: &Connection, tool: Tool) -> anyhow::Result<Option<PathBuf>> {
    Ok(find_tool(tool, load_tool_path(conn, tool)?.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_remaining_time() {
        let plan = TestPlan { multi_seconds: Some(300), core_seconds: 120, cores: vec![6, 7, 8] };
        assert_eq!(remaining_seconds(&plan, None, 100), 200 + 3 * 125);
        assert_eq!(remaining_seconds(&plan, None, 400), 3 * 125);
        assert_eq!(remaining_seconds(&plan, Some(1), 20), 100 + 125);
        assert_eq!(remaining_seconds(&plan, Some(2), 130), 0);
    }
}
