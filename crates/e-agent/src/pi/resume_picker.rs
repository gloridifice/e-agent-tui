use super::*;
use e_agent::storage::{ConversationId, Store};

impl Conversation {
    pub(super) fn sync_resume_picker(&mut self, store: &Store, state_dir: Option<&Path>) {
        let local = self.local.as_ref().expect("initialized conversation");
        resume_picker::Picker::sync(&mut self.resume_picker, &self.state, state_dir, || {
            (
                local.id().clone(),
                local.cwd.clone(),
                resume_picker::Source::Workspace {
                    store: store.clone(),
                    project: local.checkout.as_ref().map(|c| c.project.clone()),
                },
            )
        });
    }

    pub(super) fn apply_resume_picker(&self, generation: u64, update: resume_picker::Update) {
        resume_picker::Picker::apply(&self.state, generation, update);
    }

    pub(super) async fn reopen_from_picker(
        &mut self,
        target: &str,
        store: &Store,
        config: &Config,
        side_pending: bool,
    ) -> anyhow::Result<Option<Self>> {
        let id = ConversationId::parse(target)?;
        if &id == self.local().id() {
            return Ok(None);
        }
        {
            let state = self.state.lock().unwrap();
            anyhow::ensure!(
                !side_pending
                    && !state.starting_backend
                    && !state.awaiting_first_admission
                    && state.first_send.is_none()
                    && !state.session.working
                    && !state.is_compacting()
                    && !state.has_active_command()
                    && !state.session.interrupt_pending
                    && state.session.macro_execution.is_none()
                    && state.shell.active.is_none()
                    && state.pending_submissions.is_empty()
                    && state.interaction.queue.is_empty()
                    && state.interaction.approval.is_none()
                    && state.interaction.question.is_none()
                    && self.candidate.is_none(),
                "Wait for current work to settle before reopening a conversation"
            );
        }
        self.task_switch_barrier().await?;
        if self.worker.is_some() && !self.failed {
            self.idle_source_barrier(side_pending)?;
        } else {
            self.local().ensure_no_unsettled_input(
                "Unsettled native delivery blocks reopening; inspect `e history pending <e-id>` after closing",
            ).await?;
        }
        let local =
            LocalConversation::open(store, Some(id), Default::default(), BackendId::Pi).await?;
        let mut replacement = Self::open(self.id, local, config, true)?;
        replacement.saved_preview_width = self.saved_preview_width;
        self.checkpoint().await?;
        Ok(Some(replacement))
    }
}
