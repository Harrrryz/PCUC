use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::{
    api::AppState,
    db::{open_existing_database, open_existing_database_for_write},
    session::live::{
        finish_recording, load_live_status, save_live_range, set_paused, start_recording, LiveStatus,
    },
    support::logging::log_error,
};

/// 时间段内没有数据时 `session_id` 为空。
#[derive(Debug, Clone, Serialize)]
pub struct SavedRecording {
    session_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveRecentQuery {
    minutes: u32,
}

/// 保存录制可能需要几秒，放到阻塞线程里执行。
async fn with_live_database<T: Send + 'static>(
    state: AppState,
    action: impl FnOnce(&rusqlite::Connection) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, StatusCode> {
    if state.runtime_status.read().await.is_read_only() {
        return Err(StatusCode::CONFLICT);
    }
    tokio::task::spawn_blocking(move || action(&open_existing_database_for_write(&state.db_path)?))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|error| {
            log_error("live", &format!("{error:#}"));
            StatusCode::INTERNAL_SERVER_ERROR
        })
}

pub async fn status(State(state): State<AppState>) -> Result<Json<LiveStatus>, StatusCode> {
    let is_running = !state.runtime_status.read().await.is_read_only();
    open_existing_database(&state.db_path)
        .and_then(|conn| load_live_status(&conn, is_running))
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn start(State(state): State<AppState>) -> Result<StatusCode, StatusCode> {
    with_live_database(state, |conn| start_recording(conn, &Utc::now().to_rfc3339())).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn stop(State(state): State<AppState>) -> Result<Json<SavedRecording>, StatusCode> {
    let session_id = with_live_database(state, |conn| {
        finish_recording(conn, Some(&Utc::now().to_rfc3339()), "completed")
    })
    .await?;
    Ok(Json(SavedRecording { session_id }))
}

pub async fn save_recent(
    Query(query): Query<SaveRecentQuery>,
    State(state): State<AppState>,
) -> Result<Json<SavedRecording>, StatusCode> {
    let session_id = with_live_database(state, move |conn| {
        let now = Utc::now();
        let start = now - chrono::Duration::minutes(i64::from(query.minutes));
        save_live_range(conn, &start.to_rfc3339(), &now.to_rfc3339())
    })
    .await?;
    Ok(Json(SavedRecording { session_id }))
}

pub async fn pause(State(state): State<AppState>) -> Result<StatusCode, StatusCode> {
    with_live_database(state, |conn| set_paused(conn, true)).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn resume(State(state): State<AppState>) -> Result<StatusCode, StatusCode> {
    with_live_database(state, |conn| set_paused(conn, false)).await?;
    Ok(StatusCode::NO_CONTENT)
}
