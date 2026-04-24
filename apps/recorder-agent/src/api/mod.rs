use std::path::PathBuf;

use axum::{
    extract::{Path, Query, State},
    http::{Method, StatusCode},
    routing::get,
    Json,
    Router,
};
use serde::Deserialize;
use serde_json::json;
use tower_http::cors::{Any, CorsLayer};

use crate::{
    app::runtime_status::{RecorderRuntimeStatus, SharedRecorderRuntimeStatus},
    db::open_existing_database,
    session::{
        export::load_session_export,
        models::{ReviewTimeRange, SessionTimelineResponse},
        storage::{
            list_sessions,
            load_app_lane_collection,
            load_process_samples,
            load_ranking_panel,
            load_review_overview,
            load_review_window,
            load_session_timeline,
        },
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

async fn review_window(
    Path(session_id): Path<String>,
    Query(query): Query<ReviewRangeQuery>,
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

pub fn build_router(db_path: PathBuf, runtime_status: SharedRecorderRuntimeStatus) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/status", get(status))
        .route("/sessions", get(sessions))
        .route("/sessions/:session_id/timeline", get(timeline))
        .route("/sessions/:session_id/export-session-json", get(export_session_json))
        .route("/sessions/:session_id/review-overview", get(review_overview))
        .route("/sessions/:session_id/review-window", get(review_window))
        .route("/sessions/:session_id/app-lanes", get(app_lanes))
        .route("/sessions/:session_id/rankings", get(rankings))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods([Method::GET, Method::OPTIONS]),
        )
        .with_state(AppState { db_path, runtime_status })
}
