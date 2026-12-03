use std::collections::HashSet;

use e_runtime::{RuntimeError, RuntimeErrorKind};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::transport::error;

pub(crate) enum Frame {
    Reply {
        id: u64,
        result: Result<Value, RpcError>,
    },
    Call {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
}

#[derive(Deserialize)]
pub(crate) struct RpcError {
    pub code: i64,
}

impl RpcError {
    pub(crate) fn report(self, method: &str) -> RuntimeError {
        match self.code {
            -32000 => error(RuntimeErrorKind::Rejected, "Antigravity authentication required. Sign in using the native agy CLI, then reconnect eagent."),
            -32601 => error(RuntimeErrorKind::Unsupported, format!("Antigravity does not implement {method}")),
            code => error(RuntimeErrorKind::Rejected, format!("Antigravity rejected {method} (ACP error {code})")),
        }
    }
}

impl Frame {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, RuntimeError> {
        let malformed = || error(RuntimeErrorKind::Transport, "Malformed ACP JSON-RPC frame");
        let text = std::str::from_utf8(bytes).map_err(|_| malformed())?;
        let Value::Object(mut value) = serde_json::from_str(text).map_err(|_| malformed())? else {
            return Err(malformed());
        };
        if value.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Err(malformed());
        }
        let id = value.remove("id");
        let result = value.remove("result");
        let rpc_error = value.remove("error");
        if let Some(method) = value.remove("method") {
            if result.is_some() || rpc_error.is_some() {
                return Err(malformed());
            }
            let Value::String(method) = method else {
                return Err(malformed());
            };
            let params = value.remove("params").unwrap_or(Value::Null);
            return match id {
                Some(id)
                    if id.as_i64().is_some()
                        || id.as_u64().is_some()
                        || id.as_str().is_some_and(|s| s.len() <= 1024) =>
                {
                    Ok(Self::Call { id, method, params })
                }
                None => Ok(Self::Notification { method, params }),
                _ => Err(malformed()),
            };
        }
        let id = id.and_then(|id| id.as_u64()).ok_or_else(malformed)?;
        let result = match (result, rpc_error) {
            (Some(result), None) => Ok(result),
            (None, Some(err)) => Err(serde_json::from_value(err).map_err(|_| malformed())?),
            _ => return Err(malformed()),
        };
        Ok(Self::Reply { id, result })
    }
}

pub(crate) fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

pub(crate) fn permission_response(id: &Value, option: Option<&str>) -> Value {
    let outcome = match option {
        Some(option) => json!({"outcome":"selected","optionId":option}),
        None => json!({"outcome":"cancelled"}),
    };
    json!({"jsonrpc":"2.0","id":id,"result":{"outcome":outcome}})
}

pub(crate) fn initialize() -> Value {
    let info = json!({"name":"eagent","title":"e-agent","version":env!("CARGO_PKG_VERSION")});
    json!({
        "protocolVersion":1,
        "clientInfo":info,
        "clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Initialize {
    pub protocol_version: u64,
    pub agent_capabilities: Option<NativeCapabilities>,
}

impl Initialize {
    pub(crate) fn parse(value: Value) -> Result<Self, RuntimeError> {
        if value.get("info").is_some() || value.get("capabilities").is_some() {
            return Err(error(RuntimeErrorKind::Unsupported, "Antigravity returned the ACP v2 wire shape; this adapter implements the v1 wire shape"));
        }
        let result: Self = decode(value, "initialize response")?;
        if result.protocol_version != 1 {
            return Err(error(
                RuntimeErrorKind::Unsupported,
                "Antigravity ACP protocol version is unsupported",
            ));
        }
        Ok(result)
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NativeCapabilities {
    #[serde(default)]
    pub load_session: bool,
    pub prompt_capabilities: Option<PromptCapabilities>,
    pub session_capabilities: Option<SessionCapabilities>,
    mcp_capabilities: Option<Value>,
    #[serde(rename = "_meta", default)]
    meta: Value,
}

impl NativeCapabilities {
    pub(crate) fn http_mcp(&self) -> bool {
        self.mcp_capabilities
            .as_ref()
            .and_then(|cap| cap["http"].as_bool())
            != Some(false)
    }

    pub(crate) fn append_system_prompt(&self) -> bool {
        self.meta
            .pointer("/antigravity/systemPrompt/append")
            .and_then(Value::as_bool)
            == Some(true)
    }

    pub(crate) fn images(&self) -> bool {
        self.prompt_capabilities
            .as_ref()
            .is_some_and(|cap| cap.image)
    }

    pub(crate) fn resume(&self) -> bool {
        self.session_capabilities
            .as_ref()
            .is_some_and(|caps| caps.resume.is_some())
    }

    pub(crate) fn list(&self) -> bool {
        self.session_capabilities
            .as_ref()
            .is_some_and(|caps| caps.list.is_some())
    }

    pub(crate) fn close(&self) -> bool {
        self.session_capabilities
            .as_ref()
            .is_some_and(|caps| caps.close.is_some())
    }
}

#[derive(Deserialize)]
pub(crate) struct PromptCapabilities {
    #[serde(default)]
    image: bool,
}

#[derive(Deserialize)]
pub(crate) struct SessionCapabilities {
    resume: Option<serde_json::Map<String, Value>>,
    list: Option<serde_json::Map<String, Value>>,
    close: Option<serde_json::Map<String, Value>>,
}

pub(crate) fn decode<T: serde::de::DeserializeOwned>(
    value: Value,
    context: &str,
) -> Result<T, RuntimeError> {
    serde_json::from_value(value).map_err(|_| {
        error(
            RuntimeErrorKind::Transport,
            format!("Malformed ACP {context}"),
        )
    })
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 1024 && !id.chars().any(char::is_control)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Permission {
    pub session_id: String,
    pub tool_call: PermissionTool,
    pub options: Vec<PermissionOption>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PermissionTool {
    pub tool_call_id: String,
    pub title: Option<String>,
    pub kind: Option<String>,
    pub raw_input: Option<Value>,
    #[serde(default)]
    pub locations: Vec<Value>,
    #[serde(default)]
    pub content: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PermissionOption {
    pub option_id: String,
    pub kind: String,
    pub name: String,
}

impl Permission {
    pub(crate) fn valid_options(&self) -> bool {
        let mut distinct = HashSet::new();
        valid_id(&self.tool_call.tool_call_id)
            && (1..=32).contains(&self.options.len())
            && self
                .options
                .iter()
                .all(|opt| valid_id(&opt.option_id) && distinct.insert(&opt.option_id))
    }

    pub(crate) fn is_question(&self) -> bool {
        self.tool_call.tool_call_id.starts_with("interaction_")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SessionUpdate {
    pub session_id: String,
    pub update: Value,
}

pub(crate) fn text(value: &Value) -> Option<&str> {
    (value.get("type")?.as_str()? == "text").then_some(())?;
    value.get("text")?.as_str()
}

pub(crate) fn bounded(text: &str, max: usize) -> String {
    if text.len() <= max {
        text.to_owned()
    } else {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &text[..end])
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PromptResult {
    pub stop_reason: String,
}
