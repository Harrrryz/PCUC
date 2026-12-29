use std::{collections::BTreeMap, path::{Path, PathBuf}};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{
    session::{live::LIVE_SESSION_ID, tuning_storage::load_tuning_profile},
    stability::{TestPlan, Tool, WorkerEvent},
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CoreOutcome {
    Passed,
    Error,
    LowLoad,
    /// 测到这个核心时电脑死机或意外重启。
    Crashed,
}

impl CoreOutcome {
    fn id(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Error => "error",
            Self::LowLoad => "low_load",
            Self::Crashed => "crashed",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        [Self::Passed, Self::Error, Self::LowLoad, Self::Crashed].into_iter().find(|item| item.id() == id)
    }

    fn is_bad(self) -> bool {
        matches!(self, Self::Error | Self::Crashed)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CoreResult {
    pub core_index: u32,
    /// 测试时的 BIOS 偏移；之后改过偏移，这个结果就不再适用。
    pub bios_offset: Option<i32>,
    pub seconds: u32,
    pub outcome: CoreOutcome,
    pub message: Option<String>,
    pub tested_at_utc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Score {
    pub value: f64,
    pub tested_at_utc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LastTest {
    /// `running`、`completed`、`stopped`、`interrupted`、`failed` 或 `crashed`。
    pub status: String,
    pub message: Option<String>,
    /// 死机时正在测的核心；多核测试时死机则为空。
    pub crashed_core: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StabilityResults {
    pub last_test: Option<LastTest>,
    pub score: Option<Score>,
    pub cores: Vec<CoreResult>,
    /// 测试时保存的录制，用来在录制列表里标出来。
    pub session_ids: Vec<String>,
}

pub fn create_test(conn: &Connection, plan: &TestPlan, now_utc: &str) -> anyhow::Result<i64> {
    conn.execute(
        "INSERT INTO stability_tests(started_at_utc, core_seconds) VALUES (?1, ?2)",
        params![now_utc, plan.core_seconds],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn apply_event(conn: &Connection, test_id: i64, event: &WorkerEvent, now_utc: &str) -> anyhow::Result<()> {
    let finish_core = |core: u32, outcome: CoreOutcome, message: Option<&str>| {
        conn.execute(
            "UPDATE stability_core_results SET outcome = ?3, message = ?4 WHERE test_id = ?1 AND core_index = ?2",
            params![test_id, core, outcome.id(), message],
        )
    };
    match event {
        WorkerEvent::Score { value } => {
            conn.execute("UPDATE stability_tests SET score = ?2 WHERE id = ?1", params![test_id, value])?;
        }
        WorkerEvent::CoreStarted { core } => {
            let offset = load_tuning_profile(conn, LIVE_SESSION_ID)?.core_offsets.get(core).copied();
            // 随时可能死机，必须立即写到磁盘上，重启后才知道测到哪里。
            conn.pragma_update(None, "synchronous", "FULL")?;
            conn.execute(
                "INSERT OR REPLACE INTO stability_core_results(test_id, core_index, bios_offset, started_at_utc)
                 VALUES (?1, ?2, ?3, ?4)",
                params![test_id, core, offset, now_utc],
            )?;
        }
        WorkerEvent::CorePassed { core } => {
            finish_core(*core, CoreOutcome::Passed, None)?;
        }
        WorkerEvent::CoreError { core, message } => {
            finish_core(*core, CoreOutcome::Error, Some(message))?;
        }
        WorkerEvent::CoreLowLoad { core } => {
            finish_core(*core, CoreOutcome::LowLoad, None)?;
        }
        _ => {}
    }
    Ok(())
}

/// 没测完的核心不留结果，下次仍然算没测过。
pub fn finish_test(
    conn: &Connection,
    test_id: i64,
    status: &str,
    message: Option<&str>,
    session_id: Option<&str>,
) -> anyhow::Result<()> {
    conn.execute("DELETE FROM stability_core_results WHERE test_id = ?1 AND outcome IS NULL", [test_id])?;
    conn.execute(
        "UPDATE stability_tests SET status = ?2, message = ?3, session_id = ?4 WHERE id = ?1",
        params![test_id, status, message, session_id],
    )?;
    Ok(())
}

/// 上次没有正常结束的测试，以及它的开始时间。
pub fn load_unfinished_test(conn: &Connection) -> anyhow::Result<Option<(i64, String)>> {
    Ok(conn
        .query_row(
            "SELECT id, started_at_utc FROM stability_tests WHERE status = 'running' ORDER BY id DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?)
}

/// 死机时把正在测的核心记为死机；只是录制器退出时不算核心的问题。
pub fn recover_test(
    conn: &Connection,
    test_id: i64,
    has_crashed: bool,
    session_id: Option<&str>,
) -> anyhow::Result<()> {
    if has_crashed {
        conn.execute(
            "UPDATE stability_core_results SET outcome = ?2 WHERE test_id = ?1 AND outcome IS NULL",
            params![test_id, CoreOutcome::Crashed.id()],
        )?;
    }
    finish_test(conn, test_id, if has_crashed { "crashed" } else { "interrupted" }, None, session_id)
}

pub fn load_results(conn: &Connection) -> anyhow::Result<StabilityResults> {
    let last_test = conn
        .query_row(
            "SELECT status, message,
                    (SELECT core_index FROM stability_core_results WHERE test_id = id AND outcome = 'crashed')
             FROM stability_tests ORDER BY id DESC LIMIT 1",
            [],
            |row| Ok(LastTest { status: row.get(0)?, message: row.get(1)?, crashed_core: row.get(2)? }),
        )
        .optional()?;
    let score = conn
        .query_row(
            "SELECT score, started_at_utc FROM stability_tests WHERE score IS NOT NULL ORDER BY id DESC LIMIT 1",
            [],
            |row| Ok(Score { value: row.get(0)?, tested_at_utc: row.get(1)? }),
        )
        .optional()?;
    let session_ids = conn
        .prepare("SELECT session_id FROM stability_tests WHERE session_id IS NOT NULL")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;

    let mut cores = BTreeMap::<u32, CoreResult>::new();
    let mut statement = conn.prepare(
        "SELECT r.core_index, r.bios_offset, t.core_seconds, r.outcome, r.message, r.started_at_utc
         FROM stability_core_results AS r JOIN stability_tests AS t ON t.id = r.test_id
         WHERE r.outcome IS NOT NULL ORDER BY r.test_id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let Some(outcome) = CoreOutcome::from_id(&row.get::<_, String>(3)?) else {
            continue;
        };
        let result = CoreResult {
            core_index: row.get(0)?,
            bios_offset: row.get(1)?,
            seconds: row.get(2)?,
            outcome,
            message: row.get(4)?,
            tested_at_utc: row.get(5)?,
        };
        let is_replaced = cores.get(&result.core_index).map_or(true, |current| replaces(current, &result));
        if is_replaced {
            cores.insert(result.core_index, result);
        }
    }
    Ok(StabilityResults { last_test, score, cores: cores.into_values().collect(), session_ids })
}

/// 同一个偏移下，出过错就一直算出错，后来碰巧通过也不改；都通过时取测得最久的。
fn replaces(current: &CoreResult, newer: &CoreResult) -> bool {
    current.bios_offset != newer.bios_offset
        || newer.outcome.is_bad()
        || (!current.outcome.is_bad()
            && newer.outcome == CoreOutcome::Passed
            && (current.outcome != CoreOutcome::Passed || newer.seconds >= current.seconds))
}

pub fn load_tool_path(conn: &Connection, tool: Tool) -> anyhow::Result<Option<PathBuf>> {
    Ok(conn
        .query_row("SELECT path FROM test_tools WHERE tool = ?1", [tool.id()], |row| row.get::<_, String>(0))
        .optional()?
        .map(PathBuf::from))
}

pub fn save_tool_path(conn: &Connection, tool: Tool, path: &Path) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO test_tools(tool, path) VALUES (?1, ?2) ON CONFLICT(tool) DO UPDATE SET path = excluded.path",
        params![tool.id(), path.to_string_lossy()],
    )?;
    Ok(())
}
