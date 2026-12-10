//! Provider-neutral MCP messages and inspection metadata.

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSnapshot {
    pub revision: String,
    pub trusted: bool,
    pub errors: Vec<String>,
    pub servers: Vec<McpServer>,
    pub exposures: Vec<McpExposureMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct McpExposureMode {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServer {
    pub name: String,
    pub enabled: bool,
    pub exposure: String,
    pub source: String,
    pub writable: bool,
    pub transport: String,
    pub description: String,
    pub overrides: usize,
    pub tool_count: usize,
    pub tools: Vec<McpTool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct McpTool {
    pub name: String,
    pub description: String,
    pub exposure: String,
    pub schema: String,
    pub annotations: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum McpPatch {
    Enabled(bool),
    Exposure(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum McpOperation {
    Login,
    Logout,
    Reconnect,
}

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum McpRequest {
    Get {
        id: String,
    },
    Reload {
        id: String,
    },
    Save {
        id: String,
        server: String,
        revision: String,
        patch: McpPatch,
    },
    Action {
        id: String,
        server: String,
        operation: McpOperation,
    },
    OpenUrl {
        id: String,
        url: String,
    },
    Reply {
        id: String,
        prompt_id: String,
        value: String,
    },
    Cancel {
        id: String,
    },
}

impl McpRequest {
    pub fn id(&self) -> &str {
        match self {
            Self::Get { id }
            | Self::Reload { id }
            | Self::Save { id, .. }
            | Self::Action { id, .. }
            | Self::OpenUrl { id, .. }
            | Self::Reply { id, .. }
            | Self::Cancel { id } => id,
        }
    }

    pub fn set_id(&mut self, value: String) {
        match self {
            Self::Get { id }
            | Self::Reload { id }
            | Self::Save { id, .. }
            | Self::Action { id, .. }
            | Self::OpenUrl { id, .. }
            | Self::Reply { id, .. }
            | Self::Cancel { id } => *id = value,
        }
    }

    pub fn is_continuation(&self) -> bool {
        matches!(
            self,
            Self::OpenUrl { .. } | Self::Reply { .. } | Self::Cancel { .. }
        )
    }
}

impl std::fmt::Debug for McpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Get { id } => f.debug_tuple("Get").field(id).finish(),
            Self::Reload { id } => f.debug_tuple("Reload").field(id).finish(),
            Self::Save {
                id, server, patch, ..
            } => f
                .debug_tuple("Save")
                .field(id)
                .field(server)
                .field(patch)
                .finish(),
            Self::Action {
                id,
                server,
                operation,
            } => f
                .debug_tuple("Action")
                .field(id)
                .field(server)
                .field(operation)
                .finish(),
            Self::OpenUrl { id, .. } => f
                .debug_tuple("OpenUrl")
                .field(id)
                .field(&"<authorization link>")
                .finish(),
            Self::Reply { id, prompt_id, .. } => f
                .debug_tuple("Reply")
                .field(id)
                .field(prompt_id)
                .field(&"<redacted>")
                .finish(),
            Self::Cancel { id } => f.debug_tuple("Cancel").field(id).finish(),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum McpEvent {
    Available(bool),
    Saved {
        message: String,
    },
    Snapshot {
        id: String,
        snapshot: McpSnapshot,
    },
    Notice {
        id: String,
        message: String,
    },
    Status {
        id: String,
        message: String,
    },
    Authorization {
        id: String,
        url: String,
    },
    Prompt {
        id: String,
        prompt_id: String,
        message: String,
    },
    Finished {
        id: String,
        error: Option<String>,
    },
    ReloadRequired(bool),
}

impl McpEvent {
    pub fn request_id_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Snapshot { id, .. }
            | Self::Notice { id, .. }
            | Self::Status { id, .. }
            | Self::Authorization { id, .. }
            | Self::Prompt { id, .. }
            | Self::Finished { id, .. } => Some(id),
            Self::Available(_) | Self::Saved { .. } | Self::ReloadRequired(_) => None,
        }
    }
}
