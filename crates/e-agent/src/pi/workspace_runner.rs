use super::*;
use crate::{delegation, local_conversation::LocalConversation};
use crossterm::event::{Event, KeyCode, KeyEventKind, MouseButton, MouseEventKind};
use e_runtime::{AgentEvent, AgentRequest, BackendId, PromptInput};
use e_tui::runtime::sessions::{
    SessionId, SideCreation, SidePreparationResult, SideSessionCommand, SideSessionKind,
    SideSessionSeed,
};
use e_tui::runtime::AgentRequestPort;
use e_tui::viewport::{ConversationSplit, ConversationViewport};
use ratatui::layout::Rect;
use std::path::Path;

#[path = "switching.rs"]
mod switching;
use switching::{Candidate, LaunchPlan};

#[path = "model_discovery.rs"]
mod model_discovery;

#[path = "delegation_tasks.rs"]
mod delegation_tasks;

#[path = "file_opener_ui.rs"]
mod file_opener_ui;

#[path = "resume_picker.rs"]
mod resume;
use crate::resume_picker;

#[path = "side_startup.rs"]
mod side_startup;
use side_startup::SideStartup;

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
    discovery_count: usize,
    next_epoch: u64,
    projection_epoch: u64,
    projection_run: u32,
    active_plan: Option<LaunchPlan>,
    candidate: Option<Candidate>,
    bridge: Option<delegation::Bridge>,
    delegation: delegation::Delegation,
    native_delivery: Option<delegation::NativeDelivery>,
    last_native_result_op: Option<e_runtime::OperationId>,
    pending_native_results: bool,
    native_children_unverified: bool,
    first_files: Option<(e_tui::input::PasteSubmission, PromptInput)>,
    file_recovery: Option<e_tui::input::InputState>,
    frontend: e_tui::FrontendKind,
    startup: Vec<AgentEvent>,
    continuation: Option<e_runtime::NativeContinuation>,
    local: Option<LocalConversation>,
    side_draft_touched: bool,
    first_send: Option<PromptInput>,
    first_admission: Option<FirstAdmission>,
    model_aliases: Option<config::ModelAliasSnapshot>,
    command_port: super::super::command_port::CommandPort,
    ports: AppRuntimePorts,
    presentation: e_tui::ui::Presentation,
    availability: Option<e_server::composition::pi::Availability>,
    spinner: Option<Instant>,
    ready: bool,
    failed: bool,
    failure: Option<String>,
    editor: Option<String>,
    artifact: Option<e_server::composition::pi::side::PreparedSideFile>,
    pending_config: Option<Config>,
    saved_preview_width: Option<e_tui::config::PaneWidthPercent>,
    resume_picker: Option<resume_picker::Picker>,
}

impl Conversation {
    fn open(
        id: SessionId,
        local: LocalConversation,
        config: &Config,
        detached: bool,
    ) -> anyhow::Result<Self> {
        Self::open_pane(id, Some(local), config, detached)
    }

