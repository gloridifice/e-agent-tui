use std::path::PathBuf;

use anyhow::Context;
use e_agent::storage::{
    AppTask, Conversation, ConversationId, GitCheckout, LocalRecord, RecordContent, Store, TaskId,
    Watermark, DEFAULT_CONVERSATION_TITLE,
};

use crate::worktrees;
use e_runtime::{
    agent::{AgentStatus, ModelSelection, TimelineFact, TimelineRecord},
    BackendId, PromptInput,
};
use e_tui::{
    input::SavedComposer,
    runtime::{
        state::{AppTaskAction, LocalTranscriptEntry},
        RuntimeState,
    },
};

#[derive(serde::Serialize, serde::Deserialize)]
struct Draft {
    agent: String,
    composer: SavedComposer,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    route: Option<DraftRoute>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct DraftRoute {
    provider: String,
    model: String,
    effort: Option<String>,
}

pub(crate) struct LocalConversation {
    id: ConversationId,
    store: Store,
    pub lease: Option<Conversation>,
    pub cwd: PathBuf,
    pub checkout: Option<GitCheckout>,
    pub previous_workspace: Option<PathBuf>,
    workspace_available: bool,
    pub agent: BackendId,
    pub pending_route: Option<ModelSelection>,
    pub resolve_startup_effort: bool,
    title: String,
    before: Option<Watermark>,
    draft: Option<SavedComposer>,
    initial: Vec<LocalTranscriptEntry>,
}

fn task_line(task: &AppTask) -> String {
    let mut line = format!(
        "{} {} · {} / {}{}",
        crate::delegation::label(&task.id, &task.target_agent),
        task.id.as_str(),
        task.child_state.as_str(),
        task.delivery_state.as_str(),
        if task.dismissed_unix_ms.is_some() {
            " (dismissed)"
        } else {
            ""
        },
    );
    if let Some(workspace) = &task.workspace {
        line.push_str(&format!(" · {workspace}"));
    }
    if let Some(child) = &task.child_conversation {
        line.push_str(&format!(" · child {}", child.as_str()));
    }
    line
}

impl LocalConversation {
    pub async fn open(
        store: &Store,
        id: Option<ConversationId>,
        cwd: PathBuf,
        agent: BackendId,
    ) -> anyhow::Result<Self> {
        let Some(id) = id else {
            let cwd = std::path::absolute(&cwd)?;
            anyhow::ensure!(cwd.is_dir(), "workspace is not a directory");
            let checkout = if store.is_scratch_workspace(cwd.clone()).await? {
                None
            } else {
                worktrees::discover(&cwd).await?
            };
            return Ok(Self {
                id: ConversationId::random()?,
                store: store.clone(),
                lease: None,
                cwd,
                checkout,
                previous_workspace: None,
                workspace_available: true,
                agent,
                pending_route: None,
                resolve_startup_effort: false,
                title: DEFAULT_CONVERSATION_TITLE.into(),
                before: None,
                draft: None,
                initial: Vec::new(),
            });
        };
        let lease = store.acquire(id.clone()).await?;
        lease.recover_tasks().await?;
        let mut info = lease.info().await?;
        if info.checkout.is_none() && !store.is_scratch_workspace(info.workspace.clone()).await? {
            if let Some(checkout) = worktrees::discover(&info.workspace).await? {
                lease.remember_project(&checkout).await?;
                info.checkout = Some(checkout);
            }
        }
        let workspace_available = worktrees::available(&info.workspace, info.checkout.as_ref())
            .await
            .unwrap_or(false);
        let mut draft = lease
            .draft()
            .await?
            .map(|json| serde_json::from_str::<Draft>(&json))
            .transpose()?;
        let bindings = lease.bindings().await?;
        let agent = draft
            .as_ref()
            .and_then(|draft| BackendId::from_name(&draft.agent))
            .or_else(|| {
                bindings
                    .iter()
                    .find(|binding| Some(&binding.id) == info.active_binding.as_ref())
                    .and_then(|binding| BackendId::from_name(&binding.agent_instance))
            })
            .unwrap_or(agent);
        let (initial, before) = read_page(&lease, None).await?;
        Ok(Self {
            id,
            store: store.clone(),
            lease: Some(lease),
            cwd: info.workspace,
            checkout: info.checkout,
            previous_workspace: info.previous_workspace,
            workspace_available,
            agent,
            title: info.title,
            before,
            resolve_startup_effort: false,
            pending_route: draft
                .as_mut()
                .and_then(|draft| draft.route.take())
                .map(|route| ModelSelection {
                    provider: route.provider,
                    model: route.model,
                    reasoning_effort: route.effort,
                }),
            draft: draft.map(|draft| draft.composer),
            initial,
        })
    }

