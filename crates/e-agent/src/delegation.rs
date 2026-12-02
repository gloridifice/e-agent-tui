//! Application-owned tasks; neither execution nor delivery uses a pane.
mod bridge;
mod child;

pub(crate) use bridge::{Action, Bridge, Request, Response};

use std::{collections::HashMap, time::Duration};

use anyhow::{ensure, Context};
use e_agent::storage::{
    AppTask, BindingId, Conversation, RunId, TaskAdmission, TaskChildState, TaskDeliveryState,
    TaskId, MAX_SUMMARY_BYTES,
};
use serde_json::{json, Value};
use tokio::{
    sync::{oneshot, watch},
    task::JoinSet,
    time::Instant,
};

use crate::backends::NativeLaunch;

#[derive(Clone)]
pub(crate) struct Parent {
    pub binding: BindingId,
    pub epoch: u64,
    pub run: Option<RunId>,
}

impl Parent {
    pub fn owns(&self, task: &AppTask) -> bool {
        task.parent_binding == self.binding && task.parent_epoch == self.epoch as i64
    }
}

struct Offer {
    id: TaskId,
    receipt: TaskId,
    deadline: Instant,
}

#[derive(Default)]
pub(crate) struct Delegation {
    jobs: JoinSet<(TaskId, anyhow::Result<TaskChildState>)>,
    cancels: HashMap<TaskId, watch::Sender<bool>>,
    waiting: Option<oneshot::Sender<Response>>,
    offer: Option<Offer>,
}

pub(crate) enum Progress {
    Child(Result<(TaskId, anyhow::Result<TaskChildState>), tokio::task::JoinError>),
    ReceiptExpired,
}

impl Delegation {
    pub async fn start(
        &mut self,
        lease: &Conversation,
        parent: &Parent,
        launch: NativeLaunch,
        task: TaskId,
        agent: &str,
        prompt: String,
    ) -> anyhow::Result<(Value, bool)> {
        ensure!(agent == "codex", "Only codex is qualified for application delegation (read-only, no approval escalation)");
        ensure!(
            launch.cwd.is_dir(),
            "Restore the verified parent workspace before delegating"
        );
        let prompt = prompt.trim();
        ensure!(
            !prompt.is_empty() && prompt.len() <= MAX_SUMMARY_BYTES,
            "Provide a nonempty, self-contained brief up to 16 KiB"
        );
        if let Some(existing) = lease.task(task.clone()).await? {
            ensure!(
                parent.owns(&existing) && existing.prompt_summary == prompt,
                "Pi tool call identity was already used"
            );
            return Ok((status(&existing), false));
        }
        let executable = launch
            .locate_executable()
            .context("Install Codex or configure its absolute executable path before delegating")?;
        lease
            .queue_task(TaskAdmission {
                id: task.clone(),
                parent_binding: parent.binding.clone(),
                parent_epoch: parent.epoch as i64,
                parent_run: parent.run.clone(),
                target_agent: agent.into(),
                prompt_summary: prompt.into(),
            })
            .await?;
        let (signal, cancel) = watch::channel(false);
        self.cancels.insert(task.clone(), signal);
        let (lease, id, brief) = (lease.clone(), task.clone(), prompt.to_owned());
        self.jobs.spawn(async move {
            let result = child::run(lease, id.clone(), executable, launch.cwd, brief, cancel).await;
            (id, result)
        });
        Ok((json!({"task_id":task, "status":"running"}), true))
    }

    pub async fn cancel(&self, lease: &Conversation, task: &AppTask) -> anyhow::Result<Value> {
        if let Some(signal) = self.cancels.get(&task.id) {
            if signal.send(true).is_ok() {
                return Ok(json!({"task_id":task.id, "status":"cancellation_requested"}));
            }
        }
        let task = lookup(lease, task.id.as_str()).await?;
        ensure!(
            !matches!(
                task.child_state,
                TaskChildState::Queued | TaskChildState::Running | TaskChildState::Cancelling
            ),
            "No owned child is available to cancel; reopen this conversation to reconcile it"
        );
        Ok(status(&task))
    }

