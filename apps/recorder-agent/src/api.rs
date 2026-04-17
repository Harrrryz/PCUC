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
    db::open_database,
    storage::{list_sessions, load_session_timeline},
};

#[derive(Debug, Clone)]
struct AppState {
    db_path: PathBuf,
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok" }))
}

async fn sessions(State(state): State<AppState>) -> Result<Json<Vec<pcuc_contracts::SessionSummary>>, StatusCode> {
    let conn = open_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let sessions = list_sessions(&conn).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(sessions))
}

async fn timeline(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<crate::models::SessionTimeline>, StatusCode> {
    let conn = open_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let timeline = load_session_timeline(&conn, &session_id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match timeline {
        Some(timeline) => Ok(Json(timeline)),
        None => Err(StatusCode::NOT_FOUND),
    }
}

pub fn build_router(db_path: PathBuf) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/sessions", get(sessions))
        .route("/sessions/:session_id/timeline", get(timeline))
        .with_state(AppState { db_path })
}
