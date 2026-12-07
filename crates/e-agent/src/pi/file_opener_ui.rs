use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use crossterm::event::{Event, MouseButton, MouseEventKind};
use e_tui::file_links::{Decision, FileOpenerAction, Prompt, PromptHits};
use ratatui::layout::Rect;

use super::{Config, Conversation, RuntimeState};
use crate::file_opener::{self, Completion, LocalFile, Opened, Request, Worker};

#[derive(PartialEq, Eq)]
struct ExecutionIdentity {
    local: Option<(e_agent::storage::ConversationId, std::path::PathBuf)>,
    native: Option<String>,
    cwd: Option<String>,
    draft: bool,
}

impl ExecutionIdentity {
    fn capture(slot: &Conversation) -> Self {
        let state = slot.state.lock().unwrap();
        Self {
            local: slot
                .local
                .as_ref()
                .map(|local| (local.lease.id().clone(), local.cwd.clone())),
            native: state.session.session_id.clone(),
            cwd: state.session.session_cwd.clone(),
            draft: state.session.new_conversation.is_some(),
        }
    }
}

struct Origin {
    state: Weak<Mutex<RuntimeState>>,
    execution: Option<ExecutionIdentity>,
}

impl Origin {
    fn capture(slot: &Conversation, track_execution: bool) -> Self {
        Self {
            state: Arc::downgrade(&slot.state),
            execution: track_execution.then(|| ExecutionIdentity::capture(slot)),
        }
    }

    fn slot<'a>(&self, conversations: &'a [Conversation]) -> Option<&'a Conversation> {
        let state = self.state.upgrade()?;
        conversations.iter().find(|slot| {
            Arc::ptr_eq(&slot.state, &state)
                && self
                    .execution
                    .as_ref()
                    .is_none_or(|execution| *execution == ExecutionIdentity::capture(slot))
        })
    }
}

struct Modal {
    origin: Origin,
    prompt: Prompt,
    file: Option<LocalFile>,
    hits: PromptHits,
    pressed: Option<(Rect, Decision)>,
}

impl Modal {
    fn new(origin: Origin, prompt: Prompt, file: Option<LocalFile>) -> Self {
        Self {
            origin,
            prompt,
            file,
            hits: PromptHits::default(),
            pressed: None,
        }
    }

    fn decision(&mut self, event: Event, config: &Config) -> Option<Decision> {
        match event {
            Event::Key(key) => {
                self.pressed = None;
                self.prompt.key(key, &config.key_mapping)
            }
            Event::Mouse(mouse) => {
                match mouse.kind {
                    MouseEventKind::Down(MouseButton::Left) => {
                        self.pressed = self.hits.hit(mouse.column, mouse.row);
                    }
                    MouseEventKind::Up(MouseButton::Left) => {
                        let pressed = self.pressed.take()?;
                        return (self.hits.hit(mouse.column, mouse.row) == Some(pressed))
                            .then_some(pressed.1);
                    }
                    MouseEventKind::Moved => {}
                    _ => self.pressed = None,
                }
                None
            }
            Event::Resize(..) | Event::FocusLost => {
                self.hits = PromptHits::default();
                self.pressed = None;
                None
            }
            _ => None,
        }
    }
}

#[derive(Default)]
pub(super) struct FileOpenerUi {
    worker: Option<Worker>,
    inflight: Option<Option<Origin>>,
    after_refresh: Option<(Request, Origin)>,
    modal: Option<Modal>,
    count: usize,
    refresh: Option<Instant>,
}

impl FileOpenerUi {
    pub fn start(config: &Config) -> Self {
        let worker = if file_opener::inside_herdr()
            && config
                .file_opener
                .routes()
                .is_ok_and(|routes| routes.enabled && routes.prewarm)
        {
            Worker::start_with_prewarm(true).ok()
        } else {
            None
        };
        Self {
            worker,
            ..Self::default()
        }
    }

    pub fn action(&mut self, action: FileOpenerAction, slot: &Conversation, config: &Config) {
        match action {
            FileOpenerAction::Open { destination, cwd } => {
                let origin = Origin::capture(slot, true);
                let cwd = slot
                    .local
                    .as_ref()
                    .filter(|local| cwd.is_empty() || local.cwd.to_string_lossy() == cwd)
                    .map_or_else(|| cwd.into(), |local| local.cwd.clone());
                let request = Request::Open {
                    destination,
                    cwd,
                    config: config.file_opener.clone(),
                };
                if let Err(error) = self.submit(request, Some(origin)) {
                    slot.error(error);
                }
            }
            FileOpenerAction::ClosePrompt
                if self.count != 0
                    && !matches!(self.inflight, Some(Some(_)))
                    && self.after_refresh.is_none() =>
            {
                self.modal = Some(Modal::new(
                    Origin::capture(slot, false),
                    Prompt::Close { count: self.count },
                    None,
                ));
            }
            FileOpenerAction::ClosePrompt => {}
        }
    }

