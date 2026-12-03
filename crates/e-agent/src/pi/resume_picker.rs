use super::*;
use e_agent::storage::{ConversationId, Store};
use e_tui::{agent::SessionSummary, input_page::InputPage};
use std::time::{Duration, UNIX_EPOCH};

impl Conversation {
    pub(super) async fn load_resume_picker(&self, store: &Store) -> bool {
        let requested = matches!(
            self.state.lock().unwrap().interaction.input_page.as_ref().map(|s| &s.page),
            Some(InputPage::Resume(page)) if page.needs_application_list()
        );
        if !requested {
            return false;
        }
        let list = store.recent().await.map(|rows| {
            rows.into_iter()
                .map(|row| SessionSummary {
                    id: row.id.as_str().into(),
                    title: format!(
                        "{}  {} · {}",
                        &row.id.as_str()[..8],
                        row.title,
                        row.workspace
                    )
                    .chars()
                    .map(|ch| if ch.is_control() { ' ' } else { ch })
                    .collect(),
                    live: &row.id == self.local().lease.id(),
                    created_at: 0,
                    modified_at: row.activity_unix_ms.and_then(|ms| {
                        let elapsed = Duration::from_millis(ms.try_into().ok()?);
                        UNIX_EPOCH.checked_add(elapsed)
                    }),
                })
                .collect()
        });
        if let Some(page) = self.state.lock().unwrap().interaction.input_page.as_mut() {
            if let InputPage::Resume(page) = &mut page.page {
                page.apply_application_list(list.map_err(|err| err.to_string()));
            }
        }
        true
    }

    pub(super) async fn reopen_from_picker(
        &mut self,
        target: &str,
        store: &Store,
        config: &Config,
        side_pending: bool,
    ) -> anyhow::Result<Option<Self>> {
        let id = ConversationId::parse(target)?;
        if &id == self.local().lease.id() {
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
            anyhow::ensure!(
                self.local().lease.unsettled(None).await?.is_empty(),
                "Unsettled native delivery blocks reopening; inspect `eagent history pending <e-id>` after closing"
            );
        }
        let local =
            LocalConversation::open(store, Some(id), Default::default(), BackendId::Pi).await?;
        let mut replacement = Self::open(self.id, local, config, true)?;
        replacement.saved_preview_width = self.saved_preview_width;
        self.checkpoint().await?;
        Ok(Some(replacement))
    }
}
