use std::{collections::BTreeMap, time::Duration};

use anyhow::Context;
use futures_util::future::join_all;
use reqwest::{Client, Response, StatusCode};
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::support::language::tr;
use crate::tr_format;
use crate::ai::{
    data::{run_tool, tool_definitions, ToolContext},
    guide::build_guide,
    settings::Connector,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// 思考时也会持续发来内容，这么久没有动静就算断开。
const READ_TIMEOUT: Duration = Duration::from_secs(120);
/// 防止一直查询停不下来。
const MAX_ROUNDS: usize = 16;
const MAX_ERROR_CHARS: usize = 300;

/// 逐条发给界面。
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatEvent {
    Text { text: String },
    /// AI 正在思考，内容不显示。
    Thinking,
    /// 刚产生的一条完整消息：AI 要查什么，或者查到的结果。
    Message { message: Value },
    /// 这一轮新增的完整消息，下次提问时要原样带上。
    Done { messages: Vec<Value> },
    Error { message: String },
}

/// `history` 是之前的全部消息，最后一条是用户的问题。
pub async fn chat(connector: Connector, context: ToolContext, history: Vec<Value>, events: mpsc::Sender<ChatEvent>) {
    let result = tokio::select! {
        result = answer(&connector, &context, history, &events) => result,
        // 用户停止或关闭页面。
        _ = events.closed() => return,
    };
    let event = match result {
        Ok(messages) => ChatEvent::Done { messages },
        Err(error) => ChatEvent::Error { message: format!("{error:#}") },
    };
    let _ = events.send(event).await;
}

async fn answer(
    connector: &Connector,
    context: &ToolContext,
    history: Vec<Value>,
    events: &mpsc::Sender<ChatEvent>,
) -> anyhow::Result<Vec<Value>> {
    let client = Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        // 跟随跳转可能把 key 发到别的地址。
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut messages = vec![json!({ "role": "system", "content": build_guide(context.platform, &connector.about) })];
    messages.extend(history);
    let known_count = messages.len();

    for round in 0..MAX_ROUNDS {
        let mut body = json!({
            "model": connector.model,
            "messages": messages,
            "tools": tool_definitions(),
            "stream": true,
        });
        if round + 1 == MAX_ROUNDS {
            // 最后一次必须直接回答。
            body["tool_choice"] = json!("none");
        }
        let reply = request_reply(&client, connector, &body, events).await?;
        messages.push(reply.to_message());
        if reply.tool_calls.is_empty() {
            anyhow::ensure!(!reply.content.trim().is_empty(), tr("The AI gave no answer. Please try again.", "AI 没有给出回答，请重试"));
            return Ok(messages.split_off(known_count));
        }
        let _ = events.send(ChatEvent::Message { message: reply.to_message() }).await;
        // 几项查询互不影响，同时进行可以少等一会儿；结果仍按原来的顺序返回。
        let lookups = reply.tool_calls.into_values().map(|call| {
            let context = context.clone();
            async move {
                let ToolCall { id, name, arguments } = call;
                let result = tokio::task::spawn_blocking(move || run_tool(&context, &name, &arguments)).await?;
                let message = json!({ "role": "tool", "tool_call_id": id, "content": result.to_string() });
                let _ = events.send(ChatEvent::Message { message: message.clone() }).await;
                anyhow::Ok(message)
            }
        });
        for message in join_all(lookups).await {
            messages.push(message?);
        }
    }    anyhow::bail!(tr("The AI looked things up too many times without answering. Try asking differently.", "AI 查询了太多次还没有回答，请换个问法"))
}

async fn request_reply(
    client: &Client,
    connector: &Connector,
    body: &Value,
    events: &mpsc::Sender<ChatEvent>,
) -> anyhow::Result<Reply> {
    let mut request = client.post(connector.chat_url.clone()).json(body);
    if let Some(api_key) = &connector.api_key {
        request = request.bearer_auth(api_key);
    }
    let mut response = request.send().await.map_err(describe_network_error)?;
    if !response.status().is_success() {
        anyhow::bail!(describe_failure(response).await);
    }

    let mut lines = LineBuffer::default();
    let mut reply = Reply::default();
    while let Some(chunk) = response.chunk().await.map_err(describe_network_error)? {
        for line in lines.push(&chunk) {
            let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data == "[DONE]" {
                return reply.checked();
            }
            let chunk = serde_json::from_str::<Value>(data).context(tr("Couldn't understand the AI's reply. The address may be wrong.", "看不懂 AI 返回的内容，地址可能填错了"))?;
            if let Some(event) = reply.add(&chunk)? {
                let _ = events.send(event).await;
            }
        }
    }
    reply.checked()
}

fn describe_network_error(error: reqwest::Error) -> anyhow::Error {
    // 不附带原始错误，里面有完整地址。
    anyhow::anyhow!(if error.is_timeout() {
        tr("The AI took too long to respond. Please try again.", "AI 太久没有回应，请重试")
    } else if error.is_connect() {
        tr("Can't reach the AI. Check your network and the address in settings.", "连不上 AI，请检查网络和设置里的地址")
    } else {
        tr("Lost the connection to the AI. Please try again.", "和 AI 的连接中断了，请重试")
    })
}

async fn describe_failure(response: Response) -> String {
    let status = response.status();
    match status {
        StatusCode::UNAUTHORIZED => tr("The API key is wrong. Enter it again in settings.", "API key 不对，请到设置里重新填写").to_string(),
        StatusCode::PAYMENT_REQUIRED => tr("Your AI account is out of credit. Please top it up.", "AI 账户余额不足，请先充值").to_string(),
        StatusCode::NOT_FOUND => tr("That API or model wasn't found. Check the address and model name in settings.", "找不到这个接口或模型，请检查设置里的地址和模型名").to_string(),
        StatusCode::TOO_MANY_REQUESTS => tr("Too many requests, or your quota is used up. Please try again later.", "问得太频繁或额度用完了，请稍后再试").to_string(),
        _ if status.is_server_error() => tr_format!("The AI service is unavailable ({}). Please try again later.", "AI 服务暂时不可用（{}），请稍后再试", status.as_u16()),
        _ => {
            let body = response.text().await.unwrap_or_default();
            let detail = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|body| Some(body["error"]["message"].as_str()?.chars().take(MAX_ERROR_CHARS).collect::<String>()))
                .unwrap_or_default();
            tr_format!("The AI rejected the request ({}) {detail}", "AI 拒绝了请求（{}）{detail}", status.as_u16())
        }
    }
}

