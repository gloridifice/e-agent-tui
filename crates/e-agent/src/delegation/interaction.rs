use std::collections::VecDeque;

use e_agent::storage::TaskId;
use e_runtime::{agent::InteractionEvent, AgentRequest, Binding};
use e_tui::{
    input_page::InputPageSession,
    runtime::state::{ApprovalCard, QuestionBatch, RuntimeState},
};

use super::ChildEvent;

const QUESTION_PREFIX: &str = "e-task-question:";
const CONFIRM_PREFIX: &str = "e-task-confirm:";

#[derive(Default)]
pub(super) struct Interactions(VecDeque<(Binding, Pending)>);

enum Pending {
    Approval {
        card: ApprovalCard,
        confirm_id: Option<String>,
    },
    Questions {
        request_id: String,
        batch: QuestionBatch,
    },
}

impl Interactions {
    pub(super) fn observe(&mut self, event: ChildEvent, task: &TaskId) {
        let binding = event.binding;
        match event.interaction {
            InteractionEvent::Approval {
                id,
                label,
                reason,
                review: Some(mut review),
                ..
            } if review.key.binding == binding
                && review.key.request_id == id
                && review.is_reviewable(&label) =>
            {
                review.child_task = Some(task.as_str()[..8].into());
                self.0.push_back((
                    binding,
                    Pending::Approval {
                        card: ApprovalCard {
                            id,
                            tool_name: label,
                            reason,
                            review: Some(review),
                            review_offset: 0,
                        },
                        confirm_id: None,
                    },
                ));
            }
            InteractionEvent::Approval {
                id,
                label,
                reason,
                review: None,
                ..
            } => {
                self.0.push_back((
                    binding,
                    Pending::Approval {
                        card: ApprovalCard {
                            id: format!("{CONFIRM_PREFIX}{}{id}", task.as_str()),
                            tool_name: format!("[App Task {}] {label}", &task.as_str()[..8]),
                            reason,
                            review: None,
                            review_offset: 0,
                        },
                        confirm_id: Some(id),
                    },
                ));
            }
            InteractionEvent::ApprovalWithdrawn { key } => {
                self.0.retain(|(_, pending)| !matches!(pending, Pending::Approval { card, .. } if card.review.as_ref().is_some_and(|review| review.key == key)));
            }
            InteractionEvent::Question {
                request_id,
                session_id,
                questions,
            } => {
                let id = format!("{QUESTION_PREFIX}{}{request_id}", task.as_str());
                let mut batch = QuestionBatch::new(id, session_id, questions);
                batch.source_label = Some(format!("App Task {}", &task.as_str()[..8]));
                self.0
                    .push_back((binding, Pending::Questions { request_id, batch }));
            }
            InteractionEvent::QuestionResolved { request_id, .. } => {
                self.0.retain(|(owner, pending)| *owner != binding || !matches!(pending, Pending::Questions { request_id: native, .. } if *native == request_id));
            }
            _ => {}
        }
    }

    pub(super) fn retire(&mut self, binding: Binding) {
        self.0.retain(|(owner, _)| *owner != binding);
    }

    pub(super) fn take_answer(
        &mut self,
        request: &AgentRequest,
    ) -> Option<(Binding, AgentRequest)> {
        let index = self
            .0
            .iter()
            .position(|(_, pending)| match (pending, request) {
                (Pending::Approval { card, .. }, AgentRequest::DecideApproval { key, .. }) => card
                    .review
                    .as_ref()
                    .is_some_and(|review| &review.key == key),
                (
                    Pending::Approval {
                        card,
                        confirm_id: Some(_),
                    },
                    AgentRequest::ApprovalAnswer { id, .. },
                ) => &card.id == id,
                (
                    Pending::Questions { batch, .. },
                    AgentRequest::AnswerQuestions { request_id, .. }
                    | AgentRequest::CancelQuestions { request_id },
                ) => &batch.rpc_id == request_id,
                _ => false,
            })?;
        let (binding, pending) = self.0.remove(index)?;
        let reply = match (pending, request) {
            (
                Pending::Approval {
                    confirm_id: Some(id),
                    ..
                },
                AgentRequest::ApprovalAnswer { allow, .. },
            ) => AgentRequest::ApprovalAnswer { id, allow: *allow },
            (
                Pending::Questions { request_id, .. },
                AgentRequest::AnswerQuestions { answers, .. },
            ) => AgentRequest::AnswerQuestions {
                request_id,
                answers: answers.clone(),
            },
            (Pending::Questions { request_id, .. }, AgentRequest::CancelQuestions { .. }) => {
                AgentRequest::CancelQuestions { request_id }
            }
            _ => request.clone(),
        };
        Some((binding, reply))
    }

    pub(super) fn sync(&self, state: &mut RuntimeState) {
        let ui = &mut state.interaction;
        if let Some(card) = &ui.approval {
            let child = card.id.starts_with(CONFIRM_PREFIX)
                || card
                    .review
                    .as_ref()
                    .is_some_and(|review| review.child_task.is_some());
            if child && !self.0.iter().any(|(_, pending)| matches!(pending, Pending::Approval { card: open, .. }
                if open.id == card.id && open.review.as_ref().map(|r| &r.key) == card.review.as_ref().map(|r| &r.key))) {
                ui.approval = None;
            }
        }
        if let Some(id) = ui
            .question
            .as_deref()
            .filter(|id| id.starts_with(QUESTION_PREFIX))
        {
            if !self.0.iter().any(|(_, pending)| matches!(pending, Pending::Questions { batch, .. } if batch.rpc_id == id)) {
                if ui.input_page.as_ref().and_then(InputPageSession::question_rpc_id) == Some(id) {
                    ui.input_page = None;
                }
                ui.question = None;
            }
        }
        if ui.approval.is_some()
            || ui.input_page.is_some()
            || state.history_page.is_some()
            || state.mcp.is_some()
        {
            return;
        }
        let ui = &mut state.interaction;
        match self.0.front() {
            Some((_, Pending::Approval { card, .. })) => ui.approval = Some(card.clone()),
            Some((_, Pending::Questions { batch, .. })) => {
                ui.question = Some(batch.rpc_id.clone());
                ui.input_page = Some(InputPageSession::question(batch.clone()));
            }
            None => {}
        }
    }
}
