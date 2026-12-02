use super::*;
use crate::delegation::{self, Action, Parent, Progress, Request, Response};
use e_agent::storage::TaskId;
use e_tui::runtime::state::AppTaskAction;
use serde_json::{json, Value};

impl Conversation {
    fn task_parent(&mut self, session: Option<&str>) -> anyhow::Result<Parent> {
        anyhow::ensure!(self.ready && !self.failed && self.frontend == e_tui::FrontendKind::Pi && self.bridge.is_some(),
            "Delegation needs an attached interactive Pi parent. Open a standalone Pi conversation and send an ordinary message first.");
        anyhow::ensure!(
            self.candidate.is_none() && !self.command_port.pi_branch_pending(),
            "Wait for the current agent or branch change to settle before delegating"
        );
        let log = self
            .command_port
            .transcript()
            .as_ref()
            .context("Pi has no active application binding")?;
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
        let launch = options.native_launch(BackendId::Codex, &self.local.cwd);
        self.delegation
            .start(&self.local.lease, parent, launch, id, agent, prompt)
            .await
    }

    pub(super) async fn bridge_request(&mut self, request: Request, options: &LaunchOptions) {
        let Request {
            session_id,
            action,
            reply,
        } = request;
        if reply.is_closed() {
            return;
        }
        let parent = match self.task_parent(Some(&session_id)) {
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
        if !matches!(action, Action::Receipt { .. }) && parent.run.is_none() {
            let _ = reply.send(Response::run_pending());
            return;
        }
        let response = match self.bridge_action(action, options, &parent).await {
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
    ) -> anyhow::Result<Value> {
        let task_id = match action {
            Action::Delegate {
                agent,
                prompt,
                call_id,
            } => {
                let id = self
                    .bridge
                    .as_ref()
                    .context("Pi bridge is not active")?
                    .task_id(parent.run.as_ref().context("No active Pi run")?, &call_id)?;
                let (result, started) = self
                    .start_task(options, parent, id.clone(), &agent, prompt)
                    .await?;
                if started {
                    self.task_notice(&id, "Started (read-only, no escalation)");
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
                self.task_notice(&task.id, "Result received by Pi");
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
            Progress::Child(Ok((id, result))) => {
                self.delegation.settled(&id);
                match result {
                    Ok(state) => self.task_notice(&id, state.as_str()),
                    Err(error) => self.error(format!("{} Child outcome could not be saved: {error}", delegation::label(&id, "codex"))),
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
        }
        if let Ok(parent) = self.task_parent(None) {
            if let Err(error) = self.delegation.offer(&self.local.lease, &parent).await {
                self.error(format!("Application task delivery failed: {error}"));
            }
        }
    }

    fn task_notice(&self, id: &TaskId, message: &str) {
        self.state
            .lock()
            .unwrap()
            .push_system_message(format!("{} {message}", delegation::label(id, "codex")));
    }
}
