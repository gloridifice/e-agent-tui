use super::*;
use crate::delegation::{self, Action, Caller, Parent, Progress, Request, Response};
use e_agent::storage::{TaskChildState, TaskDeliveryState, TaskId};
use e_runtime::{
    agent::{InteractionEvent, TimelineEvent, TimelineFact},
    OperationId,
};
use e_tui::runtime::state::AppTaskAction;
use serde_json::{json, Value};

pub(super) struct NativeDelivery {
    id: TaskId,
    operation: OperationId,
    completed: bool,
    pub deadline: tokio::time::Instant,
}

impl Conversation {
    fn task_parent(&mut self, session: Option<&str>) -> anyhow::Result<Parent> {
        anyhow::ensure!(self.ready && !self.failed && self.bridge.is_some(),
            "Delegation needs an attached interactive Pi, Codex, or Antigravity parent. Send an ordinary message first.");
        anyhow::ensure!(
            session.is_none() || self.frontend == e_tui::FrontendKind::Pi,
            "The companion route is available only to Pi parents"
        );
        anyhow::ensure!(
            self.candidate.is_none() && !self.command_port.pi_branch_pending(),
            "Wait for the current agent or branch change to settle before delegating"
        );
        let log = self
            .command_port
            .transcript()
            .as_ref()
            .context("No active application binding")?;
        anyhow::ensure!(
            session.is_none_or(|session| session == log.session()),
            "Pi session is no longer active"
        );
        Ok(log.task_parent(self.projection_epoch))
    }

    pub(super) async fn app_task_command(
        &mut self,
        action: AppTaskAction,
        options: &LaunchOptions,
    ) -> anyhow::Result<String> {
        match action {
            AppTaskAction::Delegate { agent, prompt } => {
                let parent = self.task_parent(None)?;
                let id = TaskId::random()?;
                self.start_task(options, &parent, id.clone(), &agent, prompt)
                    .await?;
                Ok(format!(
                    "{} Started (read-only, no escalation)",
                    delegation::label(&id, &agent)
                ))
            }
            AppTaskAction::Cancel(id) => {
                let task = delegation::lookup(&self.local.lease, &id).await?;
                let result = self.delegation.cancel(&self.local.lease, &task).await?;
                let state = result["status"].as_str().unwrap_or_default();
                let state = if state == "cancellation_requested" {
                    "Cancellation requested; waiting for child settlement"
                } else {
                    state
                };
                Ok(format!(
                    "{} {state}",
                    delegation::label(&task.id, &task.target_agent)
                ))
            }
            action => self.local.task_command(action).await,
        }
    }

    async fn start_task(
        &mut self,
        options: &LaunchOptions,
        parent: &Parent,
        id: TaskId,
        agent: &str,
        prompt: String,
    ) -> anyhow::Result<(Value, bool)> {
        let target = BackendId::from_name(agent)
            .context("Unknown target; choose codex or pi for a read-only application task")?;
        let launch = options.native_launch(target, &self.local.cwd);
        self.delegation
            .start(&self.local.lease, parent, launch, id, prompt)
            .await
    }

    pub(super) async fn bridge_request(&mut self, request: Request, options: &LaunchOptions) {
        let Request {
            caller,
            action,
            reply,
        } = request;
        if reply.is_closed() {
            return;
        }
        let session = match &caller {
            Caller::Pi { session_id } => Some(session_id.as_str()),
            Caller::Mcp
                if self
                    .active_plan
                    .as_ref()
                    .is_some_and(|plan| plan.binding.epoch == self.projection_epoch) =>
            {
                None
            }
            Caller::Mcp => {
                // Pi can replace a branch in the same process; the original MCP grant cannot follow it.
                let _ = reply.send(Response::error(
                    403,
                    "MCP parent binding is no longer active",
                ));
                return;
            }
        };
        let parent = match self.task_parent(session) {
            Ok(parent) => parent,
            Err(error) => {
                let _ = reply.send(Response::error(403, error));
                return;
            }
        };
        if matches!(action, Action::Receive) {
            if let Err(error) = self
                .delegation
                .receive(&self.local.lease, &parent, reply)
                .await
            {
                self.error(format!("Application task delivery failed: {error}"));
            }
            return;
        }
        if !matches!(action, Action::Capabilities | Action::Receipt { .. }) && parent.run.is_none()
        {
            let _ = reply.send(Response::run_pending());
            return;
        }
        let response = match self.bridge_action(action, options, &parent, &caller).await {
            Ok(body) => Response::ok(body),
            Err(error) => Response::error(409, error),
        };
        let _ = reply.send(response);
    }