    pub fn prompt(&self) -> Option<Prompt> {
        self.modal.as_ref().map(|modal| modal.prompt)
    }

    pub fn present(&mut self, hits: Option<PromptHits>) {
        if let Some(modal) = &mut self.modal {
            if hits.is_none() {
                modal.pressed = None;
            }
            modal.hits = hits.unwrap_or_default();
        }
    }

    pub fn validate_origin(&mut self, conversations: &[Conversation]) -> bool {
        if self
            .modal
            .as_ref()
            .is_some_and(|modal| modal.origin.slot(conversations).is_none())
        {
            self.modal = None;
            return false;
        }
        self.modal.is_some()
    }

    pub fn event(&mut self, event: Event, conversations: &[Conversation], config: &Config) {
        let Some(decision) = self
            .modal
            .as_mut()
            .and_then(|modal| modal.decision(event, config))
        else {
            return;
        };
        let Modal { origin, file, .. } = self.modal.take().expect("decision requires open modal");
        let Some(slot) = origin.slot(conversations) else {
            return;
        };
        let request = match decision {
            Decision::Cancel => return,
            Decision::Close => Request::Close,
            Decision::Editor(editor) => Request::Choose {
                editor,
                file: file.expect("editor choice requires a pending file"),
                config_path: crate::pi::config::config_path(),
            },
        };
        if let Err(error) = self.submit(request, Some(origin)) {
            slot.error(error);
        }
    }

    fn submit(&mut self, request: Request, origin: Option<Origin>) -> Result<(), String> {
        if self.inflight.is_some() {
            if matches!(self.inflight, Some(None)) && self.after_refresh.is_none() {
                if let Some(origin) = origin {
                    self.after_refresh = Some((request, origin));
                    return Ok(());
                }
            }
            return Err("File opener is busy; try again shortly".into());
        }
        if self.worker.is_none() {
            self.worker = Some(
                Worker::start().map_err(|error| format!("Start file opener worker: {error}"))?,
            );
        }
        if !self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.request(request))
        {
            self.worker = None;
            return Err("File opener worker is unavailable".into());
        }
        self.inflight = Some(origin);
        Ok(())
    }

    pub async fn next(&mut self) -> Option<Completion> {
        if self.inflight.is_some() {
            if let Some(worker) = &mut self.worker {
                return worker.next().await;
            }
        }
        std::future::pending().await
    }

    pub fn finish(
        &mut self,
        completion: Option<Completion>,
        conversations: &[Conversation],
        config: &mut Config,
    ) {
        let origin = self.inflight.take().flatten();
        let slot = origin
            .as_ref()
            .and_then(|origin| origin.slot(conversations));
        if file_opener::inside_herdr() {
            self.refresh = Some(Instant::now() + Duration::from_secs(3));
        }
        let Some(Completion {
            result,
            saved,
            count,
        }) = completion
        else {
            if let Some((_, pending)) = self.after_refresh.take() {
                if let Some(slot) = pending.slot(conversations) {
                    slot.error("File opener worker stopped");
                }
            }
            self.worker = None;
            self.refresh = None;
            self.count = 0;
            if let Some(slot) = slot {
                slot.error("File opener worker stopped");
            }
            return;
        };
        self.count = count;
        if let Some(saved) = saved {
            config.file_opener = saved.clone();
            for slot in conversations {
                slot.state.lock().unwrap().config.file_opener = saved.clone();
            }
        }
        match result {
            Ok(Opened::ChooseEditor(file)) if slot.is_some() => {
                self.modal = Some(Modal::new(
                    origin.expect("picker has an origin"),
                    Prompt::editor(),
                    Some(file),
                ));
            }
            Err(error) => {
                if let Some(slot) = slot {
                    slot.error(format!("File opener: {error:#}"));
                }
            }
            _ => {}
        }
        if let Some((request, origin)) = self.after_refresh.take() {
            if let Some(slot) = origin.slot(conversations) {
                if let Err(error) = self.submit(request, Some(origin)) {
                    slot.error(error);
                }
            }
        }
    }

    pub fn refresh_deadline(&self) -> Option<Instant> {
        if self.inflight.is_none() && self.modal.is_none() {
            self.refresh
        } else {
            None
        }
    }

    pub fn refresh(&mut self) {
        self.refresh = None;
        let _ = self.submit(Request::Count, None);
    }

    pub fn count(&self) -> usize {
        self.count
    }
}
