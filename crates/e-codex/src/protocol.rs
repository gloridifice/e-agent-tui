use e_runtime::agent::{
    ActivityState, AgentStatus, AttachedSession, ContentBlock, MessageSource, ModelDescriptor,
    ModelReasoning, ModelSelection, ReasoningEffort, TimelineFact, ToolActivity, ToolCapability,
    ToolReference,
};
use std::collections::HashSet;

use e_runtime::RuntimeError;
use serde::Deserialize;
use serde_json::Value;

use crate::wire::fault;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page<T> {
    pub data: Vec<T>,
    pub next_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Model {
    pub model: String,
    display_name: String,
    description: String,
    pub hidden: bool,
    default_reasoning_effort: String,
    supported_reasoning_efforts: Vec<Effort>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Effort {
    reasoning_effort: String,
    description: String,
}

impl Model {
    pub(crate) fn descriptor(self) -> Result<ModelDescriptor, RuntimeError> {
        if !valid_id(&self.model) || self.supported_reasoning_efforts.len() > 32 {
            return Err(fault("Codex returned invalid model metadata"));
        }
        let mut seen = HashSet::new();
        let mut efforts = Vec::new();
        for effort in self.supported_reasoning_efforts {
            if !valid_id(&effort.reasoning_effort) || !seen.insert(effort.reasoning_effort.clone())
            {
                return Err(fault("Codex returned ambiguous reasoning effort metadata"));
            }
            efforts.push(ReasoningEffort {
                id: effort.reasoning_effort.clone(),
                name: effort.reasoning_effort,
                description: display_text(&effort.description, 256),
            });
        }
        let default_effort = seen
            .contains(&self.default_reasoning_effort)
            .then_some(self.default_reasoning_effort);
        Ok(ModelDescriptor {
            name: label(&self.display_name, &self.model),
            id: self.model,
            description: display_text(&self.description, 512),
            context_window: None,
            reasoning: (!efforts.is_empty()).then_some(ModelReasoning {
                efforts,
                default_effort,
            }),
        })
    }
}

pub(crate) fn label(name: &str, id: &str) -> String {
    display_text(name, 256).unwrap_or_else(|| id.to_owned())
}

fn display_text(text: &str, limit: usize) -> Option<String> {
    let text = &text[..text.floor_char_boundary(limit.min(text.len()))];
    let text: String = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ThreadReply {
    pub thread: Thread,
    pub model: String,
    pub model_provider: String,
    pub reasoning_effort: Option<String>,
    pub cwd: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Thread {
    pub id: String,
    pub name: Option<String>,
    pub preview: String,
    pub cwd: String,
    pub status: ThreadStatus,
    pub created_at: u64,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(crate) enum ThreadStatus {
    Idle,
    Active,
    NotLoaded,
    SystemError,
}

impl ThreadReply {
    pub(crate) fn current(&self) -> ModelSelection {
        ModelSelection {
            provider: self.model_provider.clone(),
            model: self.model.clone(),
            reasoning_effort: self.reasoning_effort.clone(),
        }
    }

    pub(crate) fn attached(&self, max_frame: usize) -> AttachedSession {
        AttachedSession {
            protocol_version: None,
            max_frame_bytes: Some(max_frame),
            id: self.thread.id.clone(),
            status: AgentStatus::Idle,
            provider: Some(self.model_provider.clone()),
            model: Some(self.model.clone()),
            mode: None,
            title: self.thread.name.clone(),
            workspace: Some(self.cwd.clone()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum TurnStatus {
    InProgress,
    Completed,
    Interrupted,
    Failed,
}

impl TurnStatus {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::InProgress => "in progress",
            Self::Completed => "completed",
            Self::Interrupted => "interrupted",
            Self::Failed => "failed",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Turn {
    pub id: String,
    pub status: TurnStatus,
    pub items: Vec<Value>,
    pub items_view: Option<String>,
    pub error: Option<TurnError>,
}

#[derive(Deserialize)]
pub(crate) struct TurnError {
    pub message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ScopedTurn {
    pub thread_id: String,
    pub turn: Turn,
}

#[derive(Deserialize)]
pub(crate) struct TurnReply {
    pub turn: Turn,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ScopedItem {
    pub thread_id: String,
    pub turn_id: String,
    pub item: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Delta {
    pub thread_id: String,
    pub turn_id: String,
    pub item_id: String,
    pub delta: String,
}

pub(crate) fn item_fact(item: &Value, turn: Option<u64>, step: u64) -> Option<TimelineFact> {
    match item.get("type")?.as_str()? {
        "userMessage" => {
            let content: Vec<_> = item
                .get("content")?
                .as_array()?
                .iter()
                .filter_map(|part| {
                    Some(match part.get("type")?.as_str()? {
                        "text" => ContentBlock::Text(part.get("text")?.as_str()?.to_owned()),
                        "image" | "localImage" => ContentBlock::Image {
                            label: "Codex image".into(),
                        },
                        _ => return None,
                    })
                })
                .collect();
            let text = content
                .iter()
                .filter_map(|part| match part {
                    ContentBlock::Text(value) => Some(value.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            Some(TimelineFact::UserMessage {
                text,
                source_kind: Some("user".into()),
                content,
                source: MessageSource::default(),
            })
        }
        "agentMessage" => {
            let text = item.get("text")?.as_str()?.to_owned();
            Some(TimelineFact::AssistantMessage {
                content: vec![ContentBlock::Text(text.clone())],
                text,
                reasoning: String::new(),
                turn,
                step: Some(step),
                usage: None,
            })
        }
        _ => None,
    }
}

pub(crate) fn tool_call(item: &Value, id: String) -> Option<TimelineFact> {
    let (capability, label, reference) = match item.get("type")?.as_str()? {
        "commandExecution" => (
            ToolCapability::Command,
            "Command execution",
            item.get("command")
                .and_then(Value::as_str)
                .map(|command| ToolReference::Command {
                    command: command.to_owned(),
                }),
        ),
        "fileChange" => (ToolCapability::Edit, "File changes", None),
        "imageView" => {
            let path = item.get("path")?.as_str()?;
            if path.is_empty() || path.len() > 4096 || path.chars().any(char::is_control) {
                return None;
            }
            (
                ToolCapability::View,
                "View image",
                Some(ToolReference::Path { path: path.into() }),
            )
        }
        "mcpToolCall" => (ToolCapability::Generic, "MCP tool call", None),
        "dynamicToolCall" => (ToolCapability::Generic, "Dynamic tool call", None),
        "collabAgentToolCall" => (
            ToolCapability::Custom {
                namespace: "codex".into(),
                name: "collaboration".into(),
            },
            "Native collaboration tool",
            None,
        ),
        "webSearch" => (ToolCapability::Search, "Web search", None),
        _ => return None,
    };
    Some(TimelineFact::ToolCall(ToolActivity {
        id,
        capability,
        label: label.into(),
        summary: label.into(),
        state: ActivityState::Running,
        reference,
        items: Vec::new(),
        preview: None,
    }))
}

pub(crate) fn tool_result(
    item: &Value,
    activity_id: String,
    tail: &str,
    streaming_truncated: bool,
) -> Option<TimelineFact> {
    tool_call(item, activity_id.clone())?;
    let state = match item.get("status").and_then(Value::as_str) {
        Some("completed")
            if item
                .get("exitCode")
                .and_then(Value::as_i64)
                .is_some_and(|code| code != 0) =>
        {
            ActivityState::Failure
        }
        Some("completed") => ActivityState::Success,
        None if matches!(
            item.get("type").and_then(Value::as_str),
            Some("webSearch" | "imageView")
        ) =>
        {
            ActivityState::Success
        }
        Some("failed" | "declined") => ActivityState::Failure,
        Some("interrupted" | "cancelled") => ActivityState::Cancelled,
        _ => return None,
    };
    let output = item
        .get("aggregatedOutput")
        .and_then(Value::as_str)
        .unwrap_or(tail);
    let (output, truncated) = text_tail(output, 32 * 1024);
    Some(TimelineFact::ToolResult {
        activity_id,
        output: output.to_owned(),
        state,
        output_truncated: truncated || streaming_truncated,
        execution_metrics: None,
        starts_thinking: false,
        mutation_diff: None,
        mutation_hunks: Vec::new(),
    })
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
}

pub(crate) fn text_tail(text: &str, max_bytes: usize) -> (&str, bool) {
    let start = text.len().saturating_sub(max_bytes);
    (&text[text.ceil_char_boundary(start)..], start != 0)
}