    pub fn id(&self) -> &ConversationId {
        &self.id
    }

    pub fn lease(&self) -> &Conversation {
        self.lease
            .as_ref()
            .expect("conversation has started activation")
    }

    pub async fn materialize(&mut self) -> anyhow::Result<()> {
        if self.lease.is_none() {
            self.lease = Some(
                self.store
                    .create_provisional(
                        self.id.clone(),
                        self.cwd.clone(),
                        self.checkout.clone(),
                        self.previous_workspace.as_deref(),
                    )
                    .await?,
            );
        }
        Ok(())
    }

    pub async fn is_recoverable(&self) -> anyhow::Result<bool> {
        match &self.lease {
            Some(lease) => Ok(lease.is_recoverable().await?),
            None => Ok(false),
        }
    }

    pub async fn ensure_no_unsettled_input(&self, message: &str) -> anyhow::Result<()> {
        if let Some(lease) = &self.lease {
            anyhow::ensure!(lease.unsettled(None).await?.is_empty(), "{message}");
        }
        Ok(())
    }

    pub fn set_startup_model(&mut self, model: e_agent::storage::UsedModel) {
        self.agent = model.backend;
        self.pending_route = Some(ModelSelection {
            provider: model.provider,
            model: model.model,
            reasoning_effort: None,
        });
        self.resolve_startup_effort = true;
    }

    pub fn hydrate(&mut self, state: &mut RuntimeState, detached: bool) -> anyhow::Result<()> {
        state.application_conversation = true;
        state.pending_backend = detached.then_some(self.agent);
        state.frontend = self.agent.into();
        if detached {
            state.set_pending_model_route(self.pending_route.clone().map(|route| {
                e_tui::model_picker::ModelRouteIntent {
                    backend: self.agent,
                    target: e_tui::model_picker::ModelRouteTarget::Exact(route),
                }
            }));
        }
        state.session.session_cwd = Some(self.cwd.to_string_lossy().into_owned());
        state.session.session_title = Some(std::mem::take(&mut self.title));
        state.restore_local_transcript(&std::mem::take(&mut self.initial));
        state.session.history_exhausted = self.before.is_none();
        if let Some(draft) = self.draft.take() {
            state
                .interaction
                .input
                .restore_composer(draft, self.id.as_str())
                .map_err(anyhow::Error::msg)?;
        }
        state.workspace_unavailable = !self.workspace_available;
        if !self.workspace_available {
            let recovery = self.checkout.as_ref().map_or_else(
                || "Restore the saved directory before sending.".into(),
                |checkout| {
                    format!(
                        "Project: {}. Use /worktree to select a remaining checkout.",
                        checkout.project.main.display()
                    )
                },
            );
            state.push_error_message(format!(
                "Saved workspace unavailable: {}. {recovery}",
                self.cwd.display()
            ));
        } else if let Some(previous) = &self.previous_workspace {
            state.push_system_message(format!(
                "Workspace: {} → {}",
                previous.display(),
                self.cwd.display()
            ));
        }
        Ok(())
    }

