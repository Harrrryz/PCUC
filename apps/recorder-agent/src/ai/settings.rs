use reqwest::Url;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::support::language::tr;
use crate::support::secret::{protect, unprotect};

const DEFAULT_BASE_URL: &str = "https://api.deepseek.com";
const DEFAULT_MODEL: &str = "deepseek-v4-pro";
const CHAT_PATH: &str = "/chat/completions";
const MAX_ABOUT_CHARS: usize = 2_000;

/// 返回给界面的设置，不包含 key 本身。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AiSettings {
    pub base_url: String,
    pub model: String,
    /// 用户自己填写的情况，例如散热器型号和偏好。
    pub about: String,
    pub has_key: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AiSettingsUpdate {
    pub base_url: String,
    pub model: String,
    pub about: String,
    /// 为空表示不修改。
    #[serde(default)]
    pub api_key: Option<String>,
}

/// 调用接口需要的内容；不能输出到日志或界面。
pub struct Connector {
    pub chat_url: Url,
    pub model: String,
    pub about: String,
    pub api_key: Option<String>,
}

struct Row {
    base_url: String,
    model: String,
    about: String,
    api_key: Option<Vec<u8>>,
}

fn load_row(conn: &Connection) -> anyhow::Result<Row> {
    Ok(conn
        .query_row("SELECT base_url, model, about, api_key FROM ai_settings WHERE id = 1", [], |row| {
            Ok(Row { base_url: row.get(0)?, model: row.get(1)?, about: row.get(2)?, api_key: row.get(3)? })
        })
        .optional()?
        .unwrap_or_else(|| Row {
            base_url: DEFAULT_BASE_URL.to_string(),
            model: DEFAULT_MODEL.to_string(),
            about: String::new(),
            api_key: None,
        }))
}

pub fn load_settings(conn: &Connection) -> anyhow::Result<AiSettings> {
    let row = load_row(conn)?;
    Ok(AiSettings { base_url: row.base_url, model: row.model, about: row.about, has_key: row.api_key.is_some() })
}

/// 内层错误直接显示给用户。
pub fn save_settings(conn: &Connection, update: AiSettingsUpdate) -> anyhow::Result<Result<(), &'static str>> {
    let base_url = update.base_url.trim().trim_end_matches('/').trim_end_matches(CHAT_PATH).to_string();
    let model = update.model.trim().to_string();
    let about = update.about.trim().to_string();
    let Some(url) = parse_url(&base_url) else {
        return Ok(Err(tr("That address isn't valid. It must start with https://", "地址不对，要以 https:// 开头")));
    };
    if model.is_empty() {
        return Ok(Err(tr("Enter a model name", "请填写模型名")));
    }
    if about.chars().count() > MAX_ABOUT_CHARS {
        return Ok(Err(tr("“My PC” is too long. Keep it under 2000 characters.", "“我的情况”太长了，请控制在 2000 字以内")));
    }

    let current = load_row(conn)?;
    let new_key = update.api_key.map(|key| key.trim().to_string()).filter(|key| !key.is_empty());
    if new_key.as_ref().is_some_and(|key| key.chars().any(|letter| !letter.is_ascii_graphic())) {
        return Ok(Err(tr("The key contains spaces or invalid characters. Please copy it again.", "key 里有空格或中文，请重新复制")));
    }
    // 已保存的 key 只发给原来的地址，避免被发到别处。
    let is_same_server = parse_url(&current.base_url).is_some_and(|current| current.origin() == url.origin());
    let api_key = match new_key {
        Some(key) => Some(protect(&key)?),
        None if is_same_server => current.api_key,
        None if current.api_key.is_some() && !is_local(&url) => return Ok(Err(tr("The address changed. Please enter the key again.", "换了地址，请重新填写 key"))),
        None => None,
    };
    conn.execute(
        "INSERT INTO ai_settings(id, base_url, model, about, api_key) VALUES (1, ?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET
           base_url = excluded.base_url, model = excluded.model, about = excluded.about, api_key = excluded.api_key",
        params![base_url, model, about, api_key],
    )?;
    Ok(Ok(()))
}

pub fn load_connector(conn: &Connection) -> anyhow::Result<Result<Connector, &'static str>> {
    let row = load_row(conn)?;
    let Some(chat_url) = parse_url(&format!("{}{CHAT_PATH}", row.base_url)) else {
        return Ok(Err(tr("The AI address isn't valid. Check it in settings.", "AI 的地址不对，请到设置里检查")));
    };
    if row.api_key.is_none() && !is_local(&chat_url) {
        return Ok(Err(tr("No API key yet. Add one in settings.", "还没有填写 API key，请到设置里填写")));
    }
    let api_key = match row.api_key.map(|key| unprotect(&key)).transpose() {
        Ok(api_key) => api_key,
        Err(_) => return Ok(Err(tr("The saved key can't be read any more. Enter it again in settings.", "保存的 key 解不开了，请到设置里重新填写"))),
    };
    Ok(Ok(Connector { chat_url, model: row.model, about: row.about, api_key }))
}

/// 本机运行的模型可以不加密，其他地址必须用 https，否则 key 会被看到。
fn parse_url(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    let is_allowed = url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && (url.scheme() == "https" || (url.scheme() == "http" && is_local(&url)));
    is_allowed.then_some(url)
}

fn is_local(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
}
