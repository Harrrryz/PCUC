use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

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
        estimate_live_bytes, finish_recording, load_live_status, save_live_range, set_paused, start_recording, LiveStatus,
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
pub(super) async fn with_live_database<T: Send + 'static>(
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

/// 界面每 2 秒查询一次状态，而估算容量要数一遍全部采样，因此隔一段时间才重新计算。
#[derive(Debug, Clone, Default)]
pub struct UsedBytesCache(Arc<Mutex<Option<(Instant, i64)>>>);

const USED_BYTES_MAX_AGE: Duration = Duration::from_secs(60);

impl UsedBytesCache {
    fn get(&self, conn: &rusqlite::Connection) -> anyhow::Result<i64> {
        let mut cached = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((_, bytes)) = cached.filter(|(at, _)| at.elapsed() < USED_BYTES_MAX_AGE) {
            return Ok(bytes);
        }
        let bytes = estimate_live_bytes(conn)?;
        *cached = Some((Instant::now(), bytes));
        Ok(bytes)
    }
}

pub async fn status(State(state): State<AppState>) -> Result<Json<LiveStatus>, StatusCode> {
    let is_running = !state.runtime_status.read().await.is_read_only();
    open_existing_database(&state.db_path)
        .and_then(|conn| load_live_status(&conn, is_running, state.used_bytes.get(&conn)?))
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
