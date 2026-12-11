use std::time::Duration;

use e_runtime::{
    agent::{InteractionEvent, TimelineEvent, TimelineFact},
    AgentEvent, BackendId, OperationId, PromptInput,
};
use tokio::time::Instant;

use crate::storage::{Conversation, TaskDeliveryState, TaskId};

use super::{result_prompt, Parent};

pub struct NativeDelivery {
    id: TaskId,
    operation: Option<OperationId>,
    completed: bool,
    pub deadline: Instant,
}

impl NativeDelivery {
    pub async fn begin(
        lease: &Conversation,
        owner: &Parent,
        managed: bool,
    ) -> anyhow::Result<Option<(Self, PromptInput)>> {
        let Some(task) = lease
            .pending_task_result(owner.binding.clone(), owner.epoch as i64)
            .await?
        else {
            return Ok(None);
        };
        let prompt = PromptInput::text(result_prompt(&task, managed));
        lease
            .transition_task_delivery(
                task.id.clone(),
                TaskDeliveryState::Pending,
                TaskDeliveryState::Delivered,
            )
            .await?;
        Ok(Some((
            Self {
                id: task.id,
                operation: None,
                completed: false,
                deadline: Instant::now() + Duration::from_secs(15 * 60),
            },
            prompt,
        )))
    }

    pub fn dispatched(&mut self, operation: OperationId) {
        self.operation = Some(operation);
    }

    pub fn owns(&self, operation: Option<OperationId>) -> bool {
        operation.is_some() && self.operation == operation
    }

    pub fn observe(
        &mut self,
        backend: BackendId,
        operation: Option<OperationId>,
        event: &AgentEvent,
        transcript_settled: bool,
    ) -> Option<bool> {
        if !self.owns(operation) {
            return None;
        }
        match event {
            AgentEvent::Timeline(TimelineEvent::Append(record)) => {
                if let TimelineFact::TurnEnd {
                    reason,
                    error_message,
                    error_code,
                } = &record.fact
                {
                    self.completed = error_message.is_none()
                        && error_code.is_none()
                        && matches!(
                            (backend, reason.as_deref()),
                            (BackendId::Codex, Some("completed"))
                                | (BackendId::Antigravity | BackendId::Dsh, Some("end_turn"))
                        );
                }
            }
            AgentEvent::Interaction(InteractionEvent::PromptSettlement { confirmed, .. }) => {
                return Some(*confirmed && self.completed && transcript_settled);
            }
            _ => {}
        }
        None
    }

    pub async fn finish(self, lease: &Conversation, consumed: bool) -> anyhow::Result<()> {
        let state = if consumed {
            TaskDeliveryState::Consumed
        } else {
            TaskDeliveryState::Unreconciled
        };
        lease
            .transition_task_delivery(self.id, TaskDeliveryState::Delivered, state)
            .await?;
        Ok(())
    }
}
