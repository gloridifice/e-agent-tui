use e_server::delegation::{Delegation, PendingInteraction, CONFIRM_PREFIX, QUESTION_PREFIX};
use e_tui::{
    input_page::InputPageSession,
    runtime::state::{ApprovalCard, QuestionBatch, RuntimeState},
};

pub(crate) fn sync_retry_status(delegation: &Delegation, state: &mut RuntimeState) {
    let now = std::time::Instant::now();
    for (id, retrying) in delegation.retry_statuses() {
        state.set_app_task_retrying(id.as_str(), retrying, now);
    }
}

pub(crate) fn sync_interactions(delegation: &Delegation, state: &mut RuntimeState) {
    let ui = &mut state.interaction;
    if let Some(card) = &ui.approval {
        let child = card.id.starts_with(CONFIRM_PREFIX)
            || card
                .review
                .as_ref()
                .is_some_and(|review| review.child_task.is_some());
        if child
            && !delegation.interactions().any(|pending| {
                matches!(pending,
            PendingInteraction::Approval { id, review, .. } if *id == card.id
                && review.as_ref().map(|r| &r.key) == card.review.as_ref().map(|r| &r.key))
            })
        {
            ui.approval = None;
        }
    }
    if let Some(id) = ui
        .question
        .as_deref()
        .filter(|id| id.starts_with(QUESTION_PREFIX))
    {
        if !delegation.interactions().any(|pending| {
            matches!(pending,
            PendingInteraction::Questions { id: pending, .. } if pending == id)
        }) {
            if ui
                .input_page
                .as_ref()
                .and_then(InputPageSession::question_rpc_id)
                == Some(id)
            {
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
    match delegation.interactions().next() {
        Some(PendingInteraction::Approval {
            id,
            label,
            reason,
            review,
        }) => {
            ui.approval = Some(ApprovalCard {
                id: id.clone(),
                tool_name: label.clone(),
                reason: reason.clone(),
                review: review.clone(),
                review_offset: 0,
            });
        }
        Some(PendingInteraction::Questions {
            id,
            session_id,
            questions,
            task,
        }) => {
            let mut batch = QuestionBatch::new(id.clone(), session_id.clone(), questions.clone());
            batch.source_label = Some(format!("App Task {task}"));
            ui.question = Some(id.clone());
            ui.input_page = Some(InputPageSession::question(batch));
        }
        None => {}
    }
}
