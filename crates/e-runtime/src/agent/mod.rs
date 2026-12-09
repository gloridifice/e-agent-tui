//! Facts observed from an agent kernel or completed executable effect.

pub mod timeline;
pub mod tool;

pub use timeline::*;
pub use tool::*;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AgentStatus {
    Idle,
    Running,
    Waiting,
    Error,
    Custom(String),
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AttachedSession {
    pub protocol_version: Option<u64>,
    pub max_frame_bytes: Option<usize>,
    pub id: String,
    pub status: AgentStatus,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub title: Option<String>,
    pub workspace: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub live: bool,
    pub created_at: u64,
    /// Modification timestamp; absent when the adapter does not supply it.
    pub modified_at: Option<std::time::SystemTime>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Delegation {
    pub enabled: bool,
    pub entries: Vec<DelegatedTask>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DelegatedTask {
    pub slot: usize,
    pub label: String,
    pub status: DelegatedStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DelegatedStatus {
    Running,
    Retrying,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SessionEvent {
    Attached(AttachedSession),
    Status(AgentStatus),
    Title(String),
    /// Backend-reported cumulative session cost in USD, not an invoice amount.
    Cost {
        session_id: String,
        usd: Option<f64>,
    },
    /// Local extension status, keyed for replacement or removal.
    ExtensionStatus {
        key: String,
        text: Option<String>,
    },
    /// A normalized service-tier preference reported by a Pi extension.
    FastMode(bool),
    Delegation {
        state: Delegation,
        changed: bool,
    },
    List {
        sessions: Vec<SessionSummary>,
        titles_pending: bool,
    },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum TimelineEvent {
    Snapshot {
        records: Vec<TimelineRecord>,
        truncated: bool,
    },
    Append(TimelineRecord),
    History {
        records: Vec<TimelineRecord>,
        has_more: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub order: Option<u64>,
    pub unavailable_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CommandDescriptor {
    pub name: String,
    pub description: String,
    pub input_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CredentialProvider {
    pub id: String,
    pub name: String,
    pub api_key_configured: bool,
    pub api_key_writable: bool,
    pub api_key_source: Option<String>,
    pub api_key_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AuthProvider {
    pub id: String,
    pub name: String,
    pub methods: Vec<AuthMethod>,
    pub configured: bool,
    pub removable: bool,
    /// Display label for a configured credential, localized by the frontend when
    /// absent; adapters MUST NOT send machine tokens here.
    pub source: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AuthPromptKind {
    Text,
    Secret,
    ManualCode,
    Select,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AuthPromptOption {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AuthPrompt {
    pub flow_id: String,
    pub prompt_id: String,
    pub kind: AuthPromptKind,
    pub message: String,
    pub placeholder: Option<String>,
    pub options: Vec<AuthPromptOption>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AuthNoticeKind {
    AuthorizationUrl,
    DeviceCode,
    Information,
    Progress,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AuthNotice {
    pub flow_id: String,
    pub kind: AuthNoticeKind,
    pub message: String,
    pub url: Option<String>,
    pub code: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AuthOutcomeKind {
    Succeeded,
    Cancelled,
    Failed,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProxyRoute {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub protocol: String,
    pub model: String,
}

/// Time budget for a detached, metadata-only model probe.
pub const MODEL_DISCOVERY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModelDescriptor {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub context_window: Option<u64>,
    pub reasoning: Option<ModelReasoning>,
}

/// Selectable reasoning metadata for one exact provider/model route.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModelReasoning {
    pub efforts: Vec<ReasoningEffort>,
    pub default_effort: Option<String>,
}

/// One adapter-owned reasoning effort.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReasoningEffort {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModelProvider {
    pub id: String,
    pub name: String,
    pub models: Vec<ModelDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModelSelection {
    pub provider: String,
    pub model: String,
    pub reasoning_effort: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CatalogEvent {
    Presets(Vec<Preset>),
    Skills(Vec<Skill>),
    Commands(Vec<CommandDescriptor>),
    Login {
        providers: Vec<CredentialProvider>,
        proxies: Vec<ProxyRoute>,
        error: Option<String>,
    },
    Authentication {
        providers: Vec<AuthProvider>,
        provider_ref: Option<String>,
        logout: bool,
        error: Option<String>,
    },
    Models {
        providers: Vec<ModelProvider>,
        current: Option<ModelSelection>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QuestionOption {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Question {
    pub id: String,
    pub question: String,
    pub header: Option<String>,
    pub options: Option<Vec<QuestionOption>>,
    pub multi_select: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AsapQueueOperation {
    Submit,
    Clear,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum InteractionEvent {
    BtwExchange {
        id: String,
        session_id: String,
        question: String,
        reply: Option<Result<String, String>>,
    },
    AsapQueue {
        session_id: String,
        prompts: Vec<String>,
        operation: Option<AsapQueueOperation>,
        error: Option<String>,
    },
    PromptStateCaptured {
        record_id: u64,
        session_id: String,
        result: Result<ModelSelection, String>,
    },
    PromptDispatched {
        record_id: Option<u64>,
        request_id: String,
        session_id: String,
    },
    PromptAdmission {
        request_id: String,
        session_id: String,
        expects_run: bool,
    },
    PromptRejected {
        request_id: String,
        session_id: String,
    },
    PromptSettlement {
        request_id: String,
        session_id: String,
        confirmed: bool,
    },
    CommandResult {
        id: String,
        outcome: String,
        text: Option<String>,
    },
    Approval {
        id: String,
        capability: ToolCapability,
        label: String,
        reason: String,
        review: Option<crate::ApprovalReview>,
    },
    ApprovalWithdrawn {
        key: crate::ApprovalKey,
    },
    Question {
        request_id: String,
        session_id: String,
        questions: Vec<Question>,
    },
    QuestionResolved {
        request_id: String,
        outcome: String,
    },
    AuthStarted {
        flow_id: String,
    },
    AuthPrompt(AuthPrompt),
    AuthPromptWithdrawn {
        flow_id: String,
        prompt_id: String,
    },
    AuthNotice(AuthNotice),
    AuthFinished {
        flow_id: String,
        outcome: AuthOutcomeKind,
        message: String,
    },
    Error {
        code: String,
        message: String,
    },
    /// Replace the visible ordinary composer text at an adapter's request.
    /// Hidden Input Page editors retain their own drafts.
    SetEditorText {
        text: String,
    },
    Heartbeat,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum AgentEvent {
    Mcp(crate::mcp::McpEvent),
    Session(SessionEvent),
    Timeline(TimelineEvent),
    Catalog(CatalogEvent),
    Interaction(InteractionEvent),
}
