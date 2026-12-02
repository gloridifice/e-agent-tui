use super::*;
use crate::local_conversation::LocalConversation;
use crossterm::event::{Event, KeyCode, KeyEventKind, MouseButton, MouseEventKind};
use e_runtime::{AgentEvent, AgentRequest, BackendId, PromptInput};
use e_tui::runtime::sessions::{
    SessionId, SidePreparationResult, SideSessionCommand, SideSessionKind, SideSessionSeed,
};
use e_tui::runtime::AgentRequestPort;
use e_tui::viewport::{ConversationSplit, ConversationViewport};
use ratatui::layout::Rect;

struct Settings<'a> {
    config: &'a mut Config,
    themes: &'a mut Vec<ThemeFile>,
    theme: &'a mut e_tui::Theme,
}

struct PreviewRestore {
    width: e_tui::config::PaneWidthPercent,
    fullscreen: bool,
}

enum Worker {
    Pi(SessionWorker),
    Native(e_runtime::RuntimeHandle),
}

impl Worker {
    fn requests(&self) -> tokio::sync::mpsc::Sender<e_runtime::CommandEnvelope> {
        match self {
            Self::Pi(worker) => worker.requests(),
            Self::Native(worker) => worker.command_sender(),
        }
    }

    fn request_shutdown(&self) {
        match self {
            Self::Pi(worker) => worker.request_shutdown(),
            Self::Native(worker) => worker.request_shutdown(),
        }
    }

    async fn shutdown(&mut self) -> Result<(), e_runtime::RuntimeError> {
        match self {
            Self::Pi(worker) => worker.shutdown().await,
            Self::Native(worker) => worker.shutdown().await,
        }
    }

    fn prepare_side(&self, creation: e_runtime::side::SideCreation) -> Result<(), String> {
        match self {
            Self::Pi(worker) => worker.prepare_side(creation),
            Self::Native(_) => Err("This backend does not support side sessions".into()),
        }
    }

    fn cancel_side(&self, creation: e_runtime::side::SideCreation) {
        if let Self::Pi(worker) = self {
            worker.cancel_side(creation);
        }
    }

    async fn recv(&mut self) -> Inbound {
        match self {
            Self::Pi(worker) => Inbound::Worker(worker.recv().await),
            Self::Native(worker) => Inbound::Native(
                worker
                    .recv()
                    .await
                    .filter(|event| event.binding == worker.binding()),
            ),
        }
    }
}

struct FirstAdmission {
    prompt: PromptInput,
    operation: e_runtime::OperationId,
}

struct Conversation {
    id: SessionId,
    state: Arc<std::sync::Mutex<RuntimeState>>,
    worker: Option<Worker>,
    frontend: e_tui::FrontendKind,
    startup: Vec<AgentEvent>,
    continuation: Option<e_runtime::NativeContinuation>,
    local: LocalConversation,
    first_send: Option<PromptInput>,
    first_admission: Option<FirstAdmission>,
    model_aliases: Option<config::ModelAliasSnapshot>,
    command_port: super::super::command_port::CommandPort,
    ports: AppRuntimePorts,
    presentation: e_tui::ui::Presentation,
    availability: Option<e_pi::Availability>,
    spinner: Option<Instant>,
    ready: bool,
    failed: bool,
    failure: Option<String>,
    editor: Option<String>,
    artifact: Option<e_pi::side::PreparedSideFile>,
    pending_config: Option<Config>,
    saved_preview_width: Option<e_tui::config::PaneWidthPercent>,
}

impl Conversation {
    fn open(
        id: SessionId,
        mut local: LocalConversation,
        config: &Config,
        detached: bool,
    ) -> anyhow::Result<Self> {
        let mut state = RuntimeState::default();
        state.tui.config = config.clone();
        state.tui.interaction = e_tui::InteractionModel::new(config);
        local.hydrate(&mut state, detached)?;
        let frontend = state.frontend;
        if let Some(error) = &config.key_mapping_error {
            state.push_error_message(error.clone());
        }
        let mut ports = AppRuntimePorts {
            paste_files: crate::composer_artifacts::ComposerArtifacts::new(local.lease.clone()),
            frontend,
            history: Arc::new(std::sync::Mutex::new(HistoryRecorder::Unavailable)),
            shell: Default::default(),
        };
        ports.set_frontend(frontend, &mut state)?;
        state.shell.name = ports.shell.name();
        Ok(Self {
            id,
            state: Arc::new(std::sync::Mutex::new(state)),
            command_port: super::super::command_port::CommandPort::detached(),
            worker: None,
            frontend,
            startup: Vec::new(),
            continuation: None,
            local,
            first_send: None,
            first_admission: None,
            model_aliases: None,
            ports,
            presentation: Default::default(),
            availability: None,
            spinner: None,
            ready: false,
            failed: false,
            failure: None,
            editor: None,
            artifact: None,
            pending_config: None,
            saved_preview_width: None,
        })
    }

    async fn start(
        &mut self,
        options: &LaunchOptions,
        config: &Config,
        backend: BackendId,
        seed: Option<SideSessionSeed>,
    ) -> anyhow::Result<()> {
        use e_runtime::{Binding, LaunchRequest, RuntimeFactory};
        let binding = Binding {
            instance: self.id.0,
            epoch: 1,
        };
        let worker = match backend {
            BackendId::Pi => {
                let mut launch = options.pi.clone();
                launch.cwd = self.local.cwd.clone();
                launch.session = seed.as_ref().and_then(|seed| seed.session_id.clone());
                launch.session_dir = Some(self.local.lease.pi_session_dir().await?);
                let aliases = config::ModelAliasSnapshot::new(config)
                    .await
                    .context("prepare subagent model aliases")?;
                launch.model_aliases_file = Some(aliases.path().to_owned());
                self.model_aliases = Some(aliases);
                self.editor = seed.as_ref().map(|seed| seed.editor_text.clone());
                let history = Arc::clone(&self.ports.history);
                Worker::Pi(SessionWorker::start_seeded(
                    self.id,
                    launch,
                    Some(config::config_dir().join("compaction-model.json")),
                    move |event| history.lock().unwrap().project(event),
                    config.error_auto_retry,
                    seed,
                ))
            }
            BackendId::Dsh => {
                let factory = e_dsh::runtime::DshFactory::new(
                    options.dsh_url.clone(),
                    config.default_mode.clone(),
                    crate::dsh::wire_frame_limit(
                        std::env::var("DSHE_LEGACY_MAX_FRAME_MB").ok().as_deref(),
                    ),
                );
                Worker::Native(factory.open(LaunchRequest {
                    binding,
                    cwd: self.local.cwd.clone(),
                    continuation: None,
                    initial_route: None,
                    policy: Default::default(),
                    host_tools: Vec::new(),
                })?)
            }
            _ => {
                let mut launch = options
                    .native
                    .clone()
                    .filter(|launch| launch.backend == backend)
                    .unwrap_or_else(|| {
                        crate::backends::NativeLaunch::defaults(backend, self.local.cwd.clone())
                    });
                launch.cwd = self.local.cwd.clone();
                Worker::Native(launch.open(binding)?)
            }
        };
        self.worker = Some(worker);
        Ok(())
    }

