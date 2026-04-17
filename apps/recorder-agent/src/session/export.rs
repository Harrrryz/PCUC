use std::path::Path;

use anyhow::{bail, Context};

use crate::{
    db::open_database,
    session::{
        models::SessionExport,
        storage::{load_session_summary, load_session_timeline},
    },
};

pub fn export_session_json(db_path: impl AsRef<Path>, session_id: &str) -> anyhow::Result<String> {
    let conn = open_database(db_path.as_ref()).context("failed to open recorder database")?;
    let session = load_session_summary(&conn, session_id)?
        .with_context(|| format!("session `{session_id}` not found"))?;
    let timeline = load_session_timeline(&conn, session_id)?
        .with_context(|| format!("session `{session_id}` not found"))?;

    if timeline.session_id != session.session_id {
        bail!("session `{session_id}` export mismatch");
    }

    let exported = SessionExport {
        session,
        events: timeline.events,
        metric_samples: timeline.metric_samples,
    };

    serde_json::to_string_pretty(&exported).context("failed to serialize session export")
}
