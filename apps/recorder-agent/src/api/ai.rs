use axum::{
    body::Body,
    extract::State,
    http::{header::CONTENT_TYPE, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::{
    ai::{
        chat::chat,
        data::ToolContext,
        settings::{load_connector, load_settings, save_settings, AiSettings, AiSettingsUpdate},
    },
    api::AppState,
    db::{open_existing_database, open_existing_database_for_write},
    hardware::platform::Platform,
    support::logging::log_error,
};

/// 错误内容会直接显示在界面上。
type Failure = (StatusCode, String);

fn internal(error: anyhow::Error) -> Failure {
    log_error("ai", &format!("{error:#}"));
    (StatusCode::INTERNAL_SERVER_ERROR, String::new())
}

fn reject(message: &str) -> Failure {
    (StatusCode::CONFLICT, message.to_string())
}

pub async fn settings(State(state): State<AppState>) -> Result<Json<AiSettings>, Failure> {
    open_existing_database(&state.db_path).and_then(|conn| load_settings(&conn)).map(Json).map_err(internal)
}

pub async fn update_settings(
    State(state): State<AppState>,
    Json(update): Json<AiSettingsUpdate>,
) -> Result<StatusCode, Failure> {
    open_existing_database_for_write(&state.db_path)
        .and_then(|conn| save_settings(&conn, update))
        .map_err(internal)?
        .map_err(reject)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct ChatRequest {
    /// 之前的全部消息，最后一条是用户的问题。
    messages: Vec<Value>,
}

/// 每行一条 JSON，边生成边返回。
pub async fn send(State(state): State<AppState>, Json(request): Json<ChatRequest>) -> Result<Response, Failure> {
    let is_question = request.messages.last().is_some_and(|message| message["role"] == "user");
    // 系统说明只由程序提供。
    let has_foreign_role = request
        .messages
        .iter()
        .any(|message| !matches!(message["role"].as_str(), Some("user" | "assistant" | "tool")));
    if !is_question || has_foreign_role {
        return Err((StatusCode::BAD_REQUEST, String::new()));
    }
    let connector = open_existing_database(&state.db_path)
        .and_then(|conn| load_connector(&conn))
        .map_err(internal)?
        .map_err(reject)?;
    let status = state.runtime_status.read().await.clone();
    let context = ToolContext {
        is_read_only: status.is_read_only(),
        platform: Platform::detect(&status.runtime.cpu_name),
        cpu_name: status.runtime.cpu_name,
        db_path: state.db_path,
        stability: state.stability,
    };

    let (events_tx, events_rx) = mpsc::channel(64);
    tokio::spawn(chat(connector, context, request.messages, events_tx));
    let lines = futures_util::stream::unfold(events_rx, |mut events_rx| async move {
        let event = events_rx.recv().await?;
        let line = serde_json::to_string(&event).map(|line| line + "\n");
        Some((line, events_rx))
    });
    Ok(([(CONTENT_TYPE, "application/x-ndjson")], Body::from_stream(lines)).into_response())
}
