use std::{collections::BTreeMap, path::PathBuf};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;

use crate::support::language::tr;
use crate::{
    api::AppState,
    stability::{
        manager::{StabilityError, StabilityManager, StabilityStatus},
        TestPlan, Tool,
    },
    support::logging::log_error,
};

/// 错误内容会直接显示在界面上。
type Failure = (StatusCode, String);

impl From<StabilityError> for Failure {
    fn from(error: StabilityError) -> Self {
        match error {
            StabilityError::Rejected(message) => (StatusCode::CONFLICT, message),
            StabilityError::Internal(error) => {
                log_error("api", &format!("stability test action failed: {error:#}"));
                (StatusCode::INTERNAL_SERVER_ERROR, String::new())
            }
        }
    }
}

/// 查找文件和读写数据库都放到阻塞线程，避免卡住采集。
async fn run_blocking<T: Send + 'static>(
    state: AppState,
    action: impl FnOnce(&StabilityManager) -> Result<T, StabilityError> + Send + 'static,
) -> Result<T, Failure> {
    tokio::task::spawn_blocking(move || action(&state.stability))
        .await
        .map_err(|error| Failure::from(StabilityError::from(error)))?
        .map_err(Failure::from)
}

pub async fn status(State(state): State<AppState>) -> Result<Json<StabilityStatus>, Failure> {
    run_blocking(state, |manager| Ok(manager.status()?)).await.map(Json)
}

pub async fn tools(State(state): State<AppState>) -> Result<Json<BTreeMap<&'static str, Option<PathBuf>>>, Failure> {
    run_blocking(state, |manager| Ok(manager.tools()?)).await.map(Json)
}

pub async fn start(State(state): State<AppState>, Json(plan): Json<TestPlan>) -> Result<StatusCode, Failure> {
    require_recorder(&state).await?;
    run_blocking(state, |manager| manager.start_test(plan)).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn stop(State(state): State<AppState>) -> StatusCode {
    state.stability.stop();
    StatusCode::NO_CONTENT
}

#[derive(Debug, Deserialize)]
pub struct ToolLocation {
    path: PathBuf,
}

pub async fn set_tool(
    Path(tool): Path<Tool>,
    State(state): State<AppState>,
    Json(location): Json<ToolLocation>,
) -> Result<StatusCode, Failure> {
    run_blocking(state, move |manager| manager.set_tool(tool, &location.path)).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn download_tool(Path(tool): Path<Tool>, State(state): State<AppState>) -> Result<StatusCode, Failure> {
    require_recorder(&state).await?;
    run_blocking(state, move |manager| manager.start_download(tool)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// 只看不录时没有采集，测试了也没有数据。
async fn require_recorder(state: &AppState) -> Result<(), Failure> {
    if state.runtime_status.read().await.is_read_only() {
        return Err((StatusCode::CONFLICT, tr("Tests can't run in view-only mode", "现在是只看不录模式，不能测试").to_string()));
    }
    Ok(())
}