    pub fn qualify(&self, prompt: &PromptInput) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.cwd.is_dir(),
            "Saved workspace unavailable; restore it or use /worktree before sending"
        );
        anyhow::ensure!(
            prompt
                .plain_text()
                .is_some_and(|text| !text.trim().is_empty()
                    && !text.trim_start().starts_with('/')
                    && text.len() <= e_agent::storage::MAX_TEXT_BYTES),
            "First send requires a bounded ordinary text prompt; the draft was not sent"
        );
        Ok(())
    }

    pub async fn ensure_workspace(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            worktrees::available(&self.cwd, self.checkout.as_ref()).await?,
            "Saved workspace unavailable: {}. Restore it or use /worktree before sending",
            self.cwd.display()
        );
        Ok(())
    }

    pub async fn switch_workspace(&mut self, target: PathBuf) -> anyhow::Result<()> {
        if let Some(lease) = &self.lease {
            lease.switch_workspace(&self.cwd, &target).await?;
        }
        self.checkout.as_mut().expect("saved project").root = target.clone();
        self.previous_workspace = Some(std::mem::replace(&mut self.cwd, target));
        self.workspace_available = true;
        Ok(())
    }

    pub async fn page(&mut self, state: &std::sync::Mutex<RuntimeState>) {
        let result = match self.before {
            Some(before) => read_page(self.lease(), Some(before)).await,
            None => Ok((Vec::new(), None)),
        };
        let mut state = state.lock().unwrap();
        state.session.history_loading = false;
        match result {
            Ok((records, before)) => {
                self.before = before;
                state.prepend_local_transcript(&records);
                state.session.history_exhausted = before.is_none();
            }
            Err(error) => {
                state.push_error_message(format!("Cannot read more conversation history: {error}"))
            }
        }
    }

    pub async fn task_command(&self, action: AppTaskAction) -> anyhow::Result<String> {
        match action {
            AppTaskAction::List => {
                let tasks = match &self.lease {
                    Some(lease) => lease.tasks().await?,
                    None => Vec::new(),
                };
                if tasks.is_empty() {
                    return Ok("No application tasks (native Pi tasks are separate).".into());
                }
                let mut lines = vec!["Application tasks (native Pi tasks are separate):".into()];
                lines.extend(tasks.iter().map(task_line));
                lines.push(
                    "Use /tasks show <task-id> to read the result and recent child history.".into(),
                );
                Ok(lines.join("\n"))
            }
            AppTaskAction::Show(raw) => {
                let lease = self.lease.as_ref().context("No saved application tasks")?;
                let task = crate::delegation::lookup(lease, &raw).await?;
                let mut details = task_line(&task);
                if let Some(result) = task.result_summary {
                    details.push_str(&format!("\nResult:\n{result}"));
                }
                if let Some(error) = task.error_reason {
                    details.push_str(&format!("\nError:\n{error}"));
                }
                let Some(child) = task.child_conversation else {
                    details.push_str("\nThis task has no saved child history.");
                    return Ok(details);
                };
                let id = child.as_str();
                details.push_str(&format!("\n\nRecent child history (read-only): {id}\nFull history (same state root): e history read {id}"));
                let page = match lease.task_history(task.id).await {
                    Ok(Some(page)) => page,
                    Ok(None) => {
                        details.push_str("\nChild history is unavailable.");
                        return Ok(details);
                    }
                    Err(error) => {
                        details
                            .push_str(&format!("\nCould not read recent child history: {error}"));
                        return Ok(details);
                    }
                };
                let mut lines = Vec::new();
                let mut remaining = 12 * 1024;
                for (_, entry) in page.entries.into_iter().rev() {
                    let LocalRecord::Captured(record) = entry else {
                        continue;
                    };
                    let mut line = serde_json::to_string(&record.content)?;
                    if line.len() > remaining {
                        line.truncate(line.floor_char_boundary(remaining));
                        line.push_str(" …");
                        lines.push(line);
                        break;
                    }
                    remaining -= line.len();
                    lines.push(line);
                }
                if lines.is_empty() {
                    details.push_str("\nNo transcript entries have been captured yet.");
                }
                for line in lines.into_iter().rev() {
                    details.push('\n');
                    details.push_str(&line);
                }
                Ok(details)
            }
            AppTaskAction::Dismiss(raw) => {
                let task = TaskId::parse(&raw)?;
                self.lease
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("No saved application tasks"))?
                    .dismiss_task(task)
                    .await?;
                Ok(format!("Application task {raw} dismissed, not consumed."))
            }
            AppTaskAction::Delegate { .. } | AppTaskAction::Cancel(_) => {
                anyhow::bail!("Application task execution requires the workspace runner")
            }
        }
    }

    pub async fn checkpoint(&self, state: &std::sync::Mutex<RuntimeState>) -> anyhow::Result<()> {
        if self.is_recoverable().await? {
            self.save_draft(state).await?;
        }
        Ok(())
    }

    pub async fn save_draft(&self, state: &std::sync::Mutex<RuntimeState>) -> anyhow::Result<()> {
        let draft = {
            let state = state.lock().unwrap();
            Draft {
                agent: state.frontend.label().into(),
                route: self.pending_route.as_ref().map(|route| DraftRoute {
                    provider: route.provider.clone(),
                    model: route.model.clone(),
                    effort: route.reasoning_effort.clone(),
                }),
                composer: state
                    .interaction
                    .input
                    .saved_composer(self.id.as_str())
                    .map_err(anyhow::Error::msg)?,
            }
        };
        self.lease()
            .save_draft(serde_json::to_string(&draft)?)
            .await?;
        Ok(())
    }

    pub fn confirm_attachment(
        &self,
        session: &e_runtime::agent::AttachedSession,
    ) -> anyhow::Result<()> {
        let actual = session.workspace.as_deref().map(PathBuf::from);
        let matches = actual.as_ref().is_some_and(|actual| {
            actual == &self.cwd
                || (actual.is_absolute()
                    && std::fs::canonicalize(actual).ok().is_some_and(|actual| {
                        std::fs::canonicalize(&self.cwd).ok().as_ref() == Some(&actual)
                    }))
        });
        anyhow::ensure!(matches && session.status == AgentStatus::Idle,
            "Native startup did not confirm an idle session in the saved workspace; nothing was sent");
        Ok(())
    }
}