    async fn activate_if_requested(&mut self, options: &LaunchOptions, config: &Config) {
        let (backend, prompt) = {
            let mut state = self.state.lock().unwrap();
            (state.pending_backend, state.first_send.take())
        };
        let (Some(backend), Some(prompt)) = (backend, prompt) else {
            return;
        };
        if self.failed {
            self.error("Agent startup failed. Reopen this e conversation to retry; your draft was not sent.");
            return;
        }
        if self.worker.is_some() {
            return;
        }
        if let Err(error) = self.local.qualify(&prompt) {
            self.error(error.to_string());
            return;
        }
        if let Err(error) = self.local.checkpoint(&self.state).await {
            self.error(format!("Could not save the first draft: {error}"));
            return;
        }
        self.state.lock().unwrap().starting_backend = true;
        self.state
            .lock()
            .unwrap()
            .push_system_message(format!("Starting {}…", backend.name()));
        match self.start(options, config, backend, None).await {
            Ok(()) => self.first_send = Some(prompt),
            Err(error) => {
                self.state.lock().unwrap().starting_backend = false;
                self.error(format!("Agent not started; draft retained: {error}"));
            }
        }
    }

    async fn effects(
        &mut self,
        mut actions: Vec<e_tui::UiAction>,
        scheduler: &mut FrameScheduler,
    ) -> e_tui::runtime::EffectExecution {
        if self.state.lock().unwrap().frontend != self.frontend {
            let mut state = self.state.lock().unwrap();
            self.frontend = state.frontend;
            if let Err(error) = self.ports.set_frontend(self.frontend, &mut state) {
                state.push_error_message(error.to_string());
            }
        }
        if actions
            .iter()
            .any(|action| matches!(action, e_tui::UiAction::Agent(AgentRequest::History { .. })))
        {
            actions.retain(|action| {
                !matches!(action, e_tui::UiAction::Agent(AgentRequest::History { .. }))
            });
            self.local.page(&self.state).await;
        }
        for action in &mut actions {
            if let e_tui::UiAction::PersistConfig(config) = action {
                self.pending_config = Some(config.clone());
                if let Some(width) = self.saved_preview_width {
                    config.message_pane_percent = width;
                }
            }
        }
        let mut execution =
            execute_ui_actions(actions, &mut self.command_port, scheduler, &mut self.ports).await;
        if let Some(rejection) = self.command_port.take_rejection() {
            execution.fatal = None;
            if let Some(prompt) = rejection.draft {
                self.restore_rejected_prompt(prompt);
            }
            let mut interaction = std::mem::take(&mut self.state.lock().unwrap().interaction);
            RuntimeController::apply_agent(
                e_runtime::AgentEvent::Interaction(e_runtime::agent::InteractionEvent::Error {
                    code: rejection.code.into(),
                    message: rejection.message,
                })
                .into(),
                &self.state,
                &mut RuntimeUiState {
                    scroll: &mut interaction.scroll,
                    input: &mut interaction.input,
                    input_page: &mut interaction.input_page,
                    approval: &mut interaction.approval,
                    question: &mut interaction.question,
                    queue: &mut interaction.queue,
                },
            );
            self.state.lock().unwrap().interaction = interaction;
            scheduler.request(DirtyReason::Content, Instant::now());
        }
        execution
    }

    fn restore_rejected_prompt(&self, prompt: e_runtime::PromptInput) {
        let mut state = self.state.lock().unwrap();
        let interaction = &mut state.interaction;
        if interaction.input.buf.is_empty()
            && interaction.input.search.is_none()
            && interaction.input_page.is_none()
        {
            interaction.input.restore_prompt(prompt);
            interaction.input.multiline |= interaction.input.buf.contains('\n');
        } else {
            use e_tui::interaction::{PendingPrompt, PromptDelivery};
            interaction
                .queue
                .retain_failed(PendingPrompt::new(prompt, PromptDelivery::AfterTurn));
        }
    }

    async fn agent(
        &mut self,
        event: e_tui::AgentEvent,
        scheduler: &mut FrameScheduler,
    ) -> Result<bool, String> {
        let mut interaction = std::mem::take(&mut self.state.lock().unwrap().interaction);
        let actions = RuntimeController::apply_agent(
            event,
            &self.state,
            &mut RuntimeUiState {
                scroll: &mut interaction.scroll,
                input: &mut interaction.input,
                input_page: &mut interaction.input_page,
                approval: &mut interaction.approval,
                question: &mut interaction.question,
                queue: &mut interaction.queue,
            },
        );
        self.state.lock().unwrap().interaction = interaction;
        let execution = self.effects(actions, scheduler).await;
        for result in execution.completed {
            RuntimeController::apply_effect_result(result, &self.state, Instant::now());
        }
        if let Some(error) = execution.fatal {
            return Err(error);
        }
        Ok(execution.quit)
    }

    async fn observe(
        &mut self,
        operation: Option<e_runtime::OperationId>,
        event: &e_runtime::AgentEvent,
    ) -> Result<(), String> {
        use e_runtime::{agent::SessionEvent, AgentEvent};
        if let AgentEvent::Session(SessionEvent::Attached(attached)) = event {
            if self
                .command_port
                .transcript()
                .as_ref()
                .is_none_or(|log| log.session() != attached.id)
            {
                let transcript = crate::transcript::LiveTranscript::attach(
                    self.local.lease.clone(),
                    self.frontend,
                    attached,
                    self.continuation.take(),
                )
                .await
                .map_err(|error| format!("Could not start application transcript: {error}"))?;
                *self.command_port.transcript() = Some(transcript);
            }
        }
        if let Some(log) = self.command_port.transcript() {
            if let Err(error) = log.observe(operation, event).await {
                self.error(format!("Application transcript requires recovery: {error}"));
            }
        }
        Ok(())
    }

    fn buffer_startup(&mut self, event: AgentEvent) -> Result<(), String> {
        if self.startup.len() >= 64 {
            return Err("Too many events before agent readiness".into());
        }
        self.startup.push(event);
        Ok(())
    }

