use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::{
    api::AppState,
    hardware::drivers::{bundled_pawnio_setup, has_pawnio, install_pawnio, open_ryzen_master_sdk_page},
    probe::{bootstrap::is_amd_cpu, task::restart_probe},
    stability::launcher::is_elevated,
    support::{autostart, logging::log_error},
};

/// 错误内容会直接显示在界面上。
type Failure = (StatusCode, String);

#[derive(Debug, Serialize)]
pub struct SetupStatus {
    cpu_name: String,
    is_amd: bool,
    is_elevated: bool,
    has_pawnio: bool,
    can_install_pawnio: bool,
}

pub async fn status(State(state): State<AppState>) -> Json<SetupStatus> {
    let cpu_name = state.runtime_status.read().await.runtime.cpu_name.clone();
    let is_elevated = is_elevated();
    Json(SetupStatus {
        is_amd: is_amd_cpu(&cpu_name),
        cpu_name,
        is_elevated,
        has_pawnio: has_pawnio(),
        can_install_pawnio: is_elevated && bundled_pawnio_setup().is_some(),
    })
}

pub async fn install_driver() -> Result<StatusCode, Failure> {
    run_blocking(install_pawnio).await?;
    restart_probe();
    Ok(StatusCode::NO_CONTENT)
}

pub async fn open_sdk_page() -> Result<StatusCode, Failure> {
    run_blocking(open_ryzen_master_sdk_page).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn recheck() -> StatusCode {
    restart_probe();
    StatusCode::NO_CONTENT
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Autostart {
    /// 不是用安装包装的时候为空。
    enabled: Option<bool>,
}

pub async fn autostart_status() -> Result<Json<Autostart>, Failure> {
    Ok(Json(Autostart { enabled: run_blocking(autostart::is_enabled).await? }))
}

pub async fn update_autostart(Json(update): Json<Autostart>) -> Result<StatusCode, Failure> {
    let enabled = update.enabled.ok_or((StatusCode::BAD_REQUEST, String::new()))?;
    run_blocking(move || autostart::set_enabled(enabled)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn run_blocking<T: Send + 'static>(
    action: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Result<T, Failure> {
    tokio::task::spawn_blocking(action).await.map_err(anyhow::Error::from).and_then(|result| result).map_err(|error| {
        log_error("setup", &format!("{error:#}"));
        (StatusCode::INTERNAL_SERVER_ERROR, format!("{error:#}"))
    })
}