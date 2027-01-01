mod ai;
mod live;
mod setup;
mod stability;
mod taskbar;

use std::path::PathBuf;

use axum::{
    extract::{Path, Query, Request, State},
    http::{
        header::{ACCEPT_LANGUAGE, CONTENT_TYPE, HOST, ORIGIN},
        HeaderValue,
        Method,
        StatusCode,
    },
    middleware::{self, Next},
    response::{Html, Response},
    routing::{delete, get, post, put},
    Json,
    Router,
};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc;
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    services::{ServeDir, ServeFile},
};

use crate::{
    app::runtime_status::{RecorderRuntimeStatus, SharedRecorderRuntimeStatus},
    db::{open_existing_database, open_existing_database_for_write},
    hardware::whea::HardwareError,
    session::{
        gpu_errors::{load_gpu_errors, GpuError},
        analysis::{load_recording_analysis, RecordingAnalysis},
        app_usage::{load_app_usage, AppUsageReport},
        band_software::{load_band_software, BandSoftware},
        export::load_session_export,
        models::{Device, ReviewTimeRange, SessionTimelineResponse},
        metric_series::MetricFilter,
        review::DEFAULT_MAX_POINTS,
        storage::{
            delete_session,
            list_sessions,
            load_app_lane_collection,
            load_process_samples,
            load_ranking_panel,
            load_review_overview,
            load_review_window,
            load_session_summary,
            load_session_timeline,
        },
        tuning::{compare_core_tuning, CoreTuningComparison, CoreTuningReport, TuningProfile},
        tuning_storage::{
            load_core_tuning_report,
            load_hardware_errors,
            load_tuning_profile,
            save_tuning_profile,
        },
    },
    stability::manager::StabilityManager,
    support::language::{set_language, Language},
};

#[derive(Clone)]
struct AppState {
    db_path: PathBuf,
    runtime_status: SharedRecorderRuntimeStatus,
    shutdown_tx: Option<mpsc::Sender<()>>,
    used_bytes: live::UsedBytesCache,
    stability: StabilityManager,
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok" }))
}

/// 正常结束录制，供没有共享控制台的停止脚本使用。
async fn shutdown(State(state): State<AppState>) -> StatusCode {
    match state.shutdown_tx {
        Some(shutdown_tx) => {
            let _ = shutdown_tx.try_send(());
            StatusCode::ACCEPTED
        }
        None => StatusCode::NOT_FOUND,
    }
}

async fn status(State(state): State<AppState>) -> Json<RecorderRuntimeStatus> {
    Json(state.runtime_status.read().await.clone())
}

async fn sessions(State(state): State<AppState>) -> Result<Json<Vec<pcuc_contracts::SessionSummary>>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let sessions = list_sessions(&conn).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(sessions))
}

