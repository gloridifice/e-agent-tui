use std::path::PathBuf;

use e_agent::storage::{Conversation, ConversationId, RecordContent, Store, TaskId, Watermark};
use e_runtime::{
    agent::{AgentStatus, ModelSelection, TimelineFact, TimelineRecord},
    BackendId, PromptInput,
};
use e_tui::{
    input::SavedComposer,
    runtime::{state::AppTaskAction, RuntimeState},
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
    pub lease: Conversation,
    pub cwd: PathBuf,
    pub agent: BackendId,
    pub pending_route: Option<ModelSelection>,
    title: String,
    before: Option<Watermark>,
    draft: Option<SavedComposer>,
    initial: Vec<TimelineRecord>,
}

impl LocalConversation {
    pub async fn open(
        store: &Store,
        id: Option<ConversationId>,
        cwd: PathBuf,
        agent: BackendId,
    ) -> anyhow::Result<Self> {
        let lease = match id {
            Some(id) => {
                let lease = store.acquire(id).await?;
                lease.recover_tasks().await?;
                lease
            }
            None => {
                let cwd = std::path::absolute(&cwd)?;
                anyhow::ensure!(cwd.is_dir(), "workspace is not a directory");
                store
                    .create(ConversationId::random()?, cwd, "Conversation".into())
                    .await?
            }
        };
        let info = lease.info().await?;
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
            lease,
            cwd: info.workspace,
            agent,
            title: info.title,
            before,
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
        state.apply_snapshot(&std::mem::take(&mut self.initial), false);
        state.session.history_exhausted = self.before.is_none();
        if let Some(draft) = self.draft.take() {
            state
                .interaction
                .input
                .restore_composer(draft, self.lease.id().as_str())
                .map_err(anyhow::Error::msg)?;
        }
        if !self.cwd.is_dir() {
            state.push_error_message("Saved workspace unavailable. Reading and editing are local; restore the workspace before sending.");
        }
        Ok(())
    }

    pub fn qualify(&self, prompt: &PromptInput) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.cwd.is_dir(),
            "Saved workspace unavailable; restore it before sending"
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

    pub async fn page(&mut self, state: &std::sync::Mutex<RuntimeState>) {
        let result = match self.before {
            Some(before) => read_page(&self.lease, Some(before)).await,
            None => Ok((Vec::new(), None)),
        };
        let mut state = state.lock().unwrap();
        state.session.history_loading = false;
        match result {
            Ok((records, before)) => {
                self.before = before;
                state.prepend_host_events(&records);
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
                let tasks = self.lease.tasks().await?;
                if tasks.is_empty() {
                    return Ok("No application tasks (native Pi tasks are separate).".into());
                }
                let mut lines = vec!["Application tasks (native Pi tasks are separate):".into()];
                for task in tasks {
                    lines.push(format!(
                        "{} {} · {} / {}{}",
                        crate::delegation::label(&task.id, &task.target_agent),
                        task.id.as_str(),
                        task.child_state.as_str(),
                        task.delivery_state.as_str(),
                        if task.dismissed_unix_ms.is_some() {
                            " (dismissed)"
                        } else {
                            ""
                        }
                    ));
                }
                Ok(lines.join("\n"))
            }
            AppTaskAction::Dismiss(raw) => {
                let task = TaskId::parse(&raw)?;
                self.lease.dismiss_task(task).await?;
                Ok(format!("Application task {raw} dismissed, not consumed."))
            }
            AppTaskAction::Delegate { .. } | AppTaskAction::Cancel(_) => {
                anyhow::bail!("Application task execution requires the workspace runner")
            }
        }
    }

    pub async fn checkpoint(&self, state: &std::sync::Mutex<RuntimeState>) -> anyhow::Result<()> {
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
                    .saved_composer(self.lease.id().as_str())
                    .map_err(anyhow::Error::msg)?,
            }
        };
        self.lease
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
) -> anyhow::Result<(Vec<TimelineRecord>, Option<Watermark>)> {
    let page = lease.recent_records(before).await?;
    let before = page.next_after;
    let records = page
        .records
        .into_iter()
        .filter_map(|(sequence, record)| {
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
            Some(TimelineRecord {
                sequence: Some(sequence),
                time_ms: None,
                surface: None,
                source_sequences: Vec::new(),
                fact,
            })
        })
        .collect();
    Ok((records, before))
}