    async fn finish_startup(&mut self, scheduler: &mut FrameScheduler) -> Result<bool, String> {
        use e_runtime::agent::{InteractionEvent, SessionEvent, TimelineEvent, TimelineFact};
        let fresh = self.state.lock().unwrap().pending_backend.is_some();
        let events = std::mem::take(&mut self.startup);
        let mut attachments = events.iter().filter_map(|event| match event {
            AgentEvent::Session(SessionEvent::Attached(attached)) => Some(attached),
            _ => None,
        });
        let attached = attachments
            .next()
            .ok_or("Readiness was missing an attachment")?;
        if attachments.next().is_some() {
            return Err("Ambiguous startup attachment; nothing was sent".into());
        }
        if fresh {
            self.local
                .confirm_attachment(attached)
                .map_err(|error| error.to_string())?;
            if self.frontend == e_tui::FrontendKind::Pi
                && (attached.provider.is_none() || attached.model.is_none())
            {
                return Err(
                    "Pi did not confirm a model for the fresh session; nothing was sent".into(),
                );
            }
            if events.iter().any(|event| match event {
                AgentEvent::Timeline(TimelineEvent::Snapshot { records, truncated }) => {
                    *truncated
                        || records.iter().any(|record| {
                            matches!(
                                record.fact,
                                TimelineFact::UserMessage { .. }
                                    | TimelineFact::AssistantMessage { .. }
                                    | TimelineFact::ToolCall(_)
                                    | TimelineFact::ToolResult { .. }
                            )
                        })
                }
                AgentEvent::Interaction(
                    InteractionEvent::Approval { .. } | InteractionEvent::Question { .. },
                ) => true,
                AgentEvent::Timeline(TimelineEvent::Append(record)) => matches!(
                    record.fact,
                    TimelineFact::UserMessage { .. }
                        | TimelineFact::AssistantMessage { .. }
                        | TimelineFact::RunStarted
                ),
                _ => false,
            }) {
                return Err(
                    "Native startup did not confirm a fresh session; nothing was sent".into(),
                );
            }
        }
        for mut event in events {
            if fresh
                && matches!(
                    event,
                    AgentEvent::Timeline(_)
                        | AgentEvent::Interaction(InteractionEvent::SetEditorText { .. })
                )
            {
                continue;
            }
            self.observe(None, &event).await?;
            self.project_dsh_history(&mut event);
            if Box::pin(self.agent(event.into(), scheduler)).await? {
                return Ok(true);
            }
        }
        if self.command_port.transcript().is_none() {
            return Err("No application binding was committed".into());
        }
        let worker = self
            .worker
            .as_ref()
            .ok_or("Readiness came from a retired worker")?;
        self.command_port.connect(worker.requests(), self.frontend);
        self.ready = true;
        {
            let mut state = self.state.lock().unwrap();
            state.pending_backend = None;
            state.starting_backend = false;
        }
        if let Some(prompt) = self.first_send.take() {
            let same_draft = {
                let state = self.state.lock().unwrap();
                state.interaction.input.composer_matches(&prompt)
                    && state.interaction.input_page.is_none()
                    && state.interaction.approval.is_none()
                    && state.interaction.question.is_none()
                    && state.session.status == e_tui::SessionStatus::Idle
                    && state.shell.active.is_none()
                    && !state.is_compacting()
            };
            if !same_draft {
                self.error("Agent ready, but the draft changed or the conversation became busy. Nothing was sent; press Enter to send.");
                return Ok(false);
            }
            if let Err(error) = self
                .command_port
                .send_agent_request(AgentRequest::Input {
                    prompt: prompt.clone(),
                })
                .await
            {
                self.command_port.take_rejection();
                self.error(format!("Draft not sent: {error}"));
                return Ok(false);
            }
            let mut state = self.state.lock().unwrap();
            state.interaction.input.clear_after_first_send();
            if matches!(
                self.frontend,
                e_tui::FrontendKind::Pi | e_tui::FrontendKind::Dsh
            ) {
                self.first_admission = Some(FirstAdmission {
                    prompt,
                    operation: self.command_port.last_operation(),
                });
                state.awaiting_first_admission = true;
            }
        }
        Ok(false)
    }

    fn settle_first_admission(&mut self, event: &AgentEvent) {
        use e_runtime::agent::{InteractionEvent, TimelineEvent, TimelineFact};
        let Some(input) = &self.first_admission else {
            return;
        };
        let rejected = match event {
            AgentEvent::Interaction(InteractionEvent::PromptAdmission { session_id, .. })
                if self.state.lock().unwrap().session.session_id.as_ref() == Some(session_id) =>
            {
                false
            }
            AgentEvent::Timeline(TimelineEvent::Append(record))
                if matches!(&record.fact, TimelineFact::UserMessage { text, .. }
                if input.prompt.plain_text() == Some(text.as_str())) =>
            {
                false
            }
            AgentEvent::Interaction(InteractionEvent::Error { code, .. })
                if matches!(code.as_str(), "input-failed" | "pi-rpc-prompt") =>
            {
                true
            }
            _ => return,
        };
        self.complete_first_admission(rejected);
    }

    fn complete_first_admission(&mut self, rejected: bool) {
        self.state.lock().unwrap().awaiting_first_admission = false;
        if let Some(input) = self.first_admission.take().filter(|_| rejected) {
            self.restore_rejected_prompt(input.prompt);
        }
    }

    fn project_dsh_history(&self, event: &mut AgentEvent) {
        if self.frontend == e_tui::FrontendKind::Dsh {
            let error = self.ports.history.lock().unwrap().project(event);
            if let Some(error) = error {
                self.error(error);
            }
        }
    }

    async fn native_event(
        &mut self,
        event: e_runtime::RuntimeEvent,
        scheduler: &mut FrameScheduler,
    ) -> Result<bool, String> {
        use e_runtime::{RuntimeErrorKind, RuntimeEventKind};
        let event_op = event.operation;
        let event_binding = event.binding;
        match event.kind {
            RuntimeEventKind::Agent(mut event) => {
                if matches!(
                    self.frontend,
                    e_tui::FrontendKind::Codex | e_tui::FrontendKind::Antigravity
                ) {
                    if let e_runtime::AgentEvent::Interaction(
                        e_runtime::agent::InteractionEvent::Approval {
                            id, label, review, ..
                        },
                    ) = &event
                    {
                        if !self.ready
                            || !self.command_port.reviews_approvals()
                            || !review.as_ref().is_some_and(|review| {
                                review.key.binding == event_binding
                                    && review.key.request_id == *id
                                    && review.is_reviewable(label)
                            })
                        {
                            return Err(
                                "Native backend sent an unqualified approval; no decision was sent"
                                    .into(),
                            );
                        }
                    }
                }
                if !self.ready {
                    self.buffer_startup(event)?;
                } else {
                    self.settle_first_admission(&event);
                    self.observe(event_op, &event).await?;
                    self.project_dsh_history(&mut event);
                    return Box::pin(self.agent(event.into(), scheduler)).await;
                }
            }
            RuntimeEventKind::Continuation(continuation) if !self.ready => {
                if self.continuation.replace(continuation).is_some() {
                    return Err("Ambiguous native continuation metadata".into());
                }
            }
            RuntimeEventKind::Ready(capabilities) if !self.ready => {
                self.command_port.set_native_ready(capabilities);
                return Box::pin(self.finish_startup(scheduler)).await;
            }
            RuntimeEventKind::CapabilitiesChanged(capabilities) if self.ready => {
                self.command_port.set_native_ready(capabilities);
            }
            RuntimeEventKind::Error(error) => {
                if !self.ready
                    || (event.operation.is_none()
                        && matches!(
                            error.kind,
                            RuntimeErrorKind::Transport | RuntimeErrorKind::Uncertain
                        ))
                {
                    return Err(error.message);
                }
                let rejected = if let Some(log) = self.command_port.transcript() {
                    log.rejection(event.operation, error.kind)
                        .await
                        .map_err(|error| error.to_string())?
                } else {
                    None
                };
                let code = if error.kind == RuntimeErrorKind::Rejected
                    && self
                        .first_admission
                        .as_ref()
                        .is_some_and(|first| Some(first.operation) == event_op)
                {
                    self.complete_first_admission(true);
                    "input-failed"
                } else if let Some(text) = rejected {
                    self.restore_rejected_prompt(e_runtime::PromptInput::text(text));
                    "input-failed"
                } else {
                    "native-request"
                };
                return Box::pin(
                    self.agent(
                        e_runtime::AgentEvent::Interaction(
                            e_runtime::agent::InteractionEvent::Error {
                                code: code.into(),
                                message: error.message,
                            },
                        )
                        .into(),
                        scheduler,
                    ),
                )
                .await;
            }
            RuntimeEventKind::HostTool(_) => {
                return Err(
                    "Unexpected native host-tool callback; no application tools were registered"
                        .into(),
                )
            }
            _ => {}
        }
        Ok(false)
    }

