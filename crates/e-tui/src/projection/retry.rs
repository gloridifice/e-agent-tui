use std::time::{Duration, Instant};

use crate::{
    agent::timeline::{LifecycleOutcome, RetryStep, TimelineFact},
    display::{ActivityRow, ActivityState, DisplayId, RetryWait},
};

pub(super) fn activity_state(outcome: LifecycleOutcome) -> ActivityState {
    match outcome {
        LifecycleOutcome::Success => ActivityState::Success,
        LifecycleOutcome::Failure => ActivityState::Failure,
        LifecycleOutcome::Cancelled => ActivityState::Cancelled,
    }
}

pub fn identity(fact: &TimelineFact) -> Option<DisplayId> {
    match fact {
        TimelineFact::RetryScheduled { id, .. }
        | TimelineFact::RetryStarted { id, .. }
        | TimelineFact::RetryPaused { id, .. }
        | TimelineFact::RetryFinished { id, .. }
        | TimelineFact::RetryProgress { id, .. } => Some(DisplayId::correlated("retry", id)),
        _ => None,
    }
}

pub fn project(
    fact: &TimelineFact,
    existing: Option<&ActivityRow>,
    live: bool,
) -> Option<ActivityRow> {
    use crate::agent::tool::ActivityState as AgentState;
    let id = identity(fact)?;
    let mut row = existing
        .cloned()
        .unwrap_or_else(|| ActivityRow::root(id, ""));
    let retry = row.retry.get_or_insert_default();
    let previous_wait = retry.wait.take();
    retry.live = live;
    retry.paused = false;
    let reason = match fact {
        TimelineFact::RetryScheduled {
            retry: attempt,
            max_retries,
            delay_ms,
            reason,
            step,
            covered_turn_end,
            ..
        } => {
            if live {
                retry.wait = previous_wait
                    .filter(|wait| {
                        retry.attempt == Some(*attempt)
                            && matches!(wait, RetryWait::Until { delay, .. } if delay_ms.is_none_or(|ms| ms == *delay))
                    })
                    .or_else(|| {
                        let delay = (*delay_ms)?;
                        let deadline = Instant::now().checked_add(Duration::from_millis(delay))?;
                        Some(RetryWait::Until { deadline, delay })
                    });
            }
            retry.attempt = Some(*attempt);
            retry.maximum = max_retries.or(retry.maximum);
            retry.step = step.or(retry.step);
            retry.covered_turn_end = *covered_turn_end;
            row.state = ActivityState::Waiting;
            reason
        }
        TimelineFact::RetryStarted {
            retry: attempt,
            step,
            reason,
            ..
        } => {
            retry.attempt = Some(*attempt);
            retry.step = step.or(retry.step);
            row.state = ActivityState::Running;
            reason
        }
        TimelineFact::RetryPaused { reason, .. } => {
            retry.paused = true;
            row.state = ActivityState::Running;
            reason
        }
        TimelineFact::RetryFinished {
            outcome,
            reason,
            covered_turn_end,
            ..
        } => {
            row.state = activity_state(*outcome);
            retry.covered_turn_end = *covered_turn_end;
            reason
        }
        TimelineFact::RetryProgress {
            state,
            retry: attempt,
            max_retries,
            remaining_secs,
            reason,
            covered_turn_end,
            ..
        } => {
            if retry.attempt != Some(*attempt) {
                retry.covered_turn_end = None;
            }
            retry.attempt = Some(*attempt);
            retry.maximum = Some(*max_retries);
            if live && *state == AgentState::Waiting {
                retry.wait = remaining_secs.map(RetryWait::Seconds);
            }
            retry.covered_turn_end = covered_turn_end.or(retry.covered_turn_end);
            row.state = match state {
                AgentState::Waiting => ActivityState::Waiting,
                AgentState::Running => ActivityState::Running,
                AgentState::Success => ActivityState::Success,
                AgentState::Failure => ActivityState::Failure,
                AgentState::Cancelled => ActivityState::Cancelled,
            };
            reason
        }
        _ => return None,
    };
    if let Some(reason) = reason {
        row.summary.clone_from(reason);
    }
    Some(row)
}

pub fn step(row: &ActivityRow) -> Option<RetryStep> {
    row.retry.as_ref()?.step
}

/// The newest page owns state; the earlier page can still supply metadata and position.
pub fn merge_history(older: &ActivityRow, newer: &mut ActivityRow) {
    let (Some(older_retry), Some(newer_retry)) = (&older.retry, &mut newer.retry) else {
        return;
    };
    newer_retry.attempt = newer_retry.attempt.or(older_retry.attempt);
    newer_retry.maximum = newer_retry.maximum.or(older_retry.maximum);
    newer_retry.step = newer_retry.step.or(older_retry.step);
    if newer.summary.is_empty() {
        newer.summary.clone_from(&older.summary);
    }
}