/// 网络数据可能在任意位置断开，包括一个汉字中间，凑满一行再解码。
#[derive(Default)]
struct LineBuffer(Vec<u8>);

impl LineBuffer {
    fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.0.extend_from_slice(chunk);
        let complete = self.0.iter().rposition(|byte| *byte == b'\n').map_or(0, |index| index + 1);
        let bytes = self.0.drain(..complete).collect::<Vec<_>>();
        String::from_utf8_lossy(&bytes).lines().map(str::to_string).collect()
    }
}

#[derive(Default)]
struct ToolCall {
    id: String,
    name: String,
    arguments: String,
}

/// 把逐段返回的内容拼成一条完整消息。
#[derive(Default)]
struct Reply {
    content: String,
    reasoning: String,
    tool_calls: BTreeMap<u64, ToolCall>,
    finish_reason: Option<String>,
}

impl Reply {
    fn add(&mut self, chunk: &Value) -> anyhow::Result<Option<ChatEvent>> {
        if let Some(message) = chunk["error"]["message"].as_str() {
            anyhow::bail!(tr_format!("AI error: {}", "AI 出错：{}", message.chars().take(MAX_ERROR_CHARS).collect::<String>()));
        }
        let choice = &chunk["choices"][0];
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.finish_reason = Some(reason.to_string());
        }
        let delta = &choice["delta"];
        for part in delta["tool_calls"].as_array().into_iter().flatten() {
            let call = self.tool_calls.entry(part["index"].as_u64().unwrap_or(0)).or_default();
            for (target, value) in [
                (&mut call.id, &part["id"]),
                (&mut call.name, &part["function"]["name"]),
                (&mut call.arguments, &part["function"]["arguments"]),
            ] {
                target.push_str(value.as_str().unwrap_or_default());
            }
        }
        if let Some(text) = delta["content"].as_str().filter(|text| !text.is_empty()) {
            self.content.push_str(text);
            return Ok(Some(ChatEvent::Text { text: text.to_string() }));
        }
        if let Some(text) = delta["reasoning_content"].as_str().filter(|text| !text.is_empty()) {
            let is_first = self.reasoning.is_empty();
            self.reasoning.push_str(text);
            return Ok(is_first.then_some(ChatEvent::Thinking));
        }
        Ok(None)
    }

    fn checked(self) -> anyhow::Result<Self> {
        match self.finish_reason.as_deref() {
            Some("length") => anyhow::bail!(tr("The answer was too long and got cut off. Please ask something more specific.", "回答太长被截断了，请把问题问得更具体")),
            Some("content_filter") => anyhow::bail!(tr("The AI declined to answer this question.", "AI 拒绝回答这个问题")),
            Some(_) => Ok(self),
            None => anyhow::bail!(tr("Lost the connection to the AI. Please try again.", "和 AI 的连接中断了，请重试")),
        }
    }

    /// 思考内容必须原样传回，否则 DeepSeek 会拒绝之后的请求；其他服务没有这个字段。
    fn to_message(&self) -> Value {
        let mut message = json!({ "role": "assistant", "content": self.content });
        if !self.reasoning.is_empty() {
            message["reasoning_content"] = json!(self.reasoning);
        }
        if !self.tool_calls.is_empty() {
            message["tool_calls"] = self
                .tool_calls
                .values()
                .map(|call| {
                    json!({
                        "id": call.id,
                        "type": "function",
                        "function": { "name": call.name, "arguments": call.arguments },
                    })
                })
                .collect();
        }
        message
    }
}