    async fn terminal(
        &mut self,
        event: Event,
        size: TerminalSize,
        settings: Settings<'_>,
        scheduler: &mut FrameScheduler,
    ) -> Result<bool, String> {
        let Settings {
            config,
            themes,
            theme,
        } = settings;
        let (focus, mcp) = {
            let state = self.state.lock().unwrap();
            (
                TerminalFocus {
                    help_visible: state.interaction.help_visible,
                    input_page_open: state.interaction.input_page.is_some()
                        && !state
                            .interaction
                            .approval
                            .as_ref()
                            .is_some_and(|card| card.review.is_some()),
                    approval_open: !state.is_new_conversation()
                        && state.interaction.approval.is_some(),
                    reading_view_open: state.reading.is_some(),
                    history_view_open: state.history_page.is_some(),
                },
                state.mcp.is_some(),
            )
        };
        let route = if mcp {
            e_tui::runtime::input::route_modal_terminal_event(event, focus, &config.key_mapping)
        } else {
            route_terminal_event(event, focus, &config.key_mapping)
        };
        let mut interaction = std::mem::take(&mut self.state.lock().unwrap().interaction);
        let mut ui = TerminalUiState {
            scroll: &mut interaction.scroll,
            input: &mut interaction.input,
            input_page: &mut interaction.input_page,
            help_visible: &mut interaction.help_visible,
            help_scroll: &mut interaction.help_scroll,
            notice: &mut interaction.notice,
            mouse_selection: &mut interaction.mouse_selection,
            pane_resize: &mut interaction.pane_resize,
            approval: &mut interaction.approval,
            question: &mut interaction.question,
            queue: &mut interaction.queue,
            config,
            themes,
            theme,
        };
        let actions = RuntimeController::apply_terminal_route(
            route,
            size,
            self.ports.now(),
            &self.state,
            self.presentation.selection_frame(),
            &mut ui,
        );
        self.state.lock().unwrap().interaction = interaction;
        let execution = self.effects(actions, scheduler).await;
        for result in execution.completed {
            match result {
                EffectResult::ConfigReloaded {
                    config: loaded,
                    themes: loaded_themes,
                } => {
                    let mut interaction =
                        std::mem::take(&mut self.state.lock().unwrap().interaction);
                    RuntimeController::apply_reloaded_config(
                        *loaded,
                        loaded_themes,
                        &self.state,
                        &mut TerminalUiState {
                            scroll: &mut interaction.scroll,
                            input: &mut interaction.input,
                            input_page: &mut interaction.input_page,
                            help_visible: &mut interaction.help_visible,
                            help_scroll: &mut interaction.help_scroll,
                            notice: &mut interaction.notice,
                            mouse_selection: &mut interaction.mouse_selection,
                            pane_resize: &mut interaction.pane_resize,
                            approval: &mut interaction.approval,
                            question: &mut interaction.question,
                            queue: &mut interaction.queue,
                            config,
                            themes,
                            theme,
                        },
                    );
                    self.state.lock().unwrap().interaction = interaction;
                    self.pending_config = Some(config.clone());
                }
                other => {
                    crate::composer_artifacts::apply_terminal_result(
                        other,
                        &self.state,
                        &mut self.ports,
                    );
                }
            }
        }
        if let Some(error) = execution.fatal {
            return Err(error);
        }
        Ok(execution.quit)
    }

    fn error(&self, error: impl Into<String>) {
        self.state.lock().unwrap().push_error_message(error.into());
    }

    fn fail(&mut self, error: String) {
        self.error(error.clone());
        self.failure = Some(error);
        self.failed = true;
        if let Some(worker) = &self.worker {
            worker.request_shutdown();
        }
        self.command_port = super::super::command_port::CommandPort::detached();
        self.first_send = None;
        self.startup.clear();
        self.continuation = None;
        let uncertain = self.first_admission.take().is_some();
        let mut state = self.state.lock().unwrap();
        state.starting_backend = false;
        state.awaiting_first_admission = false;
        state.interaction.approval = None;
        if uncertain {
            state.push_error_message(
                "First input acceptance was not confirmed. It will not be replayed.",
            );
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u128::from(u64::MAX)) as u64;
        state.settle_turn(now, false);
        state.session.active_compaction = None;
        state.session.status = e_tui::SessionStatus::Idle;
    }

    async fn shutdown(mut self) -> WorkerCleanup {
        self.ports.shell.shutdown().await;
        let result = match &mut self.worker {
            Some(worker) => match worker.shutdown().await {
                Err(error) if self.failure.as_deref() == Some(error.message.as_str()) => Ok(()),
                result => result,
            },
            None => Ok(()),
        };
        let history = Arc::clone(&self.ports.history);
        let _ = tokio::task::spawn_blocking(move || history.lock().unwrap().shutdown()).await;
        if let Some(artifact) = self.artifact {
            artifact.cleanup().await;
        }
        result
    }
}

type WorkerCleanup = Result<(), e_runtime::RuntimeError>;

fn cleanup_error(result: Result<WorkerCleanup, tokio::task::JoinError>) -> Option<String> {
    match result {
        Ok(Ok(())) => None,
        Ok(Err(error)) => Some(error.to_string()),
        Err(error) => Some(format!("Conversation cleanup failed: {error}")),
    }
}

enum Inbound {
    Worker(Option<e_tui::runtime::sessions::SessionEnvelope<SessionWorkerEvent>>),
    Native(Option<e_runtime::RuntimeEvent>),
    Effect(EffectResult),
}

async fn next_inbound(conversations: &mut [Conversation]) -> (SessionId, Inbound) {
    let Some((first, rest)) = conversations.split_first_mut() else {
        return std::future::pending().await;
    };
    tokio::select! {
        value = async { first.worker.as_mut().expect("guarded worker").recv().await }, if !first.failed && first.worker.is_some() => (first.id, value),
        value = first.ports.shell.next() => (first.id, Inbound::Effect(value)),
        value = first.ports.paste_files.next() => (first.id, Inbound::Effect(value)),
        value = Box::pin(next_inbound(rest)) => value,
    }
}

fn conversation_area(
    area: Rect,
    pane_percent: e_tui::config::PaneWidthPercent,
    fullscreen: bool,
) -> (Option<Rect>, Option<Rect>) {
    use e_tui::ui::screen::{layout, ScreenLayout};
    match layout(area, pane_percent, fullscreen) {
        ScreenLayout::MainOnly(main) => (Some(main), None),
        ScreenLayout::Split { main, preview } => (Some(main), Some(preview)),
        ScreenLayout::PreviewOnly(preview) => (None, Some(preview)),
    }
}

fn allocate(
    workspace: &mut SessionWorkspace<()>,
    conversations: &mut [Conversation],
    area: Rect,
    config: &Config,
) -> Option<Rect> {
    let (pane_percent, fullscreen, reading, modal) = conversations
        .iter()
        .find(|slot| slot.id == workspace.focused())
        .map(|slot| {
            let state = slot.state.lock().unwrap();
            (
                state.message_pane_percent(),
                state.preview_fullscreen() && state.history_page.is_none(),
                state.reading.is_some(),
                state.interaction.help_visible || state.mcp.is_some(),
            )
        })
        .unwrap_or((config.message_pane_percent, false, false, false));
    let (main, preview) = conversation_area(area, pane_percent, fullscreen);
    let split_area = main.filter(|area| {
        !reading && workspace.side().is_some() && area.width >= ConversationSplit::MIN_WIDTH
    });
    let resize_area = split_area.filter(|_| {
        !modal
            && !conversations.iter().any(|slot| {
                slot.state
                    .lock()
                    .unwrap()
                    .interaction
                    .pane_resize
                    .is_active()
            })
    });
    if resize_area.is_none() {
        workspace.split.cancel();
    }
    let split = split_area.and_then(|area| workspace.split.layout(area));
    for slot in conversations {
        let focused = slot.id == workspace.focused();
        let mut state = slot.state.lock().unwrap();
        state.side_session_opening = workspace
            .pending()
            .is_some_and(|creation| creation.source() == slot.id);
        state.viewport = if workspace.side().is_none() {
            None
        } else {
            let main = main.and_then(|area| {
                if let Some((left, right)) = split {
                    Some(if slot.id == workspace.main().id() {
                        left
                    } else {
                        right
                    })
                } else {
                    focused.then_some(area)
                }
            });
            Some(ConversationViewport {
                main,
                preview: focused.then_some(preview).flatten(),
                focused,
                resize_percent: if workspace.split.is_active() {
                    split.zip(main).map(|((left, right), main)| {
                        ((u32::from(main.width) * 10_000 + u32::from(left.width + right.width) / 2)
                            / u32::from(left.width + right.width)) as u16
                    })
                } else {
                    None
                },
            })
        };
    }
    resize_area
}

