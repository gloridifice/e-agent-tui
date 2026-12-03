use crate::{
    agent::timeline::{retry_reason, RetryStep, TimelineFact},
    display::{ActivityRow, ActivityState, DisplayId, DisplayItem, DisplayTone},
    projection::retry,
};

use super::RuntimeState;

impl RuntimeState {
    pub(super) fn reduce_retry(&mut self, fact: &TimelineFact) -> bool {
        let Some(id) = retry::identity(fact) else {
            return false;
        };
        let existing = self.transcript.get(&id).and_then(|node| match &node.item {
            DisplayItem::Activity(row) => Some(row),
            _ => None,
        });
        let Some(mut row) = retry::project(fact, existing, !self.replaying) else {
            return false;
        };
        if let Some(position) = retry::step(&row).filter(|_| row.state.is_active()) {
            self.pause_step_retries(|other| other.id != id && retry::step(other) == Some(position));
        }
        if row.animating() && !self.transcript.nodes().iter().any(|node| {
            matches!(&node.item, DisplayItem::Activity(row) if row.retry.is_some() && row.animating())
        }) {
            self.render.retry_frame = 0;
        }
        if self.replay_newer_display_ids.is_empty()
            && matches!(
                fact,
                TimelineFact::RetryScheduled {
                    covered_turn_end: Some(_),
                    ..
                } | TimelineFact::RetryProgress {
                    covered_turn_end: Some(_),
                    ..
                } | TimelineFact::RetryFinished {
                    covered_turn_end: Some(_),
                    ..
                }
            )
        {
            self.absorb_retry_error(&mut row);
        }
        self.upsert_activity(row);
        true
    }

    pub(super) fn resolve_step_retry(&mut self, turn: Option<u64>, step: Option<u64>) {
        let Some((turn, step)) = turn.zip(step) else {
            return;
        };
        let Some(mut row) = self.step_retry(|scope| scope == RetryStep { turn, step }) else {
            return;
        };
        row.state = ActivityState::Success;
        row.retry.as_mut().expect("step retry").wait = None;
        self.upsert_activity(row);
    }

    pub(super) fn begin_retry_step(&mut self, position: Option<RetryStep>) {
        self.pause_step_retries(|row| retry::step(row) != position);
    }

    pub(super) fn resolve_step_retry_at_turn_end(&mut self, fact: &TimelineFact) -> bool {
        let TimelineFact::TurnEnd {
            reason,
            error_message,
            error_code,
        } = fact
        else {
            return false;
        };
        let Some(mut row) = self.step_retry(|_| true) else {
            return false;
        };
        let presentation = row.retry.as_mut().expect("step retry");
        presentation.wait = None;
        let mut owns_error = false;
        match reason.as_deref() {
            Some("error") => {
                row.state = ActivityState::Failure;
                let error = retry_reason(error_message.as_deref());
                // The enclosing turn can fail for a different reason than the model retry.
                if let Some(error) = error.filter(|error| error == &row.summary) {
                    owns_error = true;
                    if let Some(code) = retry_reason(error_code.as_deref()) {
                        row.summary = format!("{error} ({code})");
                    }
                }
            }
            Some("aborted" | "interrupted" | "cancelled") => {
                row.state = ActivityState::Cancelled;
            }
            Some("completed" | "max-tokens") => row.state = ActivityState::Success,
            _ => presentation.paused = true,
        }
        self.upsert_activity(row);
        owns_error
    }

    /// Retire pending animation without inferring the provider's final outcome.
    pub fn stop_retry_activities(&mut self) {
        let rows: Vec<_> = self
            .transcript
            .nodes()
            .iter()
            .filter_map(|node| match &node.item {
                DisplayItem::Activity(row) if row.retry.is_some() && row.animating() => {
                    Some(row.clone())
                }
                _ => None,
            })
            .collect();
        for mut row in rows {
            let retry = row.retry.as_mut().expect("retry activity");
            retry.live = false;
            retry.wait = None;
            self.upsert_activity(row);
        }
    }

    fn step_retry(&self, matches: impl Fn(RetryStep) -> bool) -> Option<ActivityRow> {
        self.transcript.nodes().iter().rev().find_map(|node| {
            let DisplayItem::Activity(row) = &node.item else {
                return None;
            };
            let scope = retry::step(row)?;
            let retry = row.retry.as_ref()?;
            (row.state.is_active()
                && !retry.paused
                && (self.replaying || retry.live)
                && matches(scope))
            .then(|| row.clone())
        })
    }

    fn pause_step_retries(&mut self, matches: impl Fn(&ActivityRow) -> bool) {
        while let Some(mut row) = self.transcript.nodes().iter().rev().find_map(|node| {
            let DisplayItem::Activity(row) = &node.item else {
                return None;
            };
            let retry = row.retry.as_ref()?;
            (retry.step.is_some() && row.state.is_active() && !retry.paused && matches(row))
                .then(|| row.clone())
        }) {
            let retry = row.retry.as_mut().expect("step retry");
            retry.paused = true;
            retry.wait = None;
            self.upsert_activity(row);
        }
    }

    pub(super) fn reconcile_retry_errors(&mut self) {
        let ids: Vec<_> = self
            .transcript
            .nodes()
            .iter()
            .filter_map(|node| match &node.item {
                DisplayItem::Activity(row) if row.retry.as_ref()?.covered_turn_end.is_some() => {
                    Some(row.id.clone())
                }
                _ => None,
            })
            .collect();
        for id in ids.into_iter().rev() {
            let Some(DisplayItem::Activity(row)) = self.transcript.get(&id).map(|node| &node.item)
            else {
                continue;
            };
            let mut row = row.clone();
            let previous = row.summary.clone();
            self.absorb_retry_error(&mut row);
            if row.summary != previous {
                self.upsert_activity(row);
            }
        }
    }

    fn absorb_retry_error(&mut self, owner: &mut ActivityRow) {
        let Some(sequence) = owner
            .retry
            .as_ref()
            .and_then(|retry| retry.covered_turn_end)
        else {
            return;
        };
        if !owner.state.is_active() && owner.state != ActivityState::Failure {
            return;
        }
        let id = DisplayId::event(sequence, "turn-outcome");
        if let Some(index) = self.transcript.position(&id) {
            let duplicate = self.transcript.get(&id).is_some_and(|node| {
                let DisplayItem::Block(block) = &node.item else {
                    return false;
                };
                if block.tone != DisplayTone::Error {
                    return false;
                }
                let Some(error) = retry_reason(Some(&block.content)) else {
                    return false;
                };
                if owner.summary.is_empty() {
                    owner.summary = error;
                    true
                } else {
                    owner.summary == error
                }
            });
            if duplicate {
                self.projector.remove_display_index(index);
                if let Some(unit) = self.transcript.remove(index).and_then(|node| node.unit()) {
                    self.render.units.remove(&unit);
                }
                self.render.transcript_cache.invalidate();
            }
        }
        if owner.summary.is_empty() {
            return;
        }
        let prior = self
            .transcript
            .nodes()
            .iter()
            .find_map(|node| match &node.item {
                DisplayItem::Activity(row)
                    if row.id != owner.id
                        && row.state == ActivityState::Failure
                        && row.summary == owner.summary
                        && row.retry.as_ref()?.covered_turn_end == Some(sequence) =>
                {
                    Some(row.clone())
                }
                _ => None,
            });
        if let Some(mut prior) = prior {
            prior.summary.clear();
            self.upsert_activity(prior);
        }
    }
}