async fn timeline(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<SessionTimelineResponse>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let timeline = load_session_timeline(&conn, &session_id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match timeline {
        Some(timeline) => {
            let process_samples = load_process_samples(&conn, &session_id, None, None)
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            Ok(Json(SessionTimelineResponse {
                process_samples,
                timeline,
            }))
        }
        None => Err(StatusCode::NOT_FOUND),
    }
}

async fn export_session_json(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<crate::session::models::SessionExport>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let exported = load_session_export(&conn, &session_id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match exported {
        Some(exported) => Ok(Json(exported)),
        None => Err(StatusCode::NOT_FOUND),
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
struct ReviewRangeQuery {
    start_at_utc: Option<String>,
    end_at_utc: Option<String>,
}

impl From<ReviewRangeQuery> for ReviewTimeRange {
    fn from(query: ReviewRangeQuery) -> Self {
        Self { start_at_utc: query.start_at_utc, end_at_utc: query.end_at_utc }
    }
}

async fn review_overview(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<crate::session::models::ReviewOverview>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let overview = load_review_overview(&conn, &session_id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match overview {
        Some(overview) => Ok(Json(overview)),
        None => Err(StatusCode::NOT_FOUND),
    }
}

#[derive(Debug, Clone, Deserialize)]
struct ReviewWindowQuery {
    start_at_utc: Option<String>,
    end_at_utc: Option<String>,
    /// 每条曲线最多返回的点数。
    max_points: Option<usize>,
    /// 逗号分隔的指标名称，支持 `cpu.core.*` 这样的前缀。
    metrics: Option<String>,
}

async fn review_window(
    Path(session_id): Path<String>,
    Query(query): Query<ReviewWindowQuery>,
    State(state): State<AppState>,
) -> Result<Json<crate::session::models::ReviewWindow>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let window = load_review_window(
        &conn,
        &session_id,
        &ReviewTimeRange {
            start_at_utc: query.start_at_utc,
            end_at_utc: query.end_at_utc,
        },
        &MetricFilter::parse(query.metrics.as_deref()),
        query.max_points.unwrap_or(DEFAULT_MAX_POINTS),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match window {
        Some(window) => Ok(Json(window)),
        None => Err(StatusCode::NOT_FOUND),
    }
}

async fn app_lanes(
    Path(session_id): Path<String>,
    Query(query): Query<ReviewRangeQuery>,
    State(state): State<AppState>,
) -> Result<Json<crate::session::models::AppLaneCollection>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let lanes = load_app_lane_collection(
        &conn,
        &session_id,
        &ReviewTimeRange {
            start_at_utc: query.start_at_utc,
            end_at_utc: query.end_at_utc,
        },
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match lanes {
        Some(lanes) => Ok(Json(lanes)),
        None => Err(StatusCode::NOT_FOUND),
    }
}

async fn rankings(
    Path(session_id): Path<String>,
    Query(query): Query<ReviewRangeQuery>,
    State(state): State<AppState>,
) -> Result<Json<crate::session::models::RankingPanel>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rankings = load_ranking_panel(
        &conn,
        &session_id,
        &ReviewTimeRange {
            start_at_utc: query.start_at_utc,
            end_at_utc: query.end_at_utc,
        },
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    match rankings {
        Some(rankings) => Ok(Json(rankings)),
        None => Err(StatusCode::NOT_FOUND),
    }
}

#[derive(Debug, Clone, Deserialize)]
struct AppUsageQuery {
    start_at_utc: Option<String>,
    end_at_utc: Option<String>,
    /// 不填表示 CPU。
    device: Option<Device>,
}

async fn app_usage(
    Path(session_id): Path<String>,
    Query(query): Query<AppUsageQuery>,
    State(state): State<AppState>,
) -> Result<Json<AppUsageReport>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let range = ReviewTimeRange { start_at_utc: query.start_at_utc, end_at_utc: query.end_at_utc };
    load_app_usage(&conn, &session_id, &range, query.device.unwrap_or(Device::Cpu))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

async fn analysis(
    Path(session_id): Path<String>,
    Query(query): Query<ReviewRangeQuery>,
    State(state): State<AppState>,
) -> Result<Json<RecordingAnalysis>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    load_recording_analysis(&conn, &session_id, &query.into())
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

#[derive(Debug, Clone, Deserialize)]
struct BandSoftwareQuery {
    core: u32,
    /// 频率段的序号，与 `band_seconds` 的下标一致。
    band: usize,
}

async fn band_software(
    Path(session_id): Path<String>,
    Query(query): Query<BandSoftwareQuery>,
    State(state): State<AppState>,
) -> Result<Json<BandSoftware>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    load_band_software(&conn, &session_id, query.core, query.band)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

async fn core_tuning(
    Path(session_id): Path<String>,
    Query(query): Query<ReviewRangeQuery>,
    State(state): State<AppState>,
) -> Result<Json<CoreTuningReport>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    load_core_tuning_report(
        &conn,
        &session_id,
        query.start_at_utc.as_deref(),
        query.end_at_utc.as_deref(),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .map(Json)
    .ok_or(StatusCode::NOT_FOUND)
}

#[derive(Debug, Clone, Deserialize)]
struct CoreTuningComparisonQuery {
    base: String,
    target: String,
}

async fn core_tuning_comparison(
    Query(query): Query<CoreTuningComparisonQuery>,
    State(state): State<AppState>,
) -> Result<Json<CoreTuningComparison>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let load = |session_id: &str| {
        load_core_tuning_report(&conn, session_id, None, None)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .ok_or(StatusCode::NOT_FOUND)
    };
    Ok(Json(compare_core_tuning(&load(&query.base)?, &load(&query.target)?)))
}

async fn hardware_errors(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<Vec<HardwareError>>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    require_session(&conn, &session_id)?;
    load_hardware_errors(&conn, &session_id)
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn gpu_errors(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<Vec<GpuError>>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    require_session(&conn, &session_id)?;
    load_gpu_errors(&conn, &session_id)
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn tuning_profile(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<TuningProfile>, StatusCode> {
    let conn = open_existing_database(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    require_session(&conn, &session_id)?;
    load_tuning_profile(&conn, &session_id)
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn update_tuning_profile(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
    Json(profile): Json<TuningProfile>,
) -> Result<Json<TuningProfile>, StatusCode> {
    profile.validate().map_err(|_| StatusCode::BAD_REQUEST)?;
    let conn = open_existing_database_for_write(&state.db_path)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    require_session(&conn, &session_id)?;
    save_tuning_profile(&conn, &session_id, &profile).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(profile))
}

async fn remove_session(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> Result<StatusCode, StatusCode> {
    let conn = open_existing_database_for_write(&state.db_path)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let session = load_session_summary(&conn, &session_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if session.ended_at_utc.is_none() {
        return Err(StatusCode::CONFLICT);
    }
    delete_session(&conn, &session_id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

fn require_session(conn: &rusqlite::Connection, session_id: &str) -> Result<(), StatusCode> {
    load_session_summary(conn, session_id)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(|_| ())
        .ok_or(StatusCode::NOT_FOUND)
}

/// 只有本机页面和桌面应用可以跨域访问，避免任意网页读取或修改录制数据。
fn is_local_origin(origin: &HeaderValue) -> bool {
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let Some((_, authority)) = origin.split_once("://") else {
        return false;
    };
    is_local_host(authority)
}

fn is_local_host(authority: &str) -> bool {
    let host = authority.split(':').next().unwrap_or_default();
    matches!(host, "localhost" | "127.0.0.1" | "tauri.localhost")
}

/// 拒绝其他网站发起的请求，以及用其他域名访问本机接口的 DNS 重绑定请求。
async fn require_local_host(request: Request, next: Next) -> Result<Response, StatusCode> {
    if request.headers().get(ORIGIN).is_some_and(|origin| !is_local_origin(origin)) {
        return Err(StatusCode::FORBIDDEN);
    }
    match request.headers().get(HOST).map(HeaderValue::to_str) {
        None => Ok(next.run(request).await),
        Some(Ok(host)) if is_local_host(host) => Ok(next.run(request).await),
        Some(_) => Err(StatusCode::FORBIDDEN),
    }
}

/// 之后返回的文字都用界面当前的语言。
async fn follow_language(request: Request, next: Next) -> Response {
    if let Some(Ok(value)) = request.headers().get(ACCEPT_LANGUAGE).map(HeaderValue::to_str) {
        set_language(Language::from_header(value));
    }
    next.run(request).await
}

pub fn build_router(db_path: PathBuf, runtime_status: SharedRecorderRuntimeStatus) -> Router {
    build_router_with_shutdown(db_path, runtime_status, None)
}

pub fn build_router_with_shutdown(
    db_path: PathBuf,
    runtime_status: SharedRecorderRuntimeStatus,
    shutdown_tx: Option<mpsc::Sender<()>>,
) -> Router {
    let router = Router::new()
        .route("/health", get(health))
        .route("/status", get(status))
        .route("/shutdown", post(shutdown))
        .route("/live", get(live::status))
        .route("/live/recording/start", post(live::start))
        .route("/live/recording/stop", post(live::stop))
        .route("/live/save-recent", post(live::save_recent))
        .route("/live/pause", post(live::pause))
        .route("/live/resume", post(live::resume))
        .route("/sessions", get(sessions))
        .route("/sessions/:session_id", delete(remove_session).get(session_page))
        .route(
            "/sessions/:session_id/tuning-profile",
            get(tuning_profile).put(update_tuning_profile),
        )
        .route("/sessions/:session_id/timeline", get(timeline))
        .route("/sessions/:session_id/export-session-json", get(export_session_json))
        .route("/sessions/:session_id/review-overview", get(review_overview))
        .route("/sessions/:session_id/review-window", get(review_window))
        .route("/sessions/:session_id/app-lanes", get(app_lanes))
        .route("/sessions/:session_id/rankings", get(rankings))
        .route("/sessions/:session_id/app-usage", get(app_usage))
        .route("/sessions/:session_id/analysis", get(analysis))
        .route("/sessions/:session_id/band-software", get(band_software))
        .route("/sessions/:session_id/core-tuning", get(core_tuning))
        .route("/sessions/:session_id/hardware-errors", get(hardware_errors))
        .route("/sessions/:session_id/gpu-errors", get(gpu_errors))
        .route("/core-tuning/compare", get(core_tuning_comparison))
        .route("/taskbar", get(taskbar::settings).put(taskbar::update_settings))
        .route("/ai/settings", get(ai::settings).put(ai::update_settings))
        .route("/ai/chat", post(ai::send))
        .route("/setup", get(setup::status))
        .route("/setup/driver", post(setup::install_driver))
        .route("/setup/sdk-page", post(setup::open_sdk_page))
        .route("/setup/recheck", post(setup::recheck))
        .route("/autostart", get(setup::autostart_status).put(setup::update_autostart))
        .route("/stability", get(stability::status))
        .route("/stability/start", post(stability::start))
        .route("/stability/stop", post(stability::stop))
        .route("/stability/tools", get(stability::tools))
        .route("/stability/tools/:tool", put(stability::set_tool))
        .route("/stability/tools/:tool/download", post(stability::download_tool))
        .layer(
            CorsLayer::new()
                .allow_origin(AllowOrigin::predicate(|origin, _| is_local_origin(origin)))
                .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
                .allow_headers([CONTENT_TYPE]),
        )
        .layer(middleware::from_fn(follow_language))
        .layer(middleware::from_fn(require_local_host))
        .with_state(AppState {
            stability: StabilityManager::new(db_path.clone()),
            db_path,
            runtime_status,
            shutdown_tx,
            used_bytes: live::UsedBytesCache::default(),
        });
    match bundled_web_directory() {
        Some(directory) => router.fallback_service(
            ServeDir::new(&directory).fallback(ServeFile::new(directory.join("index.html"))),
        ),
        None => router,
    }
}

/// 录制页面和删除录制用的是同一个地址，在浏览器里刷新时返回网页。
async fn session_page() -> Result<Html<Vec<u8>>, StatusCode> {
    bundled_web_directory()
        .and_then(|directory| std::fs::read(directory.join("index.html")).ok())
        .map(Html)
        .ok_or(StatusCode::NOT_FOUND)
}

/// 发布包自带网页界面，直接用浏览器打开接口地址即可使用。
fn bundled_web_directory() -> Option<PathBuf> {
    let directory = std::env::current_exe().ok()?.parent()?.join("web");
    directory.join("index.html").is_file().then_some(directory)
}