    async fn bridge_action(
        &mut self,
        action: Action,
        options: &LaunchOptions,
        parent: &Parent,
        caller: &Caller,
    ) -> anyhow::Result<Value> {
        let task_id = match action {
            Action::Capabilities => {
                let targets = [BackendId::Codex, BackendId::Pi]
                    .map(|backend| options.native_launch(backend, &self.local.cwd));
                let backend = self
                    .active_plan
                    .as_ref()
                    .context("No active parent binding")?
                    .backend;
                return delegation::capabilities(&self.local.lease, backend, targets).await;
            }
            Action::Delegate {
                agent,
                prompt,
                call_id,
            } => {
                let id = self
                    .bridge
                    .as_ref()
                    .context("Application bridge is not active")?
                    .task_id(
                        parent.run.as_ref().context("No active parent run")?,
                        caller,
                        &call_id,
                    )?;
                let (result, started) = self
                    .start_task(options, parent, id.clone(), &agent, prompt)
                    .await?;
                if started {
                    self.task_notice(&id, &agent, "Started (read-only, no escalation)");
                }
                return Ok(result);
            }
            Action::Status { ref task_id }
            | Action::Cancel { ref task_id }
            | Action::Receipt { ref task_id, .. } => task_id,
            Action::Receive => unreachable!(),
        };
        let task = delegation::lookup(&self.local.lease, task_id).await?;
        anyhow::ensure!(
            parent.owns(&task),
            "Application task belongs to a different parent binding"
        );
        match action {
            Action::Status { .. } => Ok(delegation::status(&task)),
            Action::Cancel { .. } => self.delegation.cancel(&self.local.lease, &task).await,
            Action::Receipt { receipt, .. } => {
                self.delegation
                    .receipt(&self.local.lease, &task, &receipt)
                    .await?;
                self.task_notice(&task.id, &task.target_agent, "Result received by Pi");
                if let Err(error) = self.delegation.offer(&self.local.lease, parent).await {
                    self.error(format!("Application task delivery failed: {error}"));
                }
                Ok(json!({"task_id":task.id, "status":"consumed"}))
            }
            _ => unreachable!(),
        }
    }

    pub(super) async fn task_progress(&mut self, progress: Progress) {
        match progress {
            Progress::Child(Ok((id, agent, result))) => {
                self.delegation.settled(&id);
                match result {
                    Ok(state) => {
                        self.pending_native_results |= self.frontend != e_tui::FrontendKind::Pi
                            && matches!(state, TaskChildState::Completed | TaskChildState::Failed | TaskChildState::Cancelled);
                        self.task_notice(&id, agent.name(), state.as_str());
                    }
                    Err(error) => self.error(format!("{} Child outcome could not be saved: {error}", delegation::label(&id, agent.name()))),
                }
            }
            Progress::Child(Err(error)) => self.error(format!("Application task worker stopped: {error}. Reopen the conversation to reconcile its ledger.")),
            Progress::ReceiptExpired => {
                if let Err(error) = self.delegation.expire(&self.local.lease).await {
                    self.error(format!("Could not reconcile application task receipt: {error}"));
                } else {
                    self.error("Pi did not confirm an application task result. Inspect /tasks; results are not replayed.");
                }
            }
            Progress::NativeDeliveryExpired => self.finish_native_delivery(false).await,
        }
        if self.frontend == e_tui::FrontendKind::Pi {
            if let Ok(parent) = self.task_parent(None) {
                if let Err(error) = self.delegation.offer(&self.local.lease, &parent).await {
                    self.error(format!("Application task delivery failed: {error}"));
                }
            }
        }
    }