    pub async fn receive(
        &mut self,
        lease: &Conversation,
        parent: &Parent,
        reply: oneshot::Sender<Response>,
    ) -> anyhow::Result<()> {
        if self
            .waiting
            .as_ref()
            .is_some_and(|pending| !pending.is_closed())
        {
            let _ = reply.send(Response::error(
                409,
                "A result receiver is already registered",
            ));
            return Ok(());
        }
        self.waiting = Some(reply);
        self.offer(lease, parent).await
    }

    pub async fn offer(&mut self, lease: &Conversation, parent: &Parent) -> anyhow::Result<()> {
        if self.offer.is_some() || self.waiting.as_ref().is_none_or(|reply| reply.is_closed()) {
            return Ok(());
        }
        let Some(task) = lease
            .pending_task_result(parent.binding.clone(), parent.epoch as i64)
            .await?
        else {
            return Ok(());
        };
        let receipt = TaskId::random()?;
        // The receipt cannot be issued until the result and then the offer are durable.
        lease
            .transition_task_delivery(
                task.id.clone(),
                TaskDeliveryState::Pending,
                TaskDeliveryState::Delivered,
            )
            .await?;
        self.offer = Some(Offer {
            id: task.id.clone(),
            receipt: receipt.clone(),
            deadline: Instant::now() + Duration::from_secs(15 * 60),
        });
        let body = json!({"task_id": task.id, "agent": task.target_agent, "status": task.child_state,
            "result": task.result_summary, "error": task.error_reason, "receipt": receipt});
        if self
            .waiting
            .take()
            .expect("registered receiver")
            .send(Response::ok(body))
            .is_err()
        {
            self.expire(lease).await?;
        }
        Ok(())
    }

    pub async fn receipt(
        &mut self,
        lease: &Conversation,
        task: &AppTask,
        receipt: &str,
    ) -> anyhow::Result<()> {
        ensure!(
            self.offer
                .as_ref()
                .is_some_and(|offer| offer.id == task.id && offer.receipt.as_str() == receipt),
            "No matching result receipt for this binding"
        );
        lease
            .transition_task_delivery(
                task.id.clone(),
                TaskDeliveryState::Delivered,
                TaskDeliveryState::Consumed,
            )
            .await?;
        self.offer = None;
        Ok(())
    }

    pub async fn expire(&mut self, lease: &Conversation) -> anyhow::Result<()> {
        if let Some(offer) = self.offer.take() {
            lease
                .transition_task_delivery(
                    offer.id,
                    TaskDeliveryState::Delivered,
                    TaskDeliveryState::Unreconciled,
                )
                .await?;
        }
        Ok(())
    }

    pub async fn next(&mut self) -> Progress {
        tokio::select! {
            result = self.jobs.join_next(), if !self.jobs.is_empty() => Progress::Child(result.expect("nonempty job set")),
            _ = async {
                match &self.offer {
                    Some(offer) => tokio::time::sleep_until(offer.deadline).await,
                    None => std::future::pending().await,
                }
            } => Progress::ReceiptExpired,
        }
    }

    pub fn settled(&mut self, id: &TaskId) {
        self.cancels.remove(id);
    }

    pub fn drop_receiver(&mut self) {
        self.waiting = None;
    }

    pub fn stop(&mut self) {
        self.drop_receiver();
        for cancel in self.cancels.values() {
            let _ = cancel.send(true);
        }
    }

    pub async fn shutdown(&mut self) {
        self.stop();
        while self.jobs.join_next().await.is_some() {}
    }
}

pub(crate) async fn lookup(lease: &Conversation, id: &str) -> anyhow::Result<AppTask> {
    lease
        .task(TaskId::parse(id)?)
        .await?
        .context("Application task not found in this conversation")
}

pub(crate) fn status(task: &AppTask) -> Value {
    json!({"task_id": task.id, "agent": task.target_agent, "status": task.child_state.as_str().to_ascii_lowercase(),
        "delivery_state": task.delivery_state, "result": task.result_summary, "error": task.error_reason})
}

pub(crate) fn label(id: &TaskId, agent: &str) -> String {
    format!("[App Task {} · {agent}]", &id.as_str()[..8])
}

fn truncate(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max.min(text.len()))]
}