pub(super) async fn run_frontend(
    options: LaunchOptions,
    local: LocalConversation,
    store: e_agent::storage::Store,
) -> anyhow::Result<()> {
    let mut phases =
        e_tui::profile::PhaseTimers::new(std::env::var("DSH_TUI_TIMING").as_deref() == Ok("1"));
    #[allow(unused_variables)]
    let _tracy = e_tui::profile::start_tracy(std::env::var("DSH_TUI_TRACY").as_deref() == Ok("1"));
    let mut config = crate::pi::config::load();
    let mut themes = crate::pi::effects::load_themes(&crate::pi::config::themes_dir());
    config.resolved_theme = e_tui::theme::resolve(&config.theme, &themes);
    let mut theme = config.theme();
    phases.mark("config load");
    e_tui::syntax::warm_up();
    phases.mark("syntax warm-up");
    let mut workspace = SessionWorkspace::new(());
    let mut conversations = vec![Conversation::open(
        workspace.focused(),
        local,
        &config,
        true,
    )?];
    let mut herdr = None;
    let sync_output = std::env::var("DSHE_DISABLE_SYNC_OUTPUT").as_deref() != Ok("1");
    #[cfg(windows)]
    let mut terminal =
        TerminalOwner::new_with_options(platform_input::enable_virtual_terminal_input, sync_output)
            .context("initialize terminal")?;
    #[cfg(not(windows))]
    let mut terminal =
        TerminalOwner::new_with_options(|| Ok(()), sync_output).context("initialize terminal")?;
    #[cfg(windows)]
    let mut events = ProductionTerminalEvents::new(platform_input::native_mods);
    #[cfg(not(windows))]
    let mut events = ProductionTerminalEvents::new();
    phases.mark("terminal setup");

    let mut frame_metrics = e_tui::profile::FrameMetrics::new(
        std::env::var("DSHE_FRAME_TIMING").as_deref() == Ok("1"),
        240,
        120,
    );
    let mut pending_update = std::time::Duration::ZERO;
    let mut first_draw = true;
    let mut scheduler = FrameScheduler::new(Instant::now());
    let mut cleanup = tokio::task::JoinSet::new();
    let mut confirming: Option<SessionId> = None;
    let mut pending_source = None;
    let mut preview_restore: Option<PreviewRestore> = None;
    let mut fatal = None;

    'running: loop {
        let _zone = e_tui::tracy_zone!("main loop");
        let mut area = terminal
            .size()
            .map(|size| Rect::new(0, 0, size.width, size.height))
            .unwrap_or(Rect::new(0, 0, 80, 24));
        let mut size = TerminalSize {
            width: area.width,
            height: area.height,
        };
        allocate(&mut workspace, &mut conversations, area, &config);
        let mut presentation_deadline = None;
        let mut selection_held = false;
        for slot in &mut conversations {
            if let Some(Worker::Pi(worker)) = &slot.worker {
                worker.set_error_auto_retry(config.error_auto_retry);
            }
            let mut state = slot.state.lock().unwrap();
            if slot.frontend == e_tui::FrontendKind::Dsh {
                crate::dsh::tips::refresh_availability(&mut state);
            }
            if let Some(availability) = &slot.availability {
                crate::pi::tips::apply(availability, &mut state);
                state.side_sessions_available = availability.side_sessions;
            }
            if workspace.get(slot.id).is_none() {
                continue;
            }
            let now = Instant::now();
            if slot.spinner.is_none() && animation_active(&state, now) {
                slot.spinner = Some(now);
            }
            presentation_deadline =
                e_tui::reveal::earliest_deadline(presentation_deadline, slot.spinner);
            presentation_deadline =
                e_tui::reveal::earliest_deadline(presentation_deadline, state.reveal_deadline());
            presentation_deadline = e_tui::reveal::earliest_deadline(
                presentation_deadline,
                state
                    .interaction
                    .notice
                    .deadline(state.config.copy_toast_secs),
            );
            if slot.id == workspace.focused()
                && slot.ready
                && slot.frontend == e_tui::FrontendKind::Pi
            {
                if let Some(herdr) = herdr.get_or_insert_with(HerdrReporter::from_env) {
                    herdr.report(HerdrStatus::from_runtime(&state));
                }
            }
            drop(state);
            selection_held |=
                RuntimeController::reconcile_selection(&slot.state, &slot.presentation);
            RuntimeController::reconcile_tips(&slot.state, size, &mut scheduler, now);
        }
        scheduler.set_selection_held(selection_held, Instant::now());
        let presentation_deadline = scheduler.presentation_deadline(presentation_deadline);
        let deadline =
            e_tui::reveal::earliest_deadline(presentation_deadline, scheduler.deadline());
        let mut close = None;
        let mut close_confirmed = false;
        let mut command = None;
        let mut prepared = None;
        let mut side_attached = false;
        let mut update_started = None;
        tokio::select! {
            (id, inbound) = next_inbound(&mut conversations) => {
                update_started = Some(Instant::now());
                let slot = conversations.iter_mut().find(|slot| slot.id == id).unwrap();
                match inbound {
                    Inbound::Worker(Some(envelope)) if envelope.session == id => match envelope.payload {
                        SessionWorkerEvent::Agent(event) => {
                            if !slot.ready {
                                if let Err(error) = slot.buffer_startup(*event) { slot.fail(error); }
                            } else {
                                slot.settle_first_admission(&event);
                                if let Err(error) = slot.observe(None, &event).await {
                                    slot.fail(error);
                                } else { match Box::pin(slot.agent((*event).into(), &mut scheduler)).await {
                                    Ok(true) => close = Some(id),
                                    Err(error) => slot.fail(error),
                                    _ => {}
                                } }
                            }
                        }
                        SessionWorkerEvent::Availability(value) => slot.availability = Some(value),
                        SessionWorkerEvent::Ready => {
                            match Box::pin(slot.finish_startup(&mut scheduler)).await {
                                Ok(true) => close = Some(id),
                                Ok(false) => {},
                                Err(error) => slot.fail(error),
                            }
                            if id == workspace.main().id() { phases.mark("Pi session ready"); }
                            if let Some(creation) = workspace.pending().filter(|creation| creation.session() == id && !slot.failed) {
                                if workspace.finish_side(creation, ()).is_ok() {
                                    side_attached = true;
                                    if let Some(artifact) = slot.artifact.take() { artifact.commit(); }
                                    if let Some(text) = slot.editor.take() { slot.state.lock().unwrap().interaction.input.restore_text(text); }
                                }
                            }
                        }
                        SessionWorkerEvent::SidePrepared { creation, result, artifact } => prepared = Some((creation, result, artifact)),
                        SessionWorkerEvent::Fatal(error) => slot.fail(error),
                    },
                    Inbound::Worker(_) => slot.fail("Pi session worker closed".into()),
                    Inbound::Native(None) => slot.fail("Native session worker closed".into()),
                    Inbound::Native(Some(event)) => match Box::pin(slot.native_event(event, &mut scheduler)).await {
                        Ok(true) => close = Some(id),
                        Ok(false) => {},
                        Err(error) => slot.fail(error),
                    },
                    Inbound::Effect(result) => {
                        RuntimeController::apply_effect_result(result, &slot.state, Instant::now());
                    }
                }
                if let Some(creation) = workspace.pending().filter(|creation| slot.failed && creation.session() == id) {
                    let reason = slot.failure.as_deref().unwrap_or("unknown failure");
                    let message = format!("Side session initialization failed: {reason}");
                    workspace.cancel_side(creation);
                    if let Some(source) = conversations.iter().find(|slot| slot.id == creation.source()) { source.error(message); }
                    let index = conversations.iter().position(|slot| slot.id == id).unwrap();
                    cleanup.spawn(conversations.remove(index).shutdown());
                }
                scheduler.request(DirtyReason::Content, Instant::now());
            }
            event = events.next_event() => {
                update_started = Some(Instant::now());
                let event = match event {
                    Some(Ok(event)) => event,
                    Some(Err(error)) => { fatal = Some(error); break 'running; }
                    None => break 'running,
                };
                if let Event::Resize(width, height) = &event {
                    area = Rect::new(0, 0, *width, *height);
                    size = TerminalSize { width: *width, height: *height };
                }
                let resize_area = allocate(&mut workspace, &mut conversations, area, &config);
                let divider_handled = if confirming.is_none() {
                    match route_terminal_event(event.clone(), TerminalFocus::default(), &config.key_mapping) {
                        e_tui::runtime::input::TerminalRoute::Pointer(pointer) => workspace.split.handle_pointer(pointer, resize_area),
                        _ => {
                            let captured = workspace.split.is_active();
                            if !matches!(&event, Event::Mouse(_) | Event::FocusGained) {
                                workspace.split.cancel();
                            }
                            captured && matches!(&event, Event::Mouse(_) | Event::Key(crossterm::event::KeyEvent { code: KeyCode::Esc, .. }))
                        }
                    }
                } else {
                    workspace.split.cancel();
                    false
                };
                let cancel_creation = matches!(&event, Event::Key(key) if key.code == KeyCode::Esc && key.kind != KeyEventKind::Release)
                    && workspace.pending().is_some()
                    && !conversations.iter().any(|slot| slot.state.lock().unwrap().interaction.input_page.is_some());
                if divider_handled {
                    for slot in &mut conversations {
                        slot.state.lock().unwrap().interaction.mouse_selection.clear();
                    }
                } else if cancel_creation {
                    let creation = workspace.pending().unwrap();
                    workspace.cancel_side(creation);
                    pending_source = None;
                    if let Some(worker) = conversations.iter().find(|slot| slot.id == creation.source()).and_then(|slot| slot.worker.as_ref()) { worker.cancel_side(creation); }
                    if let Some(index) = conversations.iter().position(|slot| slot.id == creation.session()) { cleanup.spawn(conversations.remove(index).shutdown()); }
                } else if let Some(id) = confirming {
                    if let Event::Key(key) = event {
                        if key.kind != KeyEventKind::Release {
                            match key.code { KeyCode::Char('y' | 'Y') => { confirming = None; close = Some(id); close_confirmed = true; }, KeyCode::Esc | KeyCode::Char('n' | 'N') => confirming = None, _ => {} }
                        }
                    }
                } else {
                    let mut target = workspace.focused();
                    let mut focus_changed = false;
                    let modal = conversations.iter().find(|slot| slot.id == target).is_some_and(|slot| { let state = slot.state.lock().unwrap(); state.interaction.help_visible || state.mcp.is_some() });
                    if !modal {
                        if let Event::Mouse(mouse) = &event {
                            if let Some(slot) = conversations.iter().find(|slot| workspace.get(slot.id).is_some() && slot.state.lock().unwrap().viewport.and_then(|view| view.main).is_some_and(|area| area.contains((mouse.column, mouse.row).into()))) {
                                target = slot.id;
                                if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                                    focus_changed = target != workspace.focused();
                                    let _ = workspace.focus(target);
                                }
                            }
                        }
                    }
                    if matches!(&event, Event::Mouse(mouse) if matches!(mouse.kind, MouseEventKind::Drag(_) | MouseEventKind::Up(_) | MouseEventKind::Moved)) {
                        if let Some(captured) = conversations.iter().find(|slot| { let state = slot.state.lock().unwrap(); state.interaction.mouse_selection.is_dragging() || state.interaction.pane_resize.is_active() }) { target = captured.id; }
                    }
                    let slot = conversations.iter_mut().find(|slot| slot.id == target).unwrap();
                    if !focus_changed {
                        match Box::pin(slot.terminal(event, size, Settings { config: &mut config, themes: &mut themes, theme: &mut theme }, &mut scheduler)).await {
                            Ok(true) => close = Some(target),
                            Err(error) => slot.fail(error),
                            _ => {}
                        }
                    }
                    command = slot.state.lock().unwrap().side_commands.pop_front().map(|command| (target, command));
                }
                scheduler.request(DirtyReason::Interactive, Instant::now());
            }
            _ = wait_for_deadline(deadline) => {
                update_started = Some(Instant::now());
                let now = Instant::now();
                if presentation_deadline.is_some_and(|deadline| deadline <= now) {
                    for slot in &mut conversations {
                        if workspace.get(slot.id).is_none() {
                            continue;
                        }
                        let mut state = slot.state.lock().unwrap();
                        if slot.spinner.is_some_and(|deadline| deadline <= now) {
                            tick_spinners(&mut state, now);
                            slot.spinner = animation_active(&state, now).then(|| now + animation_interval(config.spinner_frame_ms));
                        }
                        state.tick_reveals(now);
                        state.interaction.notice.expire(config.copy_toast_secs, now);
                    }
                    scheduler.request(DirtyReason::Content, now);
                }
            }
            result = cleanup.join_next(), if !cleanup.is_empty() => {
                if let Some(error) = result.and_then(cleanup_error) {
                    if let Some(slot) = conversations.iter().find(|slot| slot.id == workspace.focused()) {
                        slot.error(error);
                        scheduler.request(DirtyReason::Content, Instant::now());
                    }
                }
            }
        }
        if side_attached {
            let fullscreen = conversations
                .iter()
                .find(|slot| slot.id == workspace.main().id())
                .is_some_and(|slot| slot.state.lock().unwrap().preview.fullscreen);
            let width = config.message_pane_percent;
            preview_restore = Some(PreviewRestore { width, fullscreen });
            config.message_pane_percent = e_tui::config::PaneWidthPercent::from_basis_points(
                e_tui::config::PaneWidthPercent::MAX_BASIS_POINTS,
            )
            .expect("maximum pane percentage is valid");
            for slot in &mut conversations {
                slot.saved_preview_width = Some(width);
                let mut state = slot.state.lock().unwrap();
                state.config.message_pane_percent = config.message_pane_percent;
                state.preview.fullscreen = false;
                state.interaction.pane_resize.cancel();
                state.interaction.mouse_selection.clear();
            }
        }
        let mut config_changed = false;
        for slot in &mut conversations {
            if let Some(updated) = slot.pending_config.take() {
                config = updated;
                config_changed = true;
            }
        }
        if config_changed {
            for slot in &mut conversations {
                if let Some(aliases) = &mut slot.model_aliases {
                    if let Err(error) = aliases.update(&config).await {
                        slot.error(format!("Could not update subagent model aliases: {error}"));
                    }
                }
                let mut interaction = std::mem::take(&mut slot.state.lock().unwrap().interaction);
                RuntimeController::synchronize_config(
                    &config,
                    &slot.state,
                    &mut interaction.input,
                    &mut theme,
                );
                slot.state.lock().unwrap().interaction = interaction;
            }
        }
        if let Some((creation, result, artifact)) = prepared {
            if workspace.pending() != Some(creation) {
                if let Some(artifact) = artifact {
                    cleanup.spawn(async move {
                        artifact.cleanup().await;
                        Ok(())
                    });
                }
            } else {
                match result {
                    SidePreparationResult::Ready(seed) => {
                        let candidate = async {
                            let local = LocalConversation::open(
                                &store,
                                None,
                                PathBuf::from(&seed.workspace),
                                BackendId::Pi,
                            )
                            .await?;
                            let mut candidate =
                                Conversation::open(creation.session(), local, &config, false)?;
                            candidate
                                .start(&options, &config, BackendId::Pi, Some(seed))
                                .await?;
                            Ok::<_, anyhow::Error>(candidate)
                        }
                        .await;
                        match candidate {
                            Ok(mut candidate) => {
                                candidate.artifact = artifact;
                                conversations.push(candidate);
                            }
                            Err(error) => {
                                if let Some(artifact) = artifact {
                                    artifact.cleanup().await;
                                }
                                workspace.cancel_side(creation);
                                if let Some(source) = conversations
                                    .iter()
                                    .find(|slot| slot.id == creation.source())
                                {
                                    source.error(error.to_string());
                                }
                            }
                        }
                    }
                    other => {
                        workspace.cancel_side(creation);
                        if let SidePreparationResult::Failed(error) = other {
                            if let Some(source) = conversations
                                .iter()
                                .find(|slot| slot.id == creation.source())
                            {
                                source.error(error);
                            }
                        }
                    }
                }
            }
        }
        if command.is_none() {
            command = conversations.iter().find_map(|slot| {
                slot.state
                    .lock()
                    .unwrap()
                    .side_commands
                    .pop_front()
                    .map(|command| (slot.id, command))
            });
        }
        if let Some((id, requested)) = command {
            let requested = match requested {
                SideSessionCommand::Toggle if workspace.side().is_some() => {
                    let _ = workspace.focus_other();
                    None
                }
                SideSessionCommand::Toggle => {
                    Some(SideSessionCommand::Create(SideSessionKind::ForkLatest))
                }
                other => Some(other),
            };
            let result = match requested {
                Some(SideSessionCommand::Swap) => {
                    workspace.swap().map_err(|error| error.to_string())
                }
                Some(SideSessionCommand::Close) => {
                    if workspace.side().is_some() {
                        close = Some(id);
                        Ok(())
                    } else {
                        Err("No side session is open".into())
                    }
                }
                Some(SideSessionCommand::Create(kind)) => {
                    if area.width < ConversationSplit::MIN_WIDTH {
                        Err("Not enough conversation width to open a side session".into())
                    } else {
                        match workspace.begin_side(kind) {
                            Ok(creation) => {
                                let source = conversations
                                    .iter()
                                    .find(|slot| slot.id == creation.source())
                                    .unwrap();
                                match source
                                    .worker
                                    .as_ref()
                                    .ok_or_else(|| {
                                        "Send a message before opening a native side session"
                                            .to_owned()
                                    })
                                    .and_then(|worker| worker.prepare_side(creation))
                                {
                                    Ok(()) => {
                                        pending_source = Some((
                                            creation,
                                            source.state.lock().unwrap().session.session_id.clone(),
                                        ));
                                        Ok(())
                                    }
                                    Err(error) => {
                                        workspace.cancel_side(creation);
                                        Err(error)
                                    }
                                }
                            }
                            Err(error) => Err(error.to_string()),
                        }
                    }
                }
                _ => Ok(()),
            };
            if let Err(error) = result {
                if let Some(slot) = conversations.iter().find(|slot| slot.id == id) {
                    slot.error(error);
                }
            }
            scheduler.request(DirtyReason::Interactive, Instant::now());
        }
        if let Some(id) = close {
            let index = conversations.iter().position(|slot| slot.id == id).unwrap();
            if workspace.side().is_none() {
                let slot = &conversations[index];
                match slot.local.checkpoint(&slot.state).await {
                    Ok(()) => break 'running,
                    Err(error) => {
                        slot.error(format!("Cannot close without saving the composer: {error}"))
                    }
                }
            } else {
                let busy = {
                    let state = conversations[index].state.lock().unwrap();
                    state.session.working
                        || state.session.status != e_tui::SessionStatus::Idle
                        || state.shell.active.is_some()
                        || !state.interaction.queue.is_empty()
                };
                // A confirmed target remains stable even if a different conversation becomes focused.
                if busy && !close_confirmed {
                    confirming = Some(id);
                    workspace.split.cancel();
                } else {
                    confirming = None;
                    let slot = &conversations[index];
                    if let Err(error) = slot.local.checkpoint(&slot.state).await {
                        slot.error(format!("Cannot close without saving the composer: {error}"));
                        scheduler.request(DirtyReason::Interactive, Instant::now());
                        continue 'running;
                    }
                    let _ = workspace.close(id);
                    cleanup.spawn(conversations.remove(index).shutdown());
                    if let Some(saved) = preview_restore.take() {
                        config.message_pane_percent = saved.width;
                        for slot in &mut conversations {
                            slot.saved_preview_width = None;
                            let mut state = slot.state.lock().unwrap();
                            state.config.message_pane_percent = saved.width;
                            state.preview.fullscreen = saved.fullscreen;
                            state.interaction.pane_resize.cancel();
                            state.interaction.mouse_selection.clear();
                        }
                    }
                }
            }
            scheduler.request(DirtyReason::Interactive, Instant::now());
        }
        for slot in &mut conversations {
            if workspace.get(slot.id).is_none() {
                continue;
            }
            let new = std::mem::take(&mut slot.state.lock().unwrap().open_new_conversation);
            if new {
                let allowed = {
                    let state = slot.state.lock().unwrap();
                    !state.starting_backend
                        && !state.awaiting_first_admission
                        && !state.session.working
                        && state.session.status == e_tui::SessionStatus::Idle
                        && !state.has_active_command()
                        && !state.is_compacting()
                        && state.session.macro_execution.is_none()
                        && state.shell.active.is_none()
                        && state.interaction.queue.is_empty()
                        && workspace.pending().is_none()
                };
                if !allowed {
                    slot.error("Wait for current work to settle before opening a new conversation");
                } else {
                    let replacement = async {
                        slot.local.checkpoint(&slot.state).await?;
                        let backend = BackendId::from_name(slot.frontend.label())
                            .expect("registered frontend");
                        let local =
                            LocalConversation::open(&store, None, slot.local.cwd.clone(), backend)
                                .await?;
                        let mut replacement = Conversation::open(slot.id, local, &config, true)?;
                        replacement.saved_preview_width = slot.saved_preview_width;
                        Ok::<_, anyhow::Error>(replacement)
                    }
                    .await;
                    match replacement {
                        Ok(replacement) => {
                            cleanup.spawn(std::mem::replace(slot, replacement).shutdown());
                        }
                        Err(error) => {
                            slot.error(format!("Could not open a new conversation: {error}"))
                        }
                    }
                }
                scheduler.request(DirtyReason::Interactive, Instant::now());
            }
            slot.activate_if_requested(&options, &config).await;
            if slot.failed || !slot.ready {
                continue;
            }
            let effects = RuntimeController::dispatch_next_queued(&slot.state);
            if !effects.is_empty() {
                let execution = Box::pin(slot.effects(effects, &mut scheduler)).await;
                for result in execution.completed {
                    RuntimeController::apply_effect_result(result, &slot.state, Instant::now());
                }
                if let Some(error) = execution.fatal {
                    slot.fail(error);
                }
                if execution.quit {
                    if workspace.side().is_none() {
                        break 'running;
                    }
                    slot.state
                        .lock()
                        .unwrap()
                        .side_commands
                        .push_back(SideSessionCommand::Close);
                    scheduler.request(DirtyReason::Interactive, Instant::now());
                }
            }
        }
        if let Some((creation, identity)) = &pending_source {
            if workspace.pending() == Some(*creation)
                && conversations
                    .iter()
                    .find(|slot| slot.id == creation.source())
                    .is_none_or(|slot| slot.state.lock().unwrap().session.session_id != *identity)
            {
                let creation = *creation;
                workspace.cancel_side(creation);
                if let Some(source) = conversations
                    .iter()
                    .find(|slot| slot.id == creation.source())
                {
                    if let Some(worker) = &source.worker {
                        worker.cancel_side(creation);
                    }
                }
                if let Some(index) = conversations
                    .iter()
                    .position(|slot| slot.id == creation.session())
                {
                    cleanup.spawn(conversations.remove(index).shutdown());
                }
            }
        }
        if workspace.pending().is_none() {
            pending_source = None;
        }
        allocate(&mut workspace, &mut conversations, area, &config);
        if let Some(started) = update_started {
            pending_update += started.elapsed();
        }
        let now = Instant::now();
        if let Some(requested) = scheduler.take_due(now) {
            let _first_zone = if first_draw {
                e_tui::tracy_zone!("first frame")
            } else {
                None
            };
            let mut sample = e_tui::profile::FrameSample {
                scheduler_delay: now.saturating_duration_since(requested),
                update: pending_update,
                ..Default::default()
            };
            let mut candidates = Vec::new();
            let transaction = terminal.draw(|frame| {
                let area = frame.area();
                allocate(&mut workspace, &mut conversations, area, &config);
                let mut cursor = None;
                let focused_modal = conversations
                    .iter()
                    .find(|slot| slot.id == workspace.focused())
                    .is_some_and(|slot| {
                        let state = slot.state.lock().unwrap();
                        state.interaction.help_visible || state.mcp.is_some()
                    });
                for focused in [false, true] {
                    for slot in &mut conversations {
                        if workspace.get(slot.id).is_none()
                            || (slot.id == workspace.focused()) != focused
                            || (focused_modal && !focused)
                        {
                            continue;
                        }
                        let mut state = slot.state.lock().unwrap();
                        if state
                            .viewport
                            .is_some_and(|view| view.main.is_none() && view.preview.is_none())
                        {
                            continue;
                        }
                        let mut interaction = std::mem::take(&mut state.interaction);
                        let background_mcp = if focused { None } else { state.mcp.take() };
                        if focused_modal {
                            state.viewport = None;
                        }
                        let output = e_tui::ui::render_with_cursor_and_selection(
                            frame,
                            &mut state,
                            &interaction.input,
                            &mut interaction.scroll,
                            &theme,
                            e_tui::ui::RenderOverlays {
                                help_visible: interaction.help_visible,
                                help_scroll: Some(&mut interaction.help_scroll),
                                toast: interaction
                                    .notice
                                    .visible_text(config.copy_toast_secs, Instant::now()),
                                input_page: interaction.input_page.as_mut(),
                                settings: None,
                                login: None,
                                approval: interaction.approval.as_ref(),
                                queue: interaction.queue.entries(),
                                pane_resize: interaction.pane_resize,
                            },
                            &interaction.mouse_selection,
                            &slot.presentation,
                        );
                        if focused {
                            cursor = output.cursor;
                        }
                        candidates.push((slot.id, output.presentation));
                        state.interaction = interaction;
                        if background_mcp.is_some() {
                            state.mcp = background_mcp;
                        }
                        let work = state.render.transcript_cache.take_work_stats();
                        sample.cache_rebuilds += work.rebuilds;
                        sample.cache_patches += work.patches;
                        sample.materialized_rows += work.materialized_rows;
                        let work = state.preview.take_work_stats();
                        sample.preview_rebuilds += work.rebuilds;
                        sample.preview_patches += work.patches;
                        sample.preview_materialized_rows += work.materialized_rows;
                    }
                }
                if confirming.is_some() {
                    use ratatui::widgets::{Block, Borders, Clear, Paragraph};
                    let rect = Rect::new(
                        area.width.saturating_sub(58) / 2,
                        area.height.saturating_sub(3) / 2,
                        area.width.min(58),
                        3.min(area.height),
                    );
                    frame.render_widget(Clear, rect);
                    frame.render_widget(
                        Paragraph::new("Stop and close this busy conversation? [y/N]")
                            .block(Block::default().borders(Borders::ALL))
                            .style(theme.surface.base.style()),
                        rect,
                    );
                    cursor = None;
                }
                cursor
            });
            let transaction = match transaction {
                Ok(transaction) => transaction,
                Err(error) => {
                    fatal = Some(error.to_string());
                    break 'running;
                }
            };
            sample.render = transaction.render;
            sample.draw = std::time::Duration::from_nanos(transaction.io.draw_ns);
            sample.flush = std::time::Duration::from_nanos(transaction.io.flush_ns);
            sample.total = transaction.total;
            sample.changed_cells = transaction.io.changed_cells;
            sample.emitted_bytes = transaction.io.emitted_bytes;
            if let Some(report) = frame_metrics.record(sample) {
                eprintln!("{report}");
            }
            pending_update = std::time::Duration::ZERO;
            if first_draw {
                first_draw = false;
                phases.mark("first frame");
            }
            for (id, candidate) in candidates {
                if let Some(slot) = conversations.iter_mut().find(|slot| slot.id == id) {
                    slot.presentation.commit(
                        candidate,
                        &mut slot.state.lock().unwrap().interaction.mouse_selection,
                    );
                }
            }
            scheduler.complete(Instant::now());
        }
    }
    let history_ids: Vec<_> = conversations
        .iter()
        .filter(|slot| workspace.get(slot.id).is_some())
        .map(|slot| slot.local.lease.id().clone())
        .collect();
    for slot in conversations
        .iter()
        .filter(|slot| workspace.get(slot.id).is_some())
    {
        if let Err(error) = slot.local.checkpoint(&slot.state).await {
            fatal.get_or_insert(format!("Could not save draft: {error}"));
        }
    }
    for slot in conversations {
        cleanup.spawn(slot.shutdown());
    }
    while let Some(result) = cleanup.join_next().await {
        if let Some(error) = cleanup_error(result) {
            fatal.get_or_insert(error);
        }
    }
    terminal.restore_terminal().ok();
    for id in history_ids {
        println!("Application history ID: {}", id.as_str());
    }
    if let Some(Some(herdr)) = herdr {
        herdr.shutdown().await;
    }
    if let Some(error) = fatal {
        bail!("{error}");
    }
    Ok(())
}