    pub(super) async fn offer_native_result(&mut self) -> anyhow::Result<bool> {
        if !self.pending_native_results
            || self.native_delivery.is_some()
            || self.bridge.is_none()
            || self.candidate.is_some()
            || self.idle_binding(false).is_err()
        {
            return Ok(false);
        }
        let parent = self.task_parent(None)?;
        let Some(task) = self
            .local
            .lease
            .pending_task_result(parent.binding, parent.epoch as i64)
            .await?
        else {
            self.pending_native_results = false;
            return Ok(false);
        };
        let prompt = PromptInput::text(delegation::result_prompt(&task));
        self.local
            .lease
            .transition_task_delivery(
                task.id.clone(),
                TaskDeliveryState::Pending,
                TaskDeliveryState::Delivered,
            )
            .await?;
        let submission = self.command_port.send_input(prompt, Vec::new()).await;
        let operation = self.command_port.last_operation();
        self.native_delivery = Some(NativeDelivery {
            id: task.id,
            operation,
            completed: false,
            deadline: tokio::time::Instant::now() + std::time::Duration::from_secs(15 * 60),
        });
        if let Err(error) = submission {
            self.command_port.take_rejection();
            self.finish_native_delivery(false).await;
            anyhow::bail!("Application task result was not sent: {error}");
        }
        self.last_native_result_op = Some(operation);
        Ok(true)
    }

    pub(super) fn owns_native_delivery(&self, operation: Option<OperationId>) -> bool {
        self.native_delivery
            .as_ref()
            .is_some_and(|delivery| Some(delivery.operation) == operation)
    }

    pub(super) async fn observe_native_delivery(
        &mut self,
        operation: Option<OperationId>,
        event: &AgentEvent,
    ) {
        if !self.owns_native_delivery(operation) {
            return;
        }
        let delivery = self
            .native_delivery
            .as_mut()
            .expect("matched delivery operation");
        match event {
            AgentEvent::Timeline(TimelineEvent::Append(record)) => {
                if let TimelineFact::TurnEnd {
                    reason,
                    error_message,
                    error_code,
                } = &record.fact
                {
                    delivery.completed = error_message.is_none()
                        && error_code.is_none()
                        && matches!(
                            (self.frontend, reason.as_deref()),
                            (e_tui::FrontendKind::Codex, Some("completed"))
                                | (e_tui::FrontendKind::Antigravity, Some("end_turn"))
                        );
                }
            }
            AgentEvent::Interaction(InteractionEvent::PromptSettlement { confirmed, .. }) => {
                let consumed = *confirmed
                    && delivery.completed
                    && self
                        .command_port
                        .transcript()
                        .as_ref()
                        .is_some_and(|log| log.switch_ready());
                self.finish_native_delivery(consumed).await;
            }
            _ => {}
        }
    }

    pub(super) async fn finish_native_delivery(&mut self, consumed: bool) {
        let Some(delivery) = self.native_delivery.take() else {
            return;
        };
        let state = if consumed {
            TaskDeliveryState::Consumed
        } else {
            TaskDeliveryState::Unreconciled
        };
        if let Err(error) = self
            .local
            .lease
            .transition_task_delivery(delivery.id.clone(), TaskDeliveryState::Delivered, state)
            .await
        {
            self.error(format!(
                "Could not reconcile application task delivery: {error}"
            ));
        } else if consumed {
            self.state.lock().unwrap().push_system_message(format!(
                "[App Task {}] Result received by {}",
                &delivery.id.as_str()[..8],
                self.frontend.label()
            ));
        } else {
            self.error("The parent did not confirm an application task result. Inspect /tasks; results are not replayed.");
        }
    }

    fn task_notice(&self, id: &TaskId, agent: &str, message: &str) {
        self.state
            .lock()
            .unwrap()
            .push_system_message(format!("{} {message}", delegation::label(id, agent)));
    }
}
