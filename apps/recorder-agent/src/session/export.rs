use std::path::Path;

use anyhow::{bail, Context};
use rusqlite::Connection;

use crate::{
    db::open_database,
    session::{
        models::SessionExport,
        review::{
            build_analysis_bundle,
            build_app_lane_collection,
            build_ranking_panel,
            build_review_overview,
            build_review_window,
            ReviewTimeRange,
        },
        storage::{load_process_samples, load_session_summary, load_session_timeline},
        tuning_storage::{load_core_tuning_report, load_hardware_errors},
    },
};

pub fn load_session_export(
    conn: &Connection,
    session_id: &str,
) -> anyhow::Result<Option<SessionExport>> {
    let Some(session) = load_session_summary(conn, session_id)? else {
        return Ok(None);
    };
    let Some(timeline) = load_session_timeline(conn, session_id)? else {
        return Ok(None);
    };

    if timeline.session_id != session.session_id {
        bail!("session `{session_id}` export mismatch");
    }
    let process_samples = load_process_samples(conn, session_id, None, None)?;
    let hardware_errors = load_hardware_errors(conn, session_id)?;
    let Some(core_tuning) = load_core_tuning_report(conn, session_id, None, None)? else {
        return Ok(None);
    };
    let overview = build_review_overview(&session, &timeline);
    let window = build_review_window(&session, &timeline, &ReviewTimeRange::default());
    let app_lanes = build_app_lane_collection(
        &session,
        &timeline,
        &process_samples,
        &ReviewTimeRange::default(),
    );
    let rankings = build_ranking_panel(
        &session,
        &timeline,
        &process_samples,
        &ReviewTimeRange::default(),
    );
    let analysis_bundle = build_analysis_bundle(&session, &overview, &window, &app_lanes, &rankings);

    Ok(Some(SessionExport {
        session,
        events: timeline.events,
        telemetry: timeline.telemetry,
        process_samples,
        hardware_errors,
        core_tuning,
        analysis_bundle,
    }))
}

pub fn export_session_json(db_path: impl AsRef<Path>, session_id: &str) -> anyhow::Result<String> {
    let conn = open_database(db_path.as_ref()).context("failed to open recorder database")?;
    let exported = load_session_export(&conn, session_id)?
        .with_context(|| format!("session `{session_id}` not found"))?;

    serde_json::to_string_pretty(&exported).context("failed to serialize session export")
}