async fn read_page(
    lease: &Conversation,
    before: Option<Watermark>,
) -> anyhow::Result<(Vec<LocalTranscriptEntry>, Option<Watermark>)> {
    let page = lease.recent_records(before).await?;
    let before = page.next_after;
    let records = page
        .entries
        .into_iter()
        .filter_map(|(sequence, entry)| {
            let record = match entry {
                LocalRecord::Captured(record) => record,
                LocalRecord::CenteredNotice(text) => {
                    return Some(LocalTranscriptEntry::CenteredNotice(text));
                }
            };
            let sequence = sequence.sequence() | (1 << 63);
            let fact = match record.content {
                RecordContent::User { text } => TimelineFact::UserMessage {
                    text,
                    source_kind: Some("user".into()),
                    content: Vec::new(),
                    source: Default::default(),
                },
                RecordContent::Assistant { text } => TimelineFact::AssistantMessage {
                    text,
                    reasoning: String::new(),
                    content: Vec::new(),
                    turn: Some(sequence),
                    step: None,
                    usage: None,
                },
                RecordContent::ToolSummary { tool, summary } => {
                    use e_runtime::agent::{ActivityState, ToolActivity, ToolCapability};
                    let state = match summary.as_str() {
                        "Failed" => ActivityState::Failure,
                        "Cancelled" => ActivityState::Cancelled,
                        _ => ActivityState::Success,
                    };
                    TimelineFact::ToolCall(ToolActivity {
                        id: format!("local:{}", record.id.as_str()),
                        capability: ToolCapability::Generic,
                        label: tool,
                        summary,
                        state,
                        reference: None,
                        items: Vec::new(),
                        preview: None,
                    })
                }
                RecordContent::RunOutcome { outcome } => TimelineFact::TurnEnd {
                    reason: Some(
                        match outcome {
                            e_agent::storage::RunOutcome::Completed => "completed",
                            e_agent::storage::RunOutcome::Interrupted => "interrupted",
                            e_agent::storage::RunOutcome::Failed => "failed",
                        }
                        .into(),
                    ),
                    error_message: None,
                    error_code: None,
                },
                RecordContent::BindingChanged { .. } => return None,
            };
            Some(LocalTranscriptEntry::Timeline(Box::new(TimelineRecord {
                sequence: Some(sequence),
                time_ms: None,
                surface: None,
                source_sequences: Vec::new(),
                fact,
            })))
        })
        .collect();
    Ok((records, before))
}
