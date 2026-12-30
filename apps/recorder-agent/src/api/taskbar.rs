use axum::{extract::State, http::StatusCode, Json};

use crate::{
    api::{live::with_live_database, AppState},
    db::open_existing_database,
    taskbar::settings::{load_settings, save_settings, TaskbarSettings},
};

pub async fn settings(State(state): State<AppState>) -> Result<Json<TaskbarSettings>, StatusCode> {
    open_existing_database(&state.db_path)
        .and_then(|conn| load_settings(&conn))
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// 录制器每次读到新数据时重新读取设置，一秒左右生效。
pub async fn update_settings(
    State(state): State<AppState>,
    Json(settings): Json<TaskbarSettings>,
) -> Result<StatusCode, StatusCode> {
    with_live_database(state, move |conn| save_settings(conn, &settings)).await?;
    Ok(StatusCode::NO_CONTENT)
}
