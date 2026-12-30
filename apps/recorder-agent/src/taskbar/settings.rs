use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::TaskbarItem;

/// 要显示的数字；为空表示不显示。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskbarSettings {
    pub items: Vec<TaskbarItem>,
}

impl Default for TaskbarSettings {
    fn default() -> Self {
        Self { items: vec![TaskbarItem::CpuTemperature] }
    }
}

pub fn load_settings(conn: &Connection) -> anyhow::Result<TaskbarSettings> {
    let items = conn
        .prepare_cached("SELECT items FROM taskbar_settings WHERE id = 1")?
        .query_row([], |row| row.get::<_, String>(0))
        .optional()?;
    Ok(match items {
        Some(items) => TaskbarSettings { items: serde_json::from_str(&items)? },
        None => TaskbarSettings::default(),
    })
}

/// 固定按同一顺序保存，并去掉重复的。
pub fn save_settings(conn: &Connection, settings: &TaskbarSettings) -> anyhow::Result<()> {
    let items = TaskbarItem::ALL.into_iter().filter(|item| settings.items.contains(item)).collect::<Vec<_>>();
    conn.execute(
        "INSERT INTO taskbar_settings(id, items) VALUES (1, ?1)
         ON CONFLICT(id) DO UPDATE SET items = excluded.items",
        [serde_json::to_string(&items)?],
    )?;
    Ok(())
}
