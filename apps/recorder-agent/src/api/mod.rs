use std::path::PathBuf;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::get,
    Json,
    Router,
};
use serde_json::json;

use crate::{
    app::runtime_status::{RecorderRuntimeStatus, SharedRecorderRuntimeStatus},
    db::open_database,
    session::{
        models::SessionTimeline,
        storage::{list_sessions, load_session_timeline},
    },
};

#[derive(Debug, Clone)]
struct AppState {
    db_path: PathBuf,
    runtime_status: SharedRecorderRuntimeStatus,
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok" }))
}

async fn status(State(state): State<AppState>) -> Json<RecorderRuntimeStatus> {
    Json(state.runtime_status.read().await.clone())
}

async fn sessions(State(state): State<AppState>) -> Result<Json<Vec<pcuc_contracts::SessionSummary>>, StatusCode> {
    let conn = open_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let sessions = list_sessions(&conn).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(sessions))
}

async fn timeline(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<SessionTimeline>, StatusCode> {
    let conn = open_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let timeline = load_session_timeline(&conn, &session_id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match timeline {
        Some(timeline) => Ok(Json(timeline)),
        None => Err(StatusCode::NOT_FOUND),
    }
}

pub fn build_router(db_path: PathBuf, runtime_status: SharedRecorderRuntimeStatus) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/status", get(status))
        .route("/sessions", get(sessions))
        .route("/sessions/:session_id/timeline", get(timeline))
        .with_state(AppState { db_path, runtime_status })
}