    fn open_pane(
        id: SessionId,
        mut local: Option<LocalConversation>,
        config: &Config,
        detached: bool,
    ) -> anyhow::Result<Self> {
        let mut state = RuntimeState::default();
        let agent = local.as_ref().map_or(BackendId::Pi, |local| local.agent);
        let scoped = config.for_backend(agent.name());
        state.tui.config = scoped.clone();
        state.tui.interaction = e_tui::InteractionModel::new(&scoped);
        if let Some(local) = &mut local {
            local.hydrate(&mut state, detached)?;
        } else {
            state.frontend = agent.into();
            state.side_session_opening = true;
            state.session.history_exhausted = true;
        }
        let frontend = state.frontend;
        if local.is_some() {
            if config.has_unqualified_model_preferences() {
                state.push_system_message("Unqualified or ambiguous model marks, efforts and prompt macros are inactive. Recreate them in the intended agent.");
            }
            if let Some(error) = &config.key_mapping_error {
                state.push_error_message(error.clone());
            }
            if let Err(error) = config.file_opener.routes() {
                state.push_error_message(error);
            }
        }
        let mut ports = AppRuntimePorts {
            paste_files: local
                .as_ref()
                .and_then(|local| local.lease.clone())
                .map_or_else(
                    Default::default,
                    crate::composer_artifacts::ComposerArtifacts::new,
                ),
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
            discovery_count: 0,
            next_epoch: 0,
            projection_epoch: 0,
            projection_run: 0,
            active_plan: None,
            candidate: None,
            bridge: None,
            delegation: Default::default(),
            native_delivery: None,
            last_native_result_op: None,
            pending_native_results: false,
            native_children_unverified: false,
            first_files: None,
            file_recovery: None,
            frontend,
            startup: Vec::new(),
            continuation: None,
            local,
            side_draft_touched: false,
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
            resume_picker: None,
        })
    }

    fn local(&self) -> &LocalConversation {
        self.local.as_ref().expect("initialized conversation")
    }

    fn local_mut(&mut self) -> &mut LocalConversation {
        self.local.as_mut().expect("initialized conversation")
    }

    async fn checkpoint(&self) -> anyhow::Result<()> {
        if let Some(local) = &self.local {
            local.checkpoint(&self.state).await?;
        }
        Ok(())
    }

    async fn start(
        &mut self,
        options: &LaunchOptions,
        config: &Config,
        backend: BackendId,
    ) -> anyhow::Result<()> {
        let mut plan = LaunchPlan::reserve(self, options, backend, false).await?;
        plan.route = self.local().pending_route.clone();
        let candidate = self.spawn(options, config, plan, None).await?;
        self.install(candidate);
        Ok(())
    }

    async fn spawn(
        &self,
        options: &LaunchOptions,
        config: &Config,
        plan: LaunchPlan,
        seed: Option<SideSessionSeed>,
    ) -> anyhow::Result<Candidate> {
        use e_runtime::{LaunchPolicy, LaunchRequest, RuntimeFactory};
        let backend = plan.backend;
        let binding = plan.binding;
        let mut model_aliases = None;
        let bridge = if backend != BackendId::Dsh {
            Some(
                delegation::Bridge::start()
                    .await
                    .context("Start the application task bridge")?,
            )
        } else {
            None
        };
        let mut system_guidance = bridge.as_ref().map_or_else(Vec::new, |_| {
            e_runtime::delegation_guidance::parent_orchestration_sections(
                (backend == BackendId::Pi).then_some("resolve_model_alias"),
            )
        });
        if self.local().previous_workspace.is_some() {
            system_guidance.push("This conversation has switched worktrees. Its current working directory is authoritative. Treat historical file contents, paths and tool results as context from possibly different checkouts; verify files in the current checkout before acting.".into());
        }
        if backend != BackendId::Dsh {
            system_guidance.push(concat!(
                "In user-facing replies, prefer inline Markdown links for local files and web URLs.\n",
                "When you include a local file link, use [filename](path). Use the exact filename as the label, including its extension but no directories, description, or line numbers.\n",
                "If a description helps, write it before the link. If a line or column matters, mention it after the link as plain text.\n",
                "The destination must be the file path alone, with no :line, :line:column, or #L anchor. For paths containing spaces, use [filename](<path with spaces>).\n",
                "Web links may use descriptive labels. Keep links outside code spans and code blocks.\n",
                "In e, left-click copies the destination; middle-click or left double-click opens it.",
            ).into());
        }
        let history = if backend == BackendId::Pi {
            Arc::new(std::sync::Mutex::new(HistoryRecorder::Pi(
                execution_history_store::HistoryRecorder::new("e-pi"),
            )))
        } else {
            Arc::new(std::sync::Mutex::new(HistoryRecorder::Unavailable))
        };
        let continuation = plan.reuse.as_ref().map(|(_, native)| native.clone());
        let worker = match backend {
            BackendId::Pi => {
                let mut launch = options.pi.clone();
                launch.cwd = self.local().cwd.clone();
                launch.session = seed
                    .as_ref()
                    .and_then(|seed| seed.session_id.clone())
                    .or_else(|| {
                        continuation
                            .as_ref()
                            .map(|native| native.resume_ref.clone())
                    });
                launch.session_dir = plan.pi_dir.clone();
                launch.initial_route = plan.route.clone();
                launch.app_bridge = bridge.as_ref().map(delegation::Bridge::pi_launch);
                launch.system_guidance = system_guidance;
                let aliases = config::ModelAliasSnapshot::new(&config.for_backend(backend.name()))
                    .await
                    .context("prepare subagent model aliases")?;
                launch.model_aliases_file = Some(aliases.path().to_owned());
                model_aliases = Some(aliases);
                let history = Arc::clone(&history);
                Worker::Pi(SessionWorker::start_seeded(
                    binding,
                    launch,
                    Some(config::config_dir().join("compaction-model.json")),
                    move |event| history.lock().unwrap().project(event),
                    config.error_auto_retry,
                    seed,
                ))
            }
            BackendId::Dsh => {
                let factory = e_server::composition::dsh::runtime::DshFactory::new(
                    options.dsh_url.clone(),
                    config.default_mode.clone(),
                    crate::dsh::wire_frame_limit(
                        std::env::var("EAGENT_DSH_LEGACY_MAX_FRAME_MB")
                            .ok()
                            .as_deref(),
                    ),
                );
                Worker::Native(factory.open(LaunchRequest {
                    binding,
                    cwd: self.local().cwd.clone(),
                    continuation: None,
                    initial_route: plan.route.clone(),
                    policy: LaunchPolicy::FullAccess,
                    host_tools: Vec::new(),
                    host_mcp: None,
                    system_guidance: Vec::new(),
                })?)
            }
            _ => Worker::Native(options.native_launch(backend, &self.local().cwd).open(
                binding,
                continuation,
                plan.route.clone(),
                LaunchPolicy::FullAccess,
                bridge.as_ref().map(delegation::Bridge::host_mcp),
                system_guidance,
            )?),
        };
        Ok(Candidate {
            source_epoch: self
                .active_plan
                .as_ref()
                .map_or(0, |active| active.binding.epoch),
            plan,
            worker,
            bridge,
            aliases: model_aliases,
            history,
            events: Vec::new(),
            continuation: None,
            availability: None,
            capabilities: None,
            deadline: Instant::now() + std::time::Duration::from_secs(30),
        })
    }

    fn install(&mut self, candidate: Candidate) {
        self.frontend = candidate.plan.backend.into();
        self.projection_epoch = candidate.plan.binding.epoch;
        self.active_plan = Some(candidate.plan);
        self.projection_run = 0;
        self.worker = Some(candidate.worker);
        self.bridge = candidate.bridge;
        self.last_native_result_op = None;
        self.pending_native_results = false;
        self.model_aliases = candidate.aliases;
        if self.frontend == e_tui::FrontendKind::Pi {
            self.ports.history = candidate.history;
        }
        self.startup = candidate.events;
        self.native_children_unverified = false;
        self.continuation = candidate.continuation;
        self.availability = candidate.availability;
        if let Some(capabilities) = candidate.capabilities {
            self.command_port.set_native_ready(capabilities);
        }
    }

    fn refresh_startup_effort(
        &mut self,
        config: &Config,
        discovered: &[(BackendId, e_tui::model_picker::ModelDiscovery)],
        probes_pending: bool,
    ) {
        use e_tui::model_picker::{ModelDiscovery, ModelRouteIntent, ModelRouteTarget};
        let local = self.local_mut();
        if !local.resolve_startup_effort {
            return;
        }
        let backend = local.agent;
        let Some(route) = &mut local.pending_route else {
            local.resolve_startup_effort = false;
            return;
        };
        if !config.has_route_effort(backend, &route.provider, &route.model) {
            local.resolve_startup_effort = false;
            return;
        }
        let status = discovered
            .iter()
            .rev()
            .find(|(agent, _)| *agent == backend)
            .map(|(_, status)| status);
        if probes_pending
            && matches!(
                status,
                None | Some(ModelDiscovery::Cached {
                    refresh_error: None,
                    ..
                })
            )
        {
            return;
        }
        local.resolve_startup_effort = false;
        if let Some(status) = status {
            if let Some(model) = status
                .providers()
                .iter()
                .find(|p| p.id == route.provider)
                .and_then(|p| p.models.iter().find(|model| model.id == route.model))
            {
                route.reasoning_effort = config.route_effort(backend, &route.provider, model);
            }
        }
        let route = route.clone();
        self.state
            .lock()
            .unwrap()
            .set_pending_model_route(Some(ModelRouteIntent {
                backend,
                target: ModelRouteTarget::Exact(route),
            }));
    }

    async fn activate_if_requested(&mut self, options: &LaunchOptions, config: &Config) {
        if self.local().resolve_startup_effort {
            return;
        }
        let (backend, prompt) = {
            let mut state = self.state.lock().unwrap();
            (state.pending_backend, state.first_send.take())
        };
        let Some(backend) = backend else { return };
        if self.worker.is_some() {
            return;
        }
        let files = self.first_files.take();
        if prompt.is_none() && files.is_none() {
            return;
        }
        if self.failed {
            self.error("Agent startup failed. Choose a route in /model before retrying; your draft was not sent.");
            return;
        }
        if let Some(prompt) = &prompt {
            if let Err(error) = self.local().qualify(prompt) {
                self.error(error.to_string());
                return;
            }
        }
        let prepared = async {
            self.local_mut().materialize().await?;
            self.local().save_draft(&self.state).await
        }
        .await;
        if let Err(error) = prepared {
            self.error(format!("Could not prepare the first send: {error}"));
            return;
        }
        self.state.lock().unwrap().starting_backend = true;
        self.state
            .lock()
            .unwrap()
            .push_system_message(format!("Starting {}…", backend.name()));
        match self.start(options, config, backend).await {
            Ok(()) => {
                self.first_send = prompt;
                self.first_files = files;
            }
            Err(error) => {
                self.first_files = None;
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
            if let Some(local) = &mut self.local {
                local.page(&self.state).await;
            }
        }
        let file = actions.iter().find_map(|action| match action {
            e_tui::UiAction::PasteFile(e_tui::action::PasteEffect::Check(submission)) => {
                Some(submission.clone())
            }
            _ => None,
        });
        if let Some(submission) = file {
            actions.retain(|action| {
                !matches!(
                    action,
                    e_tui::UiAction::PasteFile(e_tui::action::PasteEffect::Check(_))
                )
            });
            if let Err(error) = self.accept_files(submission).await {
                self.error(format!("Draft not sent: {error}"));
            }
            scheduler.request(DirtyReason::Interactive, Instant::now());
        }
        if self.frontend == e_tui::FrontendKind::Pi
            && self.bridge.is_some()
            && actions.iter().any(changes_pi_session)
        {
            match self.local().lease().has_unsettled_tasks().await {
                Ok(false) => self.delegation.drop_receiver(),
                result => {
                    actions.retain(|action| !changes_pi_session(action));
                    self.error(match result {
                        Ok(_) => "Unsettled application tasks or results block native branch changes and reload; inspect /tasks".into(),
                        Err(error) => format!("Could not check application tasks before changing Pi resources: {error}"),
                    });
                }
            }
        }
        for action in &mut actions {
            if let e_tui::UiAction::PersistConfig(config) = action {
                *config = config.unscoped();
                self.pending_config = Some(config.clone());
                if let Some(width) = self.saved_preview_width {
                    config.message_pane_percent = width;
                }
            }
        }
        actions.retain(|action| {
            let e_tui::UiAction::Agent(request) = action else {
                return true;
            };
            let Some(result) = self.delegation.answer(request) else {
                return true;
            };
            if let Err(error) = result {
                self.error(error.to_string());
            }
            false
        });
        delegation::sync_interactions(&self.delegation, &mut self.state.lock().unwrap());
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
        use e_runtime::agent::{SessionEvent, TimelineEvent, TimelineFact};
        self.observe_native_children(event);
        if let AgentEvent::Session(SessionEvent::Attached(attached)) = event {
            if self
                .command_port
                .transcript()
                .as_ref()
                .is_none_or(|log| log.session() != attached.id)
            {
                self.reattach_pi_branch(attached)
                    .await
                    .map_err(|error| error.to_string())?;
            }
        }
        if let AgentEvent::Interaction(e_runtime::agent::InteractionEvent::CommandResult {
            id,
            ..
        }) = event
        {
            self.command_port.settle_pi_branch(id);
        }
        if matches!(event, AgentEvent::Timeline(TimelineEvent::Append(record)) if matches!(record.fact, TimelineFact::RunFinished))
            && self.frontend == e_tui::FrontendKind::Pi
        {
            if let (Some(plan), Some(log)) = (&self.active_plan, self.command_port.transcript()) {
                if let Some(native) = self
                    .local
                    .as_ref()
                    .and_then(|local| plan.pi_native(&local.cwd, log.session()))
                {
                    log.save_native(native)
                        .await
                        .map_err(|error| error.to_string())?;
                }
            }
        }
        let model = if matches!(
            event,
            AgentEvent::Interaction(e_runtime::agent::InteractionEvent::PromptAdmission {
                expects_run: true,
                ..
            })
        ) || matches!(event, AgentEvent::Timeline(TimelineEvent::Append(record)) if matches!(record.fact, TimelineFact::UserMessage { .. }))
        {
            let backend = BackendId::from_name(self.frontend.label()).expect("registered frontend");
            let state = self.state.lock().unwrap();
            let valid = |id: &str| {
                !id.trim().is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
            };
            state
                .catalogs
                .current_model
                .as_ref()
                .filter(|model| {
                    backend != BackendId::Dsh && valid(&model.provider) && valid(&model.model)
                })
                .map(|model| e_agent::storage::UsedModel {
                    backend,
                    provider: model.provider.clone(),
                    model: model.model.clone(),
                })
        } else {
            None
        };
        if let Some(log) = self.command_port.transcript() {
            let rejected = if self.frontend == e_tui::FrontendKind::Pi {
                log.pi_rejection(event)
                    .await
                    .map_err(|error| error.to_string())?
            } else {
                None
            };
            if let Some(text) = rejected {
                if let Some(input) = self.file_recovery.take() {
                    let mut state = self.state.lock().unwrap();
                    if state.interaction.input.buf.is_empty()
                        && state.interaction.input_page.is_none()
                    {
                        state.interaction.input = input;
                    } else {
                        state.push_error_message("File input rejected; the newer draft was kept. Recover the files with `e history paste`.");
                    }
                } else if self.first_admission.is_some() {
                    self.complete_first_admission(true);
                } else {
                    self.restore_rejected_prompt(PromptInput::text(text));
                }
                return Ok(());
            }
            if let Err(error) = log.observe(operation, event, model).await {
                self.error(format!("Application transcript requires recovery: {error}"));
            } else if log.admitted() {
                self.file_recovery = None;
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

    fn validate_startup<'a>(
        &self,
        plan: &LaunchPlan,
        events: &'a [AgentEvent],
        continuation: Option<&e_runtime::NativeContinuation>,
        application: bool,
    ) -> Result<&'a e_runtime::agent::AttachedSession, String> {
        use e_runtime::agent::{InteractionEvent, SessionEvent, TimelineEvent, TimelineFact};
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
        if application || self.state.lock().unwrap().side_session_opening {
            self.local()
                .confirm_attachment(attached)
                .map_err(|error| error.to_string())?;
            plan.confirm(attached, continuation, &self.local().cwd)
                .map_err(|error| error.to_string())?;
            if let Some(expected) = &plan.route {
                let current = events
                    .iter()
                    .rev()
                    .find_map(|event| match event {
                        AgentEvent::Catalog(e_runtime::agent::CatalogEvent::Models {
                            current,
                            ..
                        }) => Some(current.as_ref()),
                        _ => None,
                    })
                    .flatten();
                if !current.is_some_and(|actual| switching::matches_route(expected, actual)) {
                    return Err("The agent did not confirm the selected model and effort; no prompt was sent".into());
                }
            }
            if plan.backend == BackendId::Pi
                && (attached.provider.is_none() || attached.model.is_none())
            {
                return Err(
                    "Pi did not confirm a model for the fresh session; nothing was sent".into(),
                );
            }
        }
        if application
            && events.iter().any(|event| match event {
                AgentEvent::Timeline(TimelineEvent::Snapshot { records, truncated }) => {
                    plan.reuse.is_none()
                        && (*truncated
                            || records.iter().any(|record| {
                                matches!(
                                    record.fact,
                                    TimelineFact::UserMessage { .. }
                                        | TimelineFact::AssistantMessage { .. }
                                        | TimelineFact::ToolCall(_)
                                        | TimelineFact::ToolResult { .. }
                                )
                            }))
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
            })
        {
            return Err("Native startup did not confirm a fresh session; nothing was sent".into());
        }
        Ok(attached)
    }

    async fn finish_startup(&mut self, scheduler: &mut FrameScheduler) -> Result<bool, String> {
        use e_runtime::agent::{InteractionEvent, TimelineEvent, TimelineFact};
        let (application, side_opening) = {
            let state = self.state.lock().unwrap();
            (state.pending_backend.is_some(), state.side_session_opening)
        };
        let events = std::mem::take(&mut self.startup);
        if self.command_port.transcript().is_none() {
            let plan = self
                .active_plan
                .as_ref()
                .ok_or("Missing launch reservation")?;
            let attached =
                self.validate_startup(plan, &events, self.continuation.as_ref(), application)?;
            let ctx = self
                .prepare_context(plan)
                .await
                .map_err(|error| error.to_string())?;
            let (log, notice) = self
                .commit_binding(plan, attached, self.continuation.clone(), ctx)
                .await
                .map_err(|error| error.to_string())?;
            if side_opening && events.iter().any(|event| {
                matches!(event, AgentEvent::Timeline(TimelineEvent::Snapshot { records, truncated })
                    if *truncated || records.iter().any(|record| matches!(&record.fact,
                        TimelineFact::UserMessage { .. } | TimelineFact::AssistantMessage { .. }
                            | TimelineFact::ToolCall(_) | TimelineFact::ToolResult { .. })))
            }) {
                self.local()
                    .lease()
                    .keep_seeded_history()
                    .await
                    .map_err(|error| error.to_string())?;
            }
            *self.command_port.transcript() = Some(log);
            if let Some(text) = notice {
                self.state.lock().unwrap().push_centered_notice(text);
            }
        }
        for mut event in events {
            self.observe_native_children(&event);
            if application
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
        self.local_mut().pending_route = None;
        {
            let mut state = self.state.lock().unwrap();
            state.pending_backend = None;
            state.set_pending_model_route(None);
            state.starting_backend = false;
            state.workspace_unavailable = false;
        }
        if let Some((submission, expected)) = self.first_files.take() {
            if let Err(error) = self.send_files(&submission, Some(&expected)).await {
                self.error(format!("Draft not sent: {error}"));
            }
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
            state.admit_submission(&prompt, true);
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

    async fn accept_files(
        &mut self,
        submission: e_tui::input::PasteSubmission,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(self.frontend == e_tui::FrontendKind::Pi, "{} does not confirm host read access to paste files; switch to local Pi or remove the file chips", self.frontend.label());
        anyhow::ensure!(
            self.candidate.is_none() && !self.failed,
            "Wait for the agent to be ready"
        );
        if self.ready {
            return self.send_files(&submission, None).await;
        }
        anyhow::ensure!(
            self.worker.is_none() && !self.state.lock().unwrap().side_session_opening,
            "Wait for the agent to finish starting before sending file chips"
        );
        let lease = self
            .local()
            .lease
            .as_ref()
            .context("No saved file chips in this conversation")?;
        let (_, paths) = crate::composer_artifacts::resolve(lease, &submission).await?;
        let prompt = self.file_prompt(&submission, paths)?;
        self.local().qualify(&prompt)?;
        self.first_files = Some((submission, prompt));
        Ok(())
    }

    fn file_prompt(
        &self,
        submission: &e_tui::input::PasteSubmission,
        paths: Vec<String>,
    ) -> anyhow::Result<PromptInput> {
        let state = self.state.lock().unwrap();
        anyhow::ensure!(
            state.interaction.input_page.is_none() && state.interaction.input.search.is_none(),
            "Composer is no longer active"
        );
        state
            .interaction
            .input
            .resolve_paste_submission(submission, paths)
            .context("File draft changed or uses @ before a file chip; keep chips as plain paths and press Enter again")
    }

    async fn send_files(
        &mut self,
        submission: &e_tui::input::PasteSubmission,
        expected: Option<&PromptInput>,
    ) -> anyhow::Result<()> {
        self.idle_source_barrier(false)?;
        let (ids, paths) =
            crate::composer_artifacts::resolve(self.local().lease(), submission).await?;
        let prompt = self.file_prompt(submission, paths)?;
        self.local().qualify(&prompt)?;
        anyhow::ensure!(
            expected.is_none_or(|expected| expected == &prompt),
            "Draft changed while starting; press Enter again"
        );
        if let Err(error) = self.command_port.send_input(prompt.clone(), ids).await {
            self.command_port.take_rejection();
            anyhow::bail!("{error}");
        }
        let mut state = self.state.lock().unwrap();
        self.file_recovery = Some(state.interaction.input.clone());
        state.interaction.input.clear_after_first_send();
        state.admit_submission(&prompt, true);
        Ok(())
    }

    fn filter_live_event(&mut self, event: &mut AgentEvent) {
        if let Some(log) = self.command_port.transcript() {
            log.original_echo(event);
        }
        if let Some(plan) = &self.active_plan {
            if matches!(
                plan.backend,
                BackendId::Pi | BackendId::Codex | BackendId::Antigravity
            ) {
                if matches!(&event, AgentEvent::Timeline(e_runtime::agent::TimelineEvent::Append(record)) if matches!(record.fact, e_runtime::agent::TimelineFact::RunStarted))
                {
                    self.projection_run = self.projection_run.saturating_add(1);
                }
                switching::scope_timeline(self.projection_epoch, self.projection_run, event);
            }
        }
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
                if self.frontend == e_tui::FrontendKind::Dsh && code == "input-failed" =>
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
        if self
            .active_plan
            .as_ref()
            .is_none_or(|plan| plan.binding != event.binding)
        {
            return Ok(false);
        }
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
                    let settled = matches!(
                        event,
                        AgentEvent::Interaction(
                            e_runtime::agent::InteractionEvent::PromptSettlement {
                                confirmed: true,
                                ..
                            }
                        )
                    ) && self
                        .command_port
                        .transcript()
                        .as_ref()
                        .is_some_and(|log| log.owns(event_op));
                    self.observe(event_op, &event).await?;
                    self.observe_native_delivery(event_op, &event).await;
                    if settled {
                        self.state.lock().unwrap().pending_submissions.clear();
                    }
                    self.filter_live_event(&mut event);
                    if matches!(
                        event,
                        AgentEvent::Timeline(e_runtime::agent::TimelineEvent::Snapshot { .. })
                    ) {
                        return Ok(false);
                    }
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
                let delivery_error = self.owns_native_delivery(event_op);
                if delivery_error
                    || matches!(
                        error.kind,
                        RuntimeErrorKind::Transport
                            | RuntimeErrorKind::Uncertain
                            | RuntimeErrorKind::Cancelled
                    )
                {
                    self.finish_native_delivery(false).await;
                }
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
                } else if let Some(text) =
                    rejected.filter(|_| event_op != self.last_native_result_op)
                {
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

    fn cancel_switch(&mut self, cleanup: &mut tokio::task::JoinSet<WorkerCleanup>) -> bool {
        let Some(candidate) = self.candidate.take() else {
            return false;
        };
        switching::retire(candidate.worker, cleanup);
        self.state
            .lock()
            .unwrap()
            .push_system_message("Switch cancelled; source and draft retained");
        true
    }

    async fn terminal(
        &mut self,
        event: Event,
        size: TerminalSize,
        settings: Settings<'_>,
        options: &LaunchOptions,
        scheduler: &mut FrameScheduler,
    ) -> Result<(bool, Vec<e_tui::file_links::FileOpenerAction>), String> {
        let Settings {
            config,
            themes,
            theme,
        } = settings;
        let mut scoped = config.for_backend(self.frontend.label());
        let config = &mut scoped;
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
        let mut file_actions = Vec::new();
        let actions = actions
            .into_iter()
            .filter_map(|action| match action {
                e_tui::UiAction::FileOpener(action) => {
                    file_actions.push(action);
                    None
                }
                other => Some(other),
            })
            .collect();
        let task_action = {
            let mut state = self.state.lock().unwrap();
            state.interaction = interaction;
            state.app_task_action.take()
        };
        if let Some(action) = task_action.filter(|_| self.local.is_some()) {
            match self.app_task_command(action, options, config).await {
                Ok(Some(message)) => self.state.lock().unwrap().push_system_message(message),
                Ok(None) => {}
                Err(error) => self.error(error.to_string()),
            }
        }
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
                        loaded.for_backend(self.frontend.label()),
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
                    self.pending_config = Some(config.unscoped());
                }
                other => {
                    RuntimeController::apply_effect_result(other, &self.state, self.ports.now());
                }
            }
        }
        if let Some(action) = RuntimeController::take_clipboard_paste_action(&self.state) {
            let paste = execute_ui_actions(
                vec![action],
                &mut self.command_port,
                scheduler,
                &mut self.ports,
            )
            .await;
            for result in paste.completed {
                RuntimeController::apply_effect_result(result, &self.state, self.ports.now());
            }
        }
        if let Some(error) = execution.fatal {
            return Err(error);
        }
        Ok((execution.quit, file_actions))
    }

    fn finish_side(&mut self) {
        if let Some(artifact) = self.artifact.take() {
            artifact.commit();
        }
        let mut state = self.state.lock().unwrap();
        state.side_session_opening = false;
        if let Some(text) = self.editor.take().filter(|_| {
            !self.side_draft_touched
                && state.interaction.input.buf.is_empty()
                && state.interaction.input_page.is_none()
                && state.interaction.queue.is_empty()
        }) {
            state.interaction.input.restore_text(text);
        }
    }

    fn side_error(&self, error: impl std::fmt::Display) {
        let mut state = self.state.lock().unwrap();
        state.side_session_opening = false;
        state.side_session_failed = true;
        state.push_error_message(format!("Side session did not start: {error}"));
    }

    fn error(&self, error: impl Into<String>) {
        self.state.lock().unwrap().push_error_message(error.into());
    }

    async fn fail(&mut self, error: String) {
        if !self.ready
            && self
                .active_plan
                .as_ref()
                .is_some_and(|plan| plan.reuse.is_some())
        {
            self.error(
                "Saved native continuation could not be verified or reopened; nothing was sent.",
            );
        }
        if self.state.lock().unwrap().side_session_opening {
            self.side_error(&error);
        } else {
            self.error(error.clone());
        }
        self.failure = Some(error);
        self.failed = true;
        self.bridge = None;
        if let Some(candidate) = &mut self.candidate {
            candidate.bridge = None;
            candidate.worker.request_shutdown();
        }
        self.delegation.stop();
        if let Some(worker) = &self.worker {
            worker.request_shutdown();
        }
        self.finish_native_delivery(false).await;
        self.command_port = super::super::command_port::CommandPort::detached();
        self.first_send = None;
        self.first_files = None;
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
        state.stop_retry_activities();
        state.session.active_compaction = None;
        state.session.status = e_tui::SessionStatus::Idle;
    }

    fn shutdown(mut self) -> impl std::future::Future<Output = WorkerCleanup> {
        self.resume_picker = None;
        self.bridge = None;
        if let Some(candidate) = &mut self.candidate {
            candidate.bridge = None;
        }
        self.delegation.stop();
        self.shutdown_workers()
    }

    async fn shutdown_workers(mut self) -> WorkerCleanup {
        self.finish_native_delivery(false).await;
        self.ports.shell.shutdown().await;
        if let Some(mut candidate) = self.candidate.take() {
            let _ = candidate.worker.shutdown().await;
        }
        let result = match &mut self.worker {
            Some(worker) => match worker.shutdown().await {
                Err(error) if self.failure.as_deref() == Some(error.message.as_str()) => Ok(()),
                result => result,
            },
            None => Ok(()),
        };
        self.delegation.shutdown().await;
        let recovery = async {
            if let Some(lease) = self.local.as_ref().and_then(|local| local.lease.as_ref()) {
                lease.recover_tasks().await?;
                if result.is_ok() {
                    lease.discard_if_empty().await?;
                }
            }
            Ok::<_, e_agent::storage::Error>(())
        }
        .await
        .map_err(|error| {
            e_runtime::RuntimeError::new(
                e_runtime::RuntimeErrorKind::Uncertain,
                format!("Could not finalize application history on close: {error}"),
            )
        });
        let history = Arc::clone(&self.ports.history);
        let _ = tokio::task::spawn_blocking(move || history.lock().unwrap().shutdown()).await;
        if let Some(artifact) = self.artifact {
            artifact.cleanup().await;
        }
        result.and(recovery.map(|_| ()))
    }
}

fn changes_pi_session(action: &e_tui::UiAction) -> bool {
    matches!(action, e_tui::UiAction::Agent(request) if matches!(request.unwrapped(), AgentRequest::Command { line, .. }
        if matches!(line.split_whitespace().next(), Some("/fork" | "/clone" | "/reload"))))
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
    TaskBridge(delegation::Request),
    TaskProgress(delegation::Progress),
    ResumePicker(u64, resume_picker::Update),
    Candidate {
        epoch: u64,
        inbound: Option<Box<Inbound>>,
    },
}

async fn next_inbound(conversations: &mut [Conversation]) -> (SessionId, Inbound) {
    let Some((first, rest)) = conversations.split_first_mut() else {
        return std::future::pending().await;
    };
    tokio::select! {
        value = async { first.worker.as_mut().expect("guarded worker").recv().await }, if !first.failed && first.worker.is_some() => (first.id, value),
        value = async {
            let candidate = first.candidate.as_mut().expect("guarded switch candidate");
            let epoch = candidate.plan.binding.epoch;
            let inbound = tokio::time::timeout_at(candidate.deadline.into(), candidate.worker.recv()).await.ok().map(Box::new);
            Inbound::Candidate { epoch, inbound }
        }, if first.candidate.is_some() => (first.id, value),
        value = first.ports.shell.next() => (first.id, Inbound::Effect(value)),
        value = first.ports.paste_files.next() => (first.id, Inbound::Effect(value)),
        (generation, update) = resume_picker::Picker::next(&mut first.resume_picker) => (first.id, Inbound::ResumePicker(generation, update)),
        value = async { first.bridge.as_mut().expect("guarded bridge").recv().await }, if first.bridge.is_some() => (first.id, Inbound::TaskBridge(value)),
        value = first.delegation.next(first.native_delivery.as_ref().map(|offer| offer.deadline)) => (first.id, Inbound::TaskProgress(value)),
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

fn resume_command_prefix(state_dir: Option<&Path>) -> String {
    let Some(path) = state_dir else {
        return "e -r".into();
    };
    let path = path.to_string_lossy();
    #[cfg(windows)]
    let path = path
        // Windows PowerShell can misquote trailing backslashes in native arguments.
        .trim_end_matches(['\\', '/'])
        .replace('\'', "''")
        .replace('\u{2018}', "\u{2018}\u{2018}")
        .replace('\u{2019}', "\u{2019}\u{2019}")
        .replace('\u{201a}', "\u{201a}\u{201a}")
        .replace('\u{201b}', "\u{201b}\u{201b}");
    #[cfg(not(windows))]
    let path = path.replace('\'', "'\\''");
    format!("e --state-dir '{path}' -r")
}

pub(super) async fn run_frontend(
    options: LaunchOptions,
    local: LocalConversation,
    store: e_agent::storage::Store,
    mut config: Config,
    state_dir: Option<&Path>,
) -> anyhow::Result<()> {
    let timing_enabled = std::env::var("EAGENT_TIMING").as_deref() == Ok("1");
    let mut phases = e_tui::profile::PhaseTimers::new(timing_enabled);
    #[allow(unused_variables)]
    let _tracy = e_tui::profile::start_tracy(std::env::var("EAGENT_TRACY").as_deref() == Ok("1"));
    let mut themes = crate::pi::effects::load_themes(&crate::pi::config::themes_dir());
    config.resolved_theme = e_tui::theme::resolve(&config.theme, &themes);
    let mut theme = config.theme();
    phases.mark("config load");
    e_tui::syntax::warm_up();
    e_tui::syntax::start_gpu_worker();
    phases.mark("syntax warm-up");
    let mut workspace = SessionWorkspace::new(());
    let mut discovered = model_discovery::cached(&store).await;
    let mut conversations = vec![Conversation::open(
        workspace.focused(),
        local,
        &config,
        true,
    )?];
    let mut probes_started = !conversations[0].state.lock().unwrap().workspace_unavailable;
    let mut probes = if probes_started {
        model_discovery::start(&options, conversations[0].local().cwd.clone(), &store)
    } else {
        tokio::task::JoinSet::new()
    };
    let mut herdr = None;
    let sync_output = std::env::var("EAGENT_DISABLE_SYNC_OUTPUT").as_deref() != Ok("1");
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
    terminal
        .negotiate_graphics(&mut events, timing_enabled)
        .await;
    if terminal.graphics_capability().is_some() {
        terminal.enable_transcript_images(super::transcript_images::load);
    }
    terminal.set_herdr_fallback_cell_aspect(config.herdr_fallback_cell_aspect);
    phases.mark("terminal graphics negotiation");

    let mut frame_metrics = e_tui::profile::FrameMetrics::new(
        std::env::var("EAGENT_FRAME_TIMING").as_deref() == Ok("1"),
        240,
        120,
    );
    let mut pending_update = std::time::Duration::ZERO;
    let mut first_draw = true;
    let mut scheduler = FrameScheduler::new(Instant::now());
    let mut cleanup = tokio::task::JoinSet::new();
    let mut confirming: Option<SessionId> = None;
    let mut file_opener = file_opener_ui::FileOpenerUi::start(&config);
    let mut side_startup = None::<SideStartup>;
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
        let mut file_link_deadline = None;
        let file_modal = file_opener.validate_origin(&conversations);
        let mut selection_held = false;
        for slot in &mut conversations {
            if let Some(Worker::Pi(worker)) = &slot.worker {
                worker.set_error_auto_retry(config.error_auto_retry);
            }
            let mut state = slot.state.lock().unwrap();
            for (backend, status) in &discovered[slot.discovery_count..] {
                state.publish_model_discovery(*backend, status.clone());
                scheduler.request(DirtyReason::Content, Instant::now());
            }
            slot.discovery_count = discovered.len();
            if slot.frontend == e_tui::FrontendKind::Dsh {
                crate::dsh::tips::refresh_availability(&mut state);
            }
            if let Some(availability) = &slot.availability {
                crate::pi::tips::apply(availability, &mut state);
            }
            state.side_sessions_available = workspace.side().is_some()
                || slot
                    .availability
                    .as_ref()
                    .is_some_and(|available| available.side_sessions);
            if workspace.get(slot.id).is_none() {
                continue;
            }
            if state.side_session_opening {
                slot.side_draft_touched |=
                    !state.interaction.input.buf.is_empty() || !state.interaction.queue.is_empty();
            }
            let now = Instant::now();
            state.owned_editor_panes = file_opener.count();
            if file_modal || confirming.is_some() {
                state.cancel_file_link_gesture();
                state.interaction.mouse_selection.clear();
                state.interaction.pane_resize.cancel();
            }
            file_link_deadline =
                e_tui::reveal::earliest_deadline(file_link_deadline, state.file_link_deadline());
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
        let mut update_started = None;
        let file_opener_refresh = file_opener.refresh_deadline();
        tokio::select! {
            result = file_opener.next() => {
                file_opener.finish(result, &conversations, &mut config);
                for slot in &conversations {
                    let mut state = slot.state.lock().unwrap();
                    state.owned_editor_panes = file_opener.count();
                    if file_opener.prompt().is_some() {
                        state.cancel_file_link_gesture();
                        state.interaction.mouse_selection.clear();
                        state.interaction.pane_resize.cancel();
                    }
                }
                scheduler.request(DirtyReason::Interactive, Instant::now());
            }
            _ = wait_for_deadline(file_opener_refresh) => file_opener.refresh(),
            _ = wait_for_deadline(file_link_deadline) => {
                let now = Instant::now();
                for slot in &mut conversations {
                    let action = slot.state.lock().unwrap().take_file_link_copy(now);
                    if let Some(action) = action {
                        let execution = execute_ui_actions(vec![action], &mut slot.command_port, &mut scheduler, &mut slot.ports).await;
                        for result in execution.completed {
                            RuntimeController::apply_effect_result(result, &slot.state, now);
                        }
                        scheduler.request(DirtyReason::Interactive, Instant::now());
                    }
                }
            }
            result = probes.join_next(), if !probes.is_empty() => {
                if let Some(Ok((backend, result))) = result {
                    model_discovery::publish(&mut discovered, backend, result);
                }
            }
            result = SideStartup::next(&mut side_startup) => {
                if let Some(creation) = workspace.pending() {
                    let slot = conversations.iter_mut().find(|slot| slot.id == creation.session()).unwrap();
                    if let Err(error) = result.and_then(|launch| launch.install(slot)) {
                        workspace.settle_side(creation);
                        slot.side_error(error);
                    }
                    scheduler.request(DirtyReason::Content, Instant::now());
                }
            }
            (id, inbound) = next_inbound(&mut conversations) => {
                update_started = Some(Instant::now());
                let slot = conversations.iter_mut().find(|slot| slot.id == id).unwrap();
                match inbound {
                    Inbound::Worker(Some(envelope)) if envelope.session == id => match envelope.payload {
                        SessionWorkerEvent::Agent(mut event) => {
                            if !slot.ready {
                                if let Err(error) = slot.buffer_startup(*event) { slot.fail(error).await; }
                            } else {
                                if let Err(error) = slot.observe(None, &event).await {
                                    slot.fail(error).await;
                                } else if !matches!(*event, AgentEvent::Timeline(e_runtime::agent::TimelineEvent::Snapshot { .. })) {
                                    slot.filter_live_event(&mut event);
                                    slot.settle_first_admission(&event);
                                    match Box::pin(slot.agent((*event).into(), &mut scheduler)).await {
                                    Ok(true) => close = Some(id),
                                    Err(error) => slot.fail(error).await,
                                    _ => {}
                                } }
                            }
                        }
                        SessionWorkerEvent::Availability(value) => slot.availability = Some(value),
                        SessionWorkerEvent::Ready => {
                            match Box::pin(slot.finish_startup(&mut scheduler)).await {
                                Ok(true) => close = Some(id),
                                Ok(false) => {},
                                Err(error) => slot.fail(error).await,
                            }
                            if id == workspace.main().id() { phases.mark("Pi session ready"); }
                            if let Some(creation) = workspace.pending().filter(|creation| creation.session() == id && !slot.failed) {
                                if workspace.settle_side(creation) {
                                    slot.finish_side();
                                }
                            }
                        }
                        SessionWorkerEvent::SidePrepared { creation, result, artifact } => prepared = Some((creation, result, artifact)),
                        SessionWorkerEvent::Fatal(error) => slot.fail(error).await,
                    },
                    Inbound::Worker(_) => slot.fail("Pi session worker closed".into()).await,
                    Inbound::Native(None) => slot.fail("Native session worker closed".into()).await,
                    Inbound::Native(Some(event)) => match Box::pin(slot.native_event(event, &mut scheduler)).await {
                        Ok(true) => close = Some(id),
                        Ok(false) => {},
                        Err(error) => slot.fail(error).await,
                    },
                    Inbound::Candidate { epoch, inbound } => {
                        let side_preparing = workspace.pending().is_some_and(|creation| creation.source() == id);
                        match Box::pin(slot.candidate_event(epoch, inbound.map(|event| *event), side_preparing, &mut scheduler, &mut cleanup)).await {
                            Ok(true) => close = Some(id),
                            Ok(false) => {},
                            Err(error) => slot.fail(error).await,
                        }
                    }
                    Inbound::Effect(result) => {
                        RuntimeController::apply_effect_result(result, &slot.state, Instant::now());
                    }
                    Inbound::TaskBridge(request) => slot.bridge_request(request, &options, &config).await,
                    Inbound::TaskProgress(progress) => slot.task_progress(progress).await,
                    Inbound::ResumePicker(generation, update) => slot.apply_resume_picker(generation, update),
                }
                if let Some(creation) = workspace.pending().filter(|creation| slot.failed && creation.session() == id) {
                    workspace.settle_side(creation);
                    cleanup.spawn(side_startup::retire(slot.worker.take(), slot.artifact.take(), slot.failure.clone()));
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
                if matches!(&event, Event::Resize(..) | Event::FocusLost) {
                    for slot in &conversations {
                        let mut state = slot.state.lock().unwrap();
                        state.cancel_file_link_gesture();
                        state.interaction.mouse_selection.clear();
                    }
                }
                if let Event::Resize(width, height) = &event {
                    #[cfg(unix)]
                    terminal.refresh_graphics_cell_pixels(*width, *height);
                    area = Rect::new(0, 0, *width, *height);
                    size = TerminalSize { width: *width, height: *height };
                }
                let resize_area = allocate(&mut workspace, &mut conversations, area, &config);
                let divider_handled = if confirming.is_none() && !file_modal {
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
                    && confirming.is_none()
                    && workspace.pending().is_some_and(|creation| {
                        workspace.focused() == creation.session()
                            && conversations.iter().find(|slot| slot.id == creation.session()).is_some_and(|slot| {
                                let state = slot.state.lock().unwrap();
                                state.interaction.input_page.is_none() && !state.interaction.help_visible
                                    && state.interaction.input.search.is_none() && state.mcp.is_none()
                                    && state.reading.is_none() && state.history_page.is_none()
                            })
                    });
                if file_modal && confirming.is_none() {
                    file_opener.event(event, &conversations, &config);
                } else if divider_handled {
                    for slot in &mut conversations {
                        let mut state = slot.state.lock().unwrap();
                        state.cancel_file_link_gesture();
                        state.interaction.mouse_selection.clear();
                    }
                } else if cancel_creation {
                    close = Some(workspace.focused());
                } else if let Some(id) = confirming {
                    if let Event::Key(key) = event {
                        if key.kind != KeyEventKind::Release {
                            match key.code { KeyCode::Char('y' | 'Y') => { confirming = None; close = Some(id); close_confirmed = true; }, KeyCode::Esc | KeyCode::Char('n' | 'N') => confirming = None, _ => {} }
                        }
                    }
                } else {
                    let mut target = workspace.focused();
                    let mut focus_changed = false;
                    let mut focus_after_release = false;
                    let modal = conversations.iter().find(|slot| slot.id == target).is_some_and(|slot| { let state = slot.state.lock().unwrap(); state.interaction.help_visible || state.mcp.is_some() });
                    if !modal {
                        if let Event::Mouse(mouse) = &event {
                            if let Some(slot) = conversations.iter().find(|slot| workspace.get(slot.id).is_some() && slot.state.lock().unwrap().viewport.and_then(|view| view.main).is_some_and(|area| area.contains((mouse.column, mouse.row).into()))) {
                                target = slot.id;
                                if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                                    let link_hit = slot.presentation.selection_frame().has_link_at(mouse.column, mouse.row);
                                    if !link_hit {
                                        focus_changed = target != workspace.focused();
                                        let _ = workspace.focus(target);
                                    }
                                }
                            }
                        }
                    }
                    if matches!(&event, Event::Mouse(mouse) if matches!(mouse.kind, MouseEventKind::Drag(_) | MouseEventKind::Up(_) | MouseEventKind::Moved)) {
                        if let Some(captured) = conversations.iter().find(|slot| { let state = slot.state.lock().unwrap(); state.interaction.mouse_selection.is_dragging() || state.interaction.pane_resize.is_active() }) {
                            target = captured.id;
                            // Focusing a sibling changes its presentation context. Keep
                            // the pressed link's frame until this capture releases.
                            focus_after_release = !modal && matches!(&event, Event::Mouse(mouse) if mouse.kind == MouseEventKind::Up(MouseButton::Left));
                        }
                    }
                    let slot = conversations.iter_mut().find(|slot| slot.id == target).unwrap();
                    let cancelled = matches!(&event, Event::Key(key) if key.code == KeyCode::Esc && key.kind != KeyEventKind::Release)
                        && slot.cancel_switch(&mut cleanup);
                    if !focus_changed && !cancelled {
                        match Box::pin(slot.terminal(event, size, Settings { config: &mut config, themes: &mut themes, theme: &mut theme }, &options, &mut scheduler)).await {
                            Ok((quit, actions)) => {
                                if quit { close = Some(target); }
                                for action in actions { file_opener.action(action, slot, &config); }
                            }
                            Err(error) => slot.fail(error).await,
                        }
                    }
                    if focus_after_release {
                        let _ = workspace.focus(target);
                    }
                    command = slot.state.lock().unwrap().side_commands.pop_front().map(|command| (target, command));
                }
                scheduler.request(DirtyReason::Interactive, Instant::now());
            }
            _ = terminal.wait_for_graphics_change() => {
                scheduler.request(DirtyReason::Interactive, Instant::now());
            }
            _ = e_tui::syntax::gpu_highlights_changed() => {
                scheduler.request(DirtyReason::Content, Instant::now());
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
        let mut config_changed = false;
        for slot in &mut conversations {
            if let Some(updated) = slot.pending_config.take() {
                config = updated;
                config_changed = true;
            }
        }
        if config_changed {
            if terminal.set_herdr_fallback_cell_aspect(config.herdr_fallback_cell_aspect) {
                scheduler.request(DirtyReason::Interactive, Instant::now());
            }
            for slot in &mut conversations {
                if let Some(aliases) = &mut slot.model_aliases {
                    if let Err(error) = aliases
                        .update(&config.for_backend(slot.frontend.label()))
                        .await
                    {
                        slot.error(format!("Could not update subagent model aliases: {error}"));
                    }
                }
                let mut interaction = std::mem::take(&mut slot.state.lock().unwrap().interaction);
                RuntimeController::synchronize_config(
                    &config.for_backend(slot.frontend.label()),
                    &slot.state,
                    &mut interaction.input,
                    &mut theme,
                );
                slot.state.lock().unwrap().interaction = interaction;
            }
        }
        if let Some((creation, result, artifact)) = prepared {
            if let Some(startup) = side_startup
                .as_mut()
                .filter(|startup| startup.accepts(creation))
            {
                if matches!(result, SidePreparationResult::Cancelled)
                    && conversations
                        .iter()
                        .find(|slot| slot.id == creation.session())
                        .is_some_and(|slot| !slot.side_draft_touched)
                {
                    close = Some(creation.session());
                } else {
                    startup.prepared(result, artifact);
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
                        (|| -> anyhow::Result<()> {
                            anyhow::ensure!(
                                workspace.side().is_none(),
                                "Close the existing side session before creating another"
                            );
                            let source = conversations
                                .iter()
                                .find(|slot| slot.id == workspace.focused())
                                .unwrap();
                            let worker = source
                                .worker
                                .as_ref()
                                .context("Send a message before opening a native side session")?;
                            anyhow::ensure!(
                                source.ready
                                    && !source.failed
                                    && source
                                        .availability
                                        .as_ref()
                                        .is_some_and(|available| available.side_sessions),
                                "The current runtime does not support side sessions"
                            );
                            let creation = workspace.begin_side(kind, ())?;
                            let opened =
                                Conversation::open_pane(creation.session(), None, &config, false)
                                    .and_then(|side| {
                                        worker
                                            .prepare_side(creation)
                                            .map_err(anyhow::Error::msg)?;
                                        Ok(side)
                                    });
                            let side = match opened {
                                Ok(side) => side,
                                Err(error) => {
                                    workspace.settle_side(creation);
                                    let _ = workspace.close(creation.session());
                                    return Err(error);
                                }
                            };
                            let fullscreen = source.state.lock().unwrap().preview.fullscreen;
                            side.state.lock().unwrap().session.session_cwd =
                                Some(source.local().cwd.to_string_lossy().into_owned());
                            side_startup = Some(SideStartup::start(
                                creation,
                                source,
                                store.clone(),
                                options.clone(),
                                config.clone(),
                            ));
                            conversations.push(side);
                            let width = config.message_pane_percent;
                            preview_restore = Some(PreviewRestore { width, fullscreen });
                            config.message_pane_percent =
                                e_tui::config::PaneWidthPercent::from_basis_points(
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
                            Ok(())
                        })()
                        .map_err(|error| error.to_string())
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
                match slot.checkpoint().await {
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
                        || (state.side_session_opening && !state.interaction.input.buf.is_empty())
                };
                // A confirmed target remains stable even if a different conversation becomes focused.
                if busy && !close_confirmed {
                    confirming = Some(id);
                    workspace.split.cancel();
                } else {
                    confirming = None;
                    let slot = &conversations[index];
                    if let Err(error) = slot.checkpoint().await {
                        slot.error(format!("Cannot close without saving the composer: {error}"));
                        scheduler.request(DirtyReason::Interactive, Instant::now());
                        continue 'running;
                    }
                    if let Some(creation) = workspace
                        .pending()
                        .filter(|creation| creation.session() == id)
                    {
                        workspace.settle_side(creation);
                        if let Some(startup) = side_startup.take() {
                            startup.cancel(&conversations, &mut cleanup);
                        }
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
            if workspace.get(slot.id).is_none()
                || slot.local.is_none()
                || slot.state.lock().unwrap().side_session_opening
            {
                continue;
            }
            let side_preparing = workspace
                .pending()
                .is_some_and(|creation| creation.source() == slot.id);
            slot.sync_resume_picker(&store, state_dir);
            let resume = slot.state.lock().unwrap().resume_conversation.take();
            if let Some(resume) = resume {
                match Box::pin(slot.reopen_from_picker(
                    &resume,
                    &store,
                    &config,
                    workspace.pending().is_some(),
                ))
                .await
                {
                    Ok(Some(replacement)) => {
                        cleanup.spawn(std::mem::replace(slot, replacement).shutdown());
                        if !probes_started && !slot.state.lock().unwrap().workspace_unavailable {
                            probes =
                                model_discovery::start(&options, slot.local().cwd.clone(), &store);
                            probes_started = true;
                        }
                    }
                    Ok(None) => {}
                    Err(error) => slot.error(format!("Could not reopen conversation: {error:#}")),
                }
                scheduler.request(DirtyReason::Interactive, Instant::now());
            }
            let (worktree, workspace_unavailable) = {
                let mut state = slot.state.lock().unwrap();
                (state.worktree_command.take(), state.workspace_unavailable)
            };
            if let Some(target) = worktree {
                match slot
                    .worktree_command(&target, side_preparing, &mut cleanup)
                    .await
                {
                    Ok(message) => {
                        let mut state = slot.state.lock().unwrap();
                        let recovered = workspace_unavailable && !state.workspace_unavailable;
                        state.push_system_message(message);
                        drop(state);
                        if recovered && !probes_started {
                            probes =
                                model_discovery::start(&options, slot.local().cwd.clone(), &store);
                            probes_started = true;
                        }
                    }
                    Err(error) => slot.error(format!("{error:#}")),
                }
                scheduler.request(DirtyReason::Interactive, Instant::now());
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
                        slot.checkpoint().await?;
                        let backend = BackendId::from_name(slot.frontend.label())
                            .expect("registered frontend");
                        let preferred = startup_model::choose(&store, &config, None).await?;
                        let mut local = LocalConversation::open(
                            &store,
                            None,
                            slot.local().cwd.clone(),
                            backend,
                        )
                        .await?;
                        if let Some(preferred) = preferred {
                            local.set_startup_model(preferred);
                        }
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
            if let Err(error) = slot
                .select_route(&options, &config, side_preparing, &mut cleanup)
                .await
            {
                slot.error(error.to_string());
            }
            slot.refresh_startup_effort(&config, &discovered, !probes.is_empty());
            slot.activate_if_requested(&options, &config).await;
            if slot.failed || !slot.ready || confirming == Some(slot.id) {
                continue;
            }
            match slot.offer_native_result().await {
                Ok(true) => {
                    scheduler.request(DirtyReason::Content, Instant::now());
                    continue;
                }
                Ok(false) => {}
                Err(error) => slot.error(error.to_string()),
            }
            let effects = RuntimeController::dispatch_next_queued(&slot.state);
            if !effects.is_empty() {
                let execution = Box::pin(slot.effects(effects, &mut scheduler)).await;
                for result in execution.completed {
                    RuntimeController::apply_effect_result(result, &slot.state, Instant::now());
                }
                if let Some(error) = execution.fatal {
                    slot.fail(error).await;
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
        if let Some(creation) = workspace.pending() {
            if side_startup
                .as_ref()
                .is_some_and(|startup| !startup.source_is_current(&conversations))
            {
                workspace.settle_side(creation);
                if let Some(startup) = side_startup.take() {
                    startup.cancel(&conversations, &mut cleanup);
                }
                if let Some(side) = conversations
                    .iter_mut()
                    .find(|slot| slot.id == creation.session())
                {
                    side.side_error("Source session closed or changed during preparation");
                    side.bridge = None;
                    cleanup.spawn(side_startup::retire(
                        side.worker.take(),
                        side.artifact.take(),
                        None,
                    ));
                }
                scheduler.request(DirtyReason::Content, Instant::now());
            }
        } else if let Some(startup) = side_startup.take() {
            startup.cancel(&conversations, &mut cleanup);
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
            let mut file_opener_hits = None;
            let transaction = terminal.draw(|frame| {
                let area = frame.area();
                allocate(&mut workspace, &mut conversations, area, &config);
                let mut cursor = None;
                let mut selecting = false;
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
                        selecting |= interaction.mouse_selection.is_dragging();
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
                if selecting {
                    e_tui::ui::suppress_graphics(area);
                }
                if confirming.is_some() {
                    use ratatui::widgets::{Block, Borders, Clear, Paragraph};
                    let rect = Rect::new(
                        area.width.saturating_sub(58) / 2,
                        area.height.saturating_sub(3) / 2,
                        area.width.min(58),
                        3.min(area.height),
                    );
                    e_tui::ui::suppress_graphics(rect);
                    frame.render_widget(Clear, rect);
                    frame.render_widget(
                        Paragraph::new("Stop and close this busy conversation? [y/N]")
                            .block(Block::default().borders(Borders::ALL))
                            .style(theme.surface.base.style()),
                        rect,
                    );
                    cursor = None;
                } else if let Some(prompt) = file_opener.prompt() {
                    file_opener_hits = Some(prompt.render(frame, &theme, config.language));
                    cursor = None;
                }
                if confirming.is_some() || file_opener.prompt().is_some() {
                    for (_, candidate) in &mut candidates {
                        candidate.clear_file_opener_hits();
                    }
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
            file_opener.present(file_opener_hits);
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
            if terminal.images_deferred() {
                scheduler.request(DirtyReason::Content, Instant::now());
            }
        }
    }
    drop(file_opener);
    if let Some(startup) = side_startup.take() {
        startup.cancel(&conversations, &mut cleanup);
    }
    probes.shutdown().await;
    let mut history_ids = Vec::new();
    for local in conversations
        .iter()
        .filter(|slot| workspace.get(slot.id).is_some())
    {
        let Some(conversation) = &local.local else {
            continue;
        };
        match conversation.is_recoverable().await {
            Ok(true) => {
                history_ids.push(conversation.id().clone());
                if let Err(error) = conversation.save_draft(&local.state).await {
                    fatal.get_or_insert(format!("Could not save draft: {error}"));
                }
            }
            Ok(false) => (),
            Err(error) => {
                fatal.get_or_insert(format!("Could not check conversation history: {error}"));
            }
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
    let resume = resume_command_prefix(state_dir);
    for id in history_ids {
        println!("Resume with: {resume} {}", id.as_str());
    }
    if let Some(Some(herdr)) = herdr {
        herdr.shutdown().await;
    }
    if let Some(error) = fatal {
        bail!("{error}");
    }
    Ok(())
}
