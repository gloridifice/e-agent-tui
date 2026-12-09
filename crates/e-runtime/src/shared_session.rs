//! Version-negotiated frontend messages for the local session service.
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{
    agent::{ModelSelection, Question},
    AgentEvent, ApprovalDecision, ApprovalKey, ApprovalReview, BackendId, Binding, QuestionAnswer,
};

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClientMessage {
    Attach {
        target: AttachTarget,
    },
    WatchPresence {
        conversations: Vec<String>,
    },
    Act {
        generation: u64,
        id: u64,
        binding: Option<Binding>,
        action: Action,
    },
    TakeControl {
        generation: u64,
        id: u64,
    },
    CancelRouteSelection {
        generation: u64,
        binding: Binding,
        selection: u64,
    },
    ReleaseLocalShell {
        generation: u64,
        hold: u64,
    },
    Older {
        before: u64,
    },
    Detach,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AttachTarget {
    NewCodex {
        cwd: Option<PathBuf>,
        executable: Option<PathBuf>,
        route: Option<ModelSelection>,
    },
    NewPi {
        project_approval: Option<bool>,
        cwd: Option<PathBuf>,
        executable: Option<PathBuf>,
        route: Option<ModelSelection>,
    },
    NewAntigravity {
        cwd: Option<PathBuf>,
        executable: Option<PathBuf>,
        route: Option<ModelSelection>,
    },
    NewDsh {
        cwd: Option<PathBuf>,
        url: String,
        mode: String,
    },
    Existing {
        conversation: String,
        cursor: Option<Cursor>,
    },
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub stream: String,
    pub sequence: u64,
    pub before: Option<u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AttachMode {
    Initial,
    Resume,
    Snapshot {
        durable_through: u64,
        state_events: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub backend: BackendId,
    pub model: Option<ModelSelection>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    AcquireLocalShell,
    SwitchWorkspace {
        selector: String,
    },
    SelectRoute {
        route: Route,
    },
    Prompt {
        text: String,
    },
    QueueAfterTurn {
        text: String,
    },
    Steer {
        text: String,
    },
    CancelQueuedPrompt,
    Interrupt,
    DelegateCodex {
        brief: String,
    },
    Delegate {
        agent: String,
        brief: String,
    },
    CancelChild {
        task: String,
    },
    DismissTask {
        task: String,
    },
    RespondToChild {
        task: String,
        response: ChildResponse,
    },
    DecideApproval {
        key: ApprovalKey,
        decision: ApprovalDecision,
    },
    AnswerConfirmation {
        session_id: String,
        request_id: String,
        allow: bool,
    },
    AnswerQuestions {
        session_id: String,
        request_id: String,
        answers: Vec<QuestionAnswer>,
    },
    CancelQuestions {
        session_id: String,
        request_id: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChildResponse {
    Approval {
        key: ApprovalKey,
        decision: ApprovalDecision,
    },
    Answers {
        request_id: String,
        answers: Vec<QuestionAnswer>,
    },
    CancelQuestions {
        request_id: String,
    },
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChildDecision {
    pub task: String,
    pub review: ChildReview,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChildReview {
    Approval {
        label: String,
        reason: String,
        review: ApprovalReview,
    },
    Questions {
        request_id: String,
        session_id: String,
        questions: Vec<Question>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ServerMessage {
    Attached {
        conversation: String,
        backend: BackendId,
        route: Option<ModelSelection>,
        cwd: PathBuf,
        title: String,
        seed_draft: Option<String>,
        stream: String,
        mode: AttachMode,
        /// Exclusive sequence before the contiguous updates in this subscription.
        sequence: u64,
        control: Control,
        binding: Option<Binding>,
        before: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        worktree_discovery_us: Option<u64>,
    },
    Update {
        sequence: u64,
        update: Update,
    },
    SnapshotEvent {
        event: AgentEvent,
    },
    SnapshotChildDecisions {
        decisions: Vec<ChildDecision>,
    },
    SnapshotPromptQueue {
        prompts: Vec<String>,
    },
    SnapshotSteering {
        text: String,
    },
    History {
        before: Option<u64>,
        entries: Vec<HistoryEntry>,
    },
    Reply {
        id: u64,
        error: Option<String>,
    },
    Error {
        message: String,
    },
}

/// Per read-only connection; the application resume list fits in one request.
pub const MAX_PRESENCE_IDS: usize = 32;

/// A complete snapshot of known presence for the requested conversation IDs.
/// Omitted IDs are unknown. This traffic never shares an attachment connection.
#[derive(PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresenceSnapshot {
    pub rows: Vec<(String, FrontendPresence)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrontendPresence {
    Controller,
    ObserversOnly,
    Unattached,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub generation: u64,
    pub controller: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Update {
    Workspace(PathBuf),
    Control(Control),
    Binding(Option<Binding>),
    Route(Route),
    Agent(AgentEvent),
    ChildDecisions(Vec<ChildDecision>),
    ChildResult {
        task: String,
        label: String,
        first_line: String,
    },
    PromptQueue(Vec<String>),
    Steering(Option<String>),
    Notice(String),
    Failure(String),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryEntry {
    pub sequence: u64,
    pub fact: HistoryFact,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum HistoryFact {
    User(String),
    Assistant(String),
    Tool { tool: String, summary: String },
    Notice(String),
}
