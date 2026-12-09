use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{bail, Context};
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use e_agent::storage::{resolve_state_root, ConversationId, Store, TaskId};
use e_runtime::{
    agent::{InteractionEvent, ModelSelection, TimelineEvent, TimelineFact, TimelineRecord},
    local_ipc::{Endpoint, Reader, Writer},
    prompt_queue::{PendingPrompt, PromptDelivery},
    shared_session::{
        Action, AttachMode, AttachTarget, ChildDecision, ClientMessage, Control, Cursor,
        HistoryEntry, HistoryFact, Route, ServerMessage, Update,
    },
    AgentEvent, BackendId, Binding, PromptInput,
};
use e_tui::{
    input::InputState,
    key_mapping::Action as KeyAction,
    model_picker::{ModelRouteIntent, ModelRouteTarget},
    profile::PhaseTimers,
    runtime::{
        animation_active, animation_interval, execute_ui_actions, route_terminal_event,
        state::{AppTaskAction, LocalTranscriptEntry},
        tick_spinners, wait_for_deadline, AgentRequestPort, DirtyReason, FrameScheduler,
        ProductionTerminalEvents, RuntimeController, RuntimeState, RuntimeUiState,
        TerminalEventPort, TerminalFocus, TerminalOwner, TerminalRoute, TerminalUiState,
    },
    ui::{Presentation, RenderOverlays, TerminalSize},
    AgentRequest, Config, EffectResult, FrontendKind, InteractionModel, Theme, ThemeFile, UiAction,
};

use crate::{frontend_config as config, resume_picker::Picker, task_view};

mod child_decisions;
mod models;
mod private_drafts;
mod private_effects;
mod shell;
use child_decisions::ChildDecisions;
use private_drafts::{Drafts, CHECKPOINT_INTERVAL};
use private_effects::{FileOpener, PrivatePorts};
use shell::{LocalShell, PendingShell};

const WRITE_TIMEOUT: Duration = Duration::from_secs(3);
const ATTACH_TIMEOUT: Duration = Duration::from_secs(15);

fn timing_enabled() -> bool {
    std::env::var("EAGENT_TIMING").as_deref() == Ok("1")
}

pub async fn fresh(
    requested: Option<BackendId>,
    args: Vec<String>,
    state_dir: Option<PathBuf>,
    scratch: bool,
) -> anyhow::Result<()> {
    let mut phases = PhaseTimers::buffered(timing_enabled());
    let target = fresh_target(
        requested,
        args,
        state_dir.clone(),
        scratch,
        std::env::current_dir()?,
        BackendId::Pi,
        None,
    )
    .await?;
    phases.mark("resolve startup target");
    run(target, state_dir, phases).await
}

async fn fresh_target(
    requested: Option<BackendId>,
    args: Vec<String>,
    state_dir: Option<PathBuf>,
    scratch: bool,
    default_cwd: PathBuf,
    fallback_backend: BackendId,
    inherited_executable: Option<&(BackendId, PathBuf)>,
) -> anyhow::Result<AttachTarget> {
    if scratch && args.iter().any(|arg| arg == "--cwd") {
        bail!("e new chooses its own workspace; --cwd cannot be supplied");
    }
    let required = requested.or_else(|| match args.as_slice() {
        [] => None,
        [flag, _] if flag == "--cwd" => None,
        _ => Some(BackendId::Pi),
    });
    let store = e_agent::storage::Store::open(state_dir.clone()).await?;
    let config = config::load();
    let preferred = crate::startup_model::choose(&store, &config, required).await?;
    let backend = preferred
        .as_ref()
        .map(|m| m.backend)
        .or(requested)
        .unwrap_or(fallback_backend);
    let route = if let Some(model) = preferred {
        let effort = if config.has_route_effort(backend, &model.provider, &model.model) {
            store
                .detached_model_catalogs()
                .await?
                .into_iter()
                .find(|(agent, _)| *agent == backend)
                .and_then(|(_, providers)| providers.into_iter().find(|p| p.id == model.provider))
                .and_then(|p| p.models.into_iter().find(|m| m.id == model.model))
                .and_then(|m| config.route_effort(backend, &model.provider, &m))
        } else {
            None
        };
        Some(e_runtime::agent::ModelSelection {
            provider: model.provider,
            model: model.model,
            reasoning_effort: effort,
        })
    } else {
        None
    };
    if backend == BackendId::Dsh {
        return Ok(AttachTarget::NewDsh {
            cwd: (!scratch).then_some(default_cwd),
            url: crate::dsh::parse_url(args)?,
            mode: config.default_mode,
        });
    }
    let (mut cwd, mut executable, mut project_approval) = (None, None, None);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let target = match (backend, arg.as_str()) {
            (BackendId::Pi, "--approve" | "--no-approve") => {
                project_approval = Some(arg == "--approve");
                continue;
            }
            (_, "--cwd") => &mut cwd,
            (BackendId::Codex | BackendId::Antigravity, "--executable")
            | (BackendId::Pi, "--pi") => &mut executable,
            _ => bail!("unsupported shared {} option `{arg}`", backend.name()),
        };
        if target.is_some() {
            bail!("{arg} may only be supplied once");
        }
        *target = Some(PathBuf::from(
            args.next()
                .with_context(|| format!("{arg} requires a path"))?,
        ));
    }
    let cwd = if scratch {
        None
    } else {
        let path = match cwd {
            Some(path) => std::path::absolute(path)?,
            None => default_cwd,
        };
        anyhow::ensure!(
            path.is_dir(),
            "the workspace directory does not exist: {}",
            path.display()
        );
        Some(path)
    };
    let executable_env = match backend {
        BackendId::Pi => "EAGENT_PI_EXECUTABLE",
        BackendId::Codex => "EAGENT_CODEX_EXECUTABLE",
        BackendId::Antigravity => "EAGENT_ANTIGRAVITY_EXECUTABLE",
        _ => bail!("Unsupported shared-session backend"),
    };
    let executable = executable
        .or_else(|| {
            inherited_executable
                .filter(|(agent, _)| *agent == backend)
                .map(|(_, path)| path.clone())
        })
        .or_else(|| std::env::var_os(executable_env).map(PathBuf::from));
    if executable.as_ref().is_some_and(|path| !path.is_absolute()) {
        bail!(
            "the shared {} executable must be an absolute path",
            backend.name()
        );
    }
    let target = match backend {
        BackendId::Pi => AttachTarget::NewPi {
            project_approval,
            cwd,
            executable,
            route,
        },
        BackendId::Antigravity => AttachTarget::NewAntigravity {
            cwd,
            executable,
            route,
        },
        BackendId::Codex => AttachTarget::NewCodex {
            cwd,
            executable,
            route,
        },
        _ => bail!("Unsupported shared-session backend"),
    };
    Ok(target)
}

pub async fn resume(id: ConversationId, state_dir: Option<PathBuf>) -> anyhow::Result<()> {
    run(
        AttachTarget::Existing {
            conversation: id.as_str().to_owned(),
            cursor: None,
        },
        state_dir,
        PhaseTimers::buffered(timing_enabled()),
    )
    .await
}

struct Attachment {
    reader: Reader,
    writer: Writer,
    worktree_discovery_us: Option<u64>,
    conversation: String,
    backend: BackendId,
    route: Option<ModelSelection>,
    cwd: PathBuf,
    title: String,
    seed_draft: Option<String>,
    stream: String,
    sequence: u64,
    control: Control,
    binding: Option<Binding>,
    page: Option<HistoryPage>,
    events: Vec<AgentEvent>,
    children: Vec<ChildDecision>,
    prompts: Vec<String>,
    steering: Option<String>,
}

struct HistoryPage {
    before: Option<u64>,
    entries: Vec<HistoryEntry>,
}

async fn attach(endpoint: &Endpoint, target: AttachTarget) -> anyhow::Result<Attachment> {
    attach_timed(endpoint, target, &mut PhaseTimers::default()).await
}

async fn attach_timed(
    endpoint: &Endpoint,
    target: AttachTarget,
    phases: &mut PhaseTimers,
) -> anyhow::Result<Attachment> {
    let (mut reader, mut writer) = endpoint
        .connect_or_launch()
        .await
        .context("connect to shared e-server")?
        .split();
    phases.mark("IPC connect/launch and handshake");
    send(&mut writer, ClientMessage::Attach { target }).await?;
    tokio::time::timeout(ATTACH_TIMEOUT, async {
        let ServerMessage::Attached {
            conversation,
            backend,
            route,
            cwd,
            title,
            seed_draft,
            stream,
            mode,
            sequence,
            control,
            binding,
            before,
            worktree_discovery_us,
        } = receive_initial(&mut reader).await?
        else {
            bail!("Expected shared session attachment");
        };
        let mut events = Vec::new();
        let mut children = None;
        let mut prompts = None;
        let mut steering = None;
        let page = if matches!(mode, AttachMode::Resume) {
            None
        } else {
            let ServerMessage::History {
                before: page_before,
                entries,
            } = receive_initial(&mut reader).await?
            else {
                bail!("Expected initial shared session history");
            };
            anyhow::ensure!(before == page_before, "Mismatched initial history cursor");
            if let AttachMode::Snapshot {
                durable_through,
                state_events,
            } = mode
            {
                anyhow::ensure!(
                    entries
                        .iter()
                        .all(|entry| entry.sequence <= durable_through),
                    "History crosses the snapshot watermark"
                );
                for _ in 0..state_events {
                    match receive_initial(&mut reader).await? {
                        ServerMessage::SnapshotEvent { event } => events.push(event),
                        ServerMessage::SnapshotChildDecisions { decisions }
                            if binding.is_some() && children.is_none() =>
                        {
                            children = Some(decisions)
                        }
                        ServerMessage::SnapshotPromptQueue { prompts: queued }
                            if prompts.is_none() =>
                        {
                            prompts = Some(queued);
                        }
                        ServerMessage::SnapshotSteering { text }
                            if binding.is_some() && steering.is_none() =>
                        {
                            steering = Some(text);
                        }
                        _ => bail!("Expected shared session snapshot state"),
                    }
                }
            }
            Some(HistoryPage { before, entries })
        };
        Ok(Attachment {
            reader,
            writer,
            worktree_discovery_us,
            conversation,
            backend,
            route,
            cwd,
            title,
            seed_draft,
            stream,
            sequence,
            control,
            binding,
            page,
            events,
            children: children.unwrap_or_default(),
            prompts: prompts.unwrap_or_default(),
            steering,
        })
    })
    .await
    .context("timed out attaching to the shared session")?
}

async fn reconnect(
    endpoint: &Endpoint,
    conversation: String,
    cursor: Cursor,
) -> anyhow::Result<Attachment> {
    let attempt = || {
        attach(
            endpoint,
            AttachTarget::Existing {
                conversation: conversation.clone(),
                cursor: Some(cursor.clone()),
            },
        )
    };
    for delay in [250, 1000] {
        if let Ok(attachment) = attempt().await {
            return Ok(attachment);
        }
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
    attempt().await
}

async fn run(
    target: AttachTarget,
    state_dir: Option<PathBuf>,
    mut phases: PhaseTimers,
) -> anyhow::Result<()> {
    let endpoint = Endpoint::new(resolve_state_root(state_dir)?)?;
    phases.mark("resolve private IPC endpoint");
    let executable = match &target {
        AttachTarget::NewPi { executable, .. } => {
            executable.clone().map(|path| (BackendId::Pi, path))
        }
        AttachTarget::NewCodex { executable, .. } => {
            executable.clone().map(|path| (BackendId::Codex, path))
        }
        AttachTarget::NewAntigravity { executable, .. } => executable
            .clone()
            .map(|path| (BackendId::Antigravity, path)),
        _ => None,
    };
    let attached = attach_timed(&endpoint, target, &mut phases).await?;
    phases.mark("IPC attach and initial snapshot");
    if timing_enabled() {
        let elapsed = attached.worktree_discovery_us.map_or_else(
            || "not run".into(),
            |us| format!("{:.2} ms", us as f64 / 1000.0),
        );
        eprintln!("[e timing] worktree discovery (within attach): {elapsed}");
    }
    let (config, themes) = private_effects::load_config();
    let (mut drafts, warning) = match Drafts::from_env(endpoint.state_dir()) {
        Ok(drafts) => (drafts, None),
        Err(error) => (
            None,
            Some(format!("Private drafts are memory-only: {error}")),
        ),
    };
    let mut private_inputs = HashMap::new();
    let (mut client, reader) = new_client(
        attached,
        config,
        themes,
        drafts.as_mut(),
        &mut private_inputs,
    )
    .await?;
    if let Some(warning) = warning {
        client.notice(warning);
    }
    phases.mark("frontend configuration and state");
    let result = client
        .run_terminal(
            &endpoint,
            &mut phases,
            reader,
            executable,
            &mut drafts,
            &mut private_inputs,
        )
        .await;
    phases.flush();
    client.shell.runner.shutdown().await;
    if let Some(writer) = &mut client.writer {
        let _ = send(writer, ClientMessage::Detach).await;
    }
    let checkpoint = client.checkpoint_draft(drafts.as_mut());
    result
        .and(checkpoint)
        .with_context(|| format!("Shared session {}", client.conversation.as_str()))
}

async fn new_client(
    attached: Attachment,
    config: Config,
    themes: Vec<ThemeFile>,
    drafts: Option<&mut Drafts>,
    private_inputs: &mut HashMap<ConversationId, InputState>,
) -> anyhow::Result<(Client, Reader)> {
    let Attachment {
        reader,
        writer,
        conversation,
        backend,
        route,
        cwd,
        title,
        seed_draft,
        stream,
        sequence,
        control,
        binding,
        page,
        events,
        children,
        prompts,
        steering,
        ..
    } = attached;
    let page = page.context("Cannot resume an uncached stream")?;
    let frontend = frontend(backend);
    let config = config.for_backend(backend.name());
    let theme = config.theme();
    let mut state = RuntimeState::default();
    state.application_conversation = true;
    state.frontend = frontend;
    state.pending_backend = binding.is_none().then_some(backend);
    state.set_pending_model_route(binding.is_none().then(|| route_intent(backend, route)));
    state.tui.config = config.clone();
    state.tui.interaction = InteractionModel::new(&config);
    // Leave one local recovery slot without changing the persisted preference.
    state.interaction.input.history_limit = config.history_limit.max(1);
    state.session.session_cwd = Some(cwd.to_string_lossy().into_owned());
    state.session.session_title = Some(title);
    let shell = LocalShell::default();
    state.shell.name = shell.runner.name();
    let mut client = Client {
        conversation: ConversationId::parse(&conversation)?,
        backend,
        cwd,
        switching: false,
        state: Arc::new(Mutex::new(state)),
        config,
        themes,
        theme,
        file_opener: FileOpener::default(),
        shell,
        stream,
        sequence,
        control,
        binding,
        before: None,
        next_id: 1,
        pending: None,
        question: None,
        children: ChildDecisions::default(),
        queued: queue_projection(prompts, steering),
        writer: Some(writer),
    };
    client.apply_preamble(page, events).await?;
    let mut input = std::mem::replace(
        &mut client.state.lock().unwrap().interaction.input,
        e_tui::input::InputState::new(&client.config),
    );
    if let Some(mut previous) = private_inputs.remove(&client.conversation) {
        private_effects::refresh_input_config(&mut previous, &client.config);
        input = previous;
    } else {
        let legacy = seed_draft.as_deref();
        let restored = match drafts {
            Some(drafts) => drafts.restore(&mut input, &client.conversation, legacy),
            None => private_drafts::restore_legacy(&mut input, &client.conversation, legacy),
        };
        if let Err(error) = restored {
            client.error(format!("Could not restore the private draft: {error}"));
        }
    }
    client.state.lock().unwrap().interaction.input = input;
    client
        .children
        .replace(children, &mut client.state.lock().unwrap());
    client.notice(format!(
        "Shared {} session {conversation} · {} · F12: take control",
        backend.name(),
        role(control)
    ));
    Ok((client, reader))
}

async fn receive_initial(reader: &mut Reader) -> anyhow::Result<ServerMessage> {
    match reader
        .recv()
        .await?
        .context("e-server disconnected during attach")?
    {
        ServerMessage::Error { message } => bail!("Shared session attach failed: {message}"),
        message => Ok(message),
    }
}

async fn send(writer: &mut Writer, message: ClientMessage) -> anyhow::Result<()> {
    tokio::time::timeout(WRITE_TIMEOUT, writer.send(&message))
        .await
        .context("timed out writing to e-server")??;
    Ok(())
}

fn frontend(backend: BackendId) -> FrontendKind {
    match backend {
        BackendId::Codex => FrontendKind::Codex,
        BackendId::Pi => FrontendKind::Pi,
        BackendId::Antigravity => FrontendKind::Antigravity,
        BackendId::Dsh => FrontendKind::Dsh,
    }
}

fn route_intent(backend: BackendId, model: Option<ModelSelection>) -> ModelRouteIntent {
    ModelRouteIntent {
        backend,
        target: model.map_or(ModelRouteTarget::BackendDefault, ModelRouteTarget::Exact),
    }
}

fn role(control: Control) -> &'static str {
    if control.controller {
        "controller"
    } else {
        "observer"
    }
}

fn queue_projection(prompts: Vec<String>, steering: Option<String>) -> Vec<PendingPrompt> {
    steering
        .into_iter()
        .map(|text| PendingPrompt::new(PromptInput::text(text), PromptDelivery::Asap))
        .chain(
            prompts
                .into_iter()
                .map(|text| PendingPrompt::new(PromptInput::text(text), PromptDelivery::AfterTurn)),
        )
        .collect()
}

struct Pending {
    id: u64,
    route_source: Option<(u64, Binding)>,
    prompt: Option<PromptInput>,
    draft_unchanged: bool,
    dismissed_task: Option<String>,
    shell: Option<PendingShell>,
}

struct Client {
    conversation: ConversationId,
    backend: BackendId,
    cwd: PathBuf,
    switching: bool,
    state: Arc<Mutex<RuntimeState>>,
    config: Config,
    themes: Vec<ThemeFile>,
    theme: Theme,
    file_opener: FileOpener,
    shell: LocalShell,
    stream: String,
    sequence: u64,
    control: Control,
    binding: Option<Binding>,
    before: Option<u64>,
    next_id: u64,
    pending: Option<Pending>,
    question: Option<AgentEvent>,
    children: ChildDecisions,
    queued: Vec<PendingPrompt>,
    writer: Option<Writer>,
}

impl Client {
    async fn run_terminal(
        &mut self,
        endpoint: &Endpoint,
        phases: &mut PhaseTimers,
        reader: Reader,
        executable: Option<(BackendId, PathBuf)>,
        drafts: &mut Option<Drafts>,
        private_inputs: &mut HashMap<ConversationId, InputState>,
    ) -> anyhow::Result<()> {
        let sync_output = std::env::var("EAGENT_DISABLE_SYNC_OUTPUT").as_deref() != Ok("1");
        #[cfg(windows)]
        let (mut terminal, mut events) = (
            TerminalOwner::new_with_options(
                e_agent::windows_input::enable_virtual_terminal_input,
                sync_output,
            )?,
            ProductionTerminalEvents::new(e_agent::windows_input::native_mods),
        );
        #[cfg(not(windows))]
        let (mut terminal, mut events) = (
            TerminalOwner::new_with_options(|| Ok(()), sync_output)?,
            ProductionTerminalEvents::new(),
        );
        phases.mark("terminal setup");
        terminal.negotiate_graphics(&mut events, false).await;
        phases.mark("terminal graphics negotiation");
        terminal.enable_transcript_images(crate::transcript_images::load);
        e_tui::syntax::warm_up();
        phases.mark("syntax warm-up");
        let mut presentation = Presentation::default();
        let mut scheduler = FrameScheduler::new(Instant::now());
        let mut spinner = None;
        let mut reader = Some(reader);
        let mut recovery = None;
        let mut uncertain = None;
        let mut picker = None;
        let mut reopening = None;
        let mut checkpoint_at = drafts
            .as_ref()
            .map(|_| Instant::now() + CHECKPOINT_INTERVAL);
        let mut models = tokio::task::JoinSet::new();
        let mut first_draw = true;
        loop {
            let now = Instant::now();
            if terminal.set_herdr_fallback_cell_aspect(self.config.herdr_fallback_cell_aspect) {
                scheduler.request(DirtyReason::Content, now);
            }
            Picker::sync(&mut picker, &self.state, Some(endpoint.state_dir()), || {
                (self.conversation.clone(), self.cwd.clone())
            });
            if self.writer.is_none() && reader.take().is_some() {
                self.shell.runner.cancel_active();
                self.shell.hold = None;
                uncertain = self.pending.take().map(|pending| {
                    let message = format!(
                        "Request {} has no reply; outcome unknown. It was not retried.",
                        pending.id
                    );
                    self.recover_draft(pending, message)
                });
                self.state.lock().unwrap().session.history_loading = false;
                self.notice(match &uncertain {
                    Some(message) => {
                        format!("Shared session disconnected; reconnecting… {message}")
                    }
                    None => "Shared session disconnected; reconnecting…".into(),
                });
                recovery = Some(Box::pin(reconnect(
                    endpoint,
                    self.conversation.as_str().to_owned(),
                    self.cursor(),
                )));
                scheduler.request(DirtyReason::Content, now);
            }
            self.children.show(&mut self.state.lock().unwrap());
            RuntimeController::reconcile_presentation(
                &self.state,
                &presentation,
                &mut scheduler,
                now,
            );
            if scheduler.take_due(now).is_some() {
                self.draw(&mut terminal, &mut presentation)?;
                scheduler.complete(Instant::now());
                if terminal.images_deferred() {
                    scheduler.request(DirtyReason::Content, Instant::now());
                }
                if std::mem::take(&mut first_draw) {
                    phases.mark("first draw and submit");
                    e_tui::syntax::start_gpu_worker();
                    models = models::probe(
                        endpoint.state_dir().to_owned(),
                        self.cwd.clone(),
                        executable.clone(),
                    );
                }
            }
            let size = terminal.size()?;
            let size = TerminalSize {
                width: size.width,
                height: size.height,
            };
            let presentation_deadline = {
                let state = self.state.lock().unwrap();
                if animation_active(&state, now) {
                    spinner.get_or_insert(now);
                } else {
                    spinner = None;
                }
                [
                    spinner,
                    state.reveal_deadline(),
                    state
                        .interaction
                        .notice
                        .deadline(self.config.copy_toast_secs),
                    state.file_link_deadline(),
                ]
                .into_iter()
                .flatten()
                .min()
            };
            tokio::select! {
                msg = async { reader.as_mut().unwrap().recv::<ServerMessage>().await }, if reader.is_some() => {
                    match msg {
                        Ok(Some(ServerMessage::Update { sequence, .. })) if self.sequence.checked_add(1) != Some(sequence) => {
                            self.writer = None;
                        }
                        Ok(Some(msg)) => {
                            let prompt_reply = matches!(msg, ServerMessage::Reply { .. }) &&
                                self.pending.as_ref().is_some_and(|pending| pending.prompt.is_some());
                            if self.inbound(msg).await? { break; }
                            if prompt_reply {
                                self.try_checkpoint_draft(drafts.as_mut());
                            }
                        },
                        Ok(None) | Err(_) => self.writer = None,
                    }
                    scheduler.request(DirtyReason::Content, Instant::now());
                }
                attached = async { recovery.as_mut().unwrap().await }, if recovery.is_some() => {
                    recovery = None;
                    match attached {
                        Ok(attachment) => {
                            reader = Some(self.install_reconnect(attachment).await?);
                            self.notice(format!("Shared session reconnected · {}", role(self.control)));
                            if let Some(message) = uncertain.take() {
                                self.error(message);
                            }
                        }
                        Err(error) => {
                            self.error(format!("Could not reconnect: {error:#}. Reopen with resume {}.", self.conversation.as_str()));
                            if let Some(message) = uncertain.take() {
                                self.error(message);
                            }
                        }
                    }
                    scheduler.request(DirtyReason::Content, Instant::now());
                }
                attached = async { reopening.as_mut().unwrap().await }, if reopening.is_some() => {
                    reopening = None;
                    self.switching = false;
                    let replacement = match attached {
                        Ok(attached) => new_client(attached, self.config.clone(), self.themes.clone(), drafts.as_mut(), private_inputs).await,
                        Err(error) => Err(error),
                    };
                    match replacement {
                        Ok((replacement, replacement_reader)) => {
                            if let Err(error) = self.checkpoint_draft(drafts.as_mut()) {
                                replacement.error(format!("Could not save the previous private draft: {error}"));
                            }
                            let input = std::mem::take(&mut self.state.lock().unwrap().interaction).input;
                            private_inputs.insert(self.conversation.clone(), input);
                            checkpoint_at = drafts.as_ref().map(|_| Instant::now() + CHECKPOINT_INTERVAL);
                            recovery = None;
                            uncertain = None;
                            // Dropping both old socket halves detaches only this frontend.
                            reader = Some(replacement_reader);
                            *self = replacement;
                            models = models::probe(endpoint.state_dir().to_owned(), self.cwd.clone(), None);
                            presentation = Presentation::default();
                            spinner = None;
                        }
                        Err(error) => self.error(format!("Could not reopen conversation: {error:#}")),
                    }
                    scheduler.request(DirtyReason::Content, Instant::now());
                }
                result = self.shell.runner.next() => {
                    self.complete_local_shell(result).await;
                    scheduler.request(DirtyReason::Content, Instant::now());
                }
                result = self.file_opener.finish() => {
                    if let Err(error) = result {
                        self.error(error);
                        scheduler.request(DirtyReason::Content, Instant::now());
                    }
                }
                result = models.join_next(), if !models.is_empty() => {
                    if let Some(Ok((backend, result))) = result {
                        self.state.lock().unwrap().publish_model_discovery(backend, result);
                        scheduler.request(DirtyReason::Content, Instant::now());
                    }
                }
                (generation, update) = Picker::next(&mut picker) => {
                    Picker::apply(&self.state, generation, update);
                    scheduler.request(DirtyReason::Content, Instant::now());
                }
                event = events.next_event() => {
                    let Some(event) = event else { break };
                    let event = event.map_err(anyhow::Error::msg)?;
                    #[cfg(unix)]
                    if let Event::Resize(columns, rows) = &event {
                        terminal.refresh_graphics_cell_pixels(*columns, *rows);
                    }
                    if self.terminal(event, size, &presentation, endpoint.state_dir(), drafts.as_mut()).await? { break; }
                    if drafts.is_some() {
                        checkpoint_at.get_or_insert_with(|| Instant::now() + CHECKPOINT_INTERVAL);
                    }
                    let (new, resume) = {
                        let mut state = self.state.lock().unwrap();
                        (std::mem::take(&mut state.open_new_conversation), state.resume_conversation.take())
                    };
                    if new || resume.is_some() {
                        let target = if let Some(id) = resume {
                            self.reopen_target(&id)
                        } else if self.switching || self.pending.is_some() || self.local_shell_busy() || !self.state.lock().unwrap().is_fully_idle() || !self.queued.is_empty() {
                            Err(anyhow::anyhow!("Wait for current work before opening a new conversation"))
                        } else {
                            fresh_target(None, vec![], Some(endpoint.state_dir().to_owned()), false, self.cwd.clone(), self.backend, executable.as_ref()).await.map(Some)
                        };
                        match target {
                            Ok(Some(target)) => {
                                self.switching = true;
                                reopening = Some(Box::pin(attach(endpoint, target)));
                            }
                            Ok(None) => {},
                            Err(error) => self.error(format!("Could not reopen conversation: {error:#}")),
                        }
                    }
                    scheduler.request(DirtyReason::Interactive, Instant::now());
                }
                _ = wait_for_deadline(scheduler.presentation_deadline(presentation_deadline)) => {
                    let now = Instant::now();
                    let action = {
                        let mut state = self.state.lock().unwrap();
                        if spinner.is_some_and(|deadline| deadline <= now) {
                            tick_spinners(&mut state, now);
                            spinner = Some(now + animation_interval(self.config.spinner_frame_ms));
                        }
                        state.tick_reveals(now);
                        state.interaction.notice.expire(self.config.copy_toast_secs, now);
                        state.take_file_link_copy(now)
                    };
                    if let Some(action) = action {
                        if self.effects(vec![action]).await? { break; }
                    }
                    scheduler.request(DirtyReason::Animation, now);
                }
                _ = wait_for_deadline(checkpoint_at) => {
                    checkpoint_at = None;
                    self.try_checkpoint_draft(drafts.as_mut());
                    scheduler.request(DirtyReason::Content, Instant::now());
                }
                _ = wait_for_deadline(scheduler.deadline()) => {},
                _ = terminal.wait_for_graphics_change() => {
                    scheduler.request(DirtyReason::Content, Instant::now());
                }
                _ = e_tui::syntax::gpu_highlights_changed() => {
                    scheduler.request(DirtyReason::Content, Instant::now());
                }
            }
        }
        terminal.restore()?;
        Ok(())
    }

    fn checkpoint_draft(&self, drafts: Option<&mut Drafts>) -> anyhow::Result<()> {
        if let Some(drafts) = drafts {
            let composer = self
                .state
                .lock()
                .unwrap()
                .interaction
                .input
                .saved_composer(self.conversation.as_str());
            drafts.checkpoint(&self.conversation, composer)?;
        }
        Ok(())
    }

    fn try_checkpoint_draft(&self, drafts: Option<&mut Drafts>) {
        if let Err(error) = self.checkpoint_draft(drafts) {
            self.error(format!("Could not save the private draft: {error}"));
        }
    }

    fn reopen_target(&self, target: &str) -> anyhow::Result<Option<AttachTarget>> {
        let id = ConversationId::parse(target)?;
        if id == self.conversation {
            return Ok(None);
        }
        anyhow::ensure!(!self.switching, "Already reopening a conversation");
        anyhow::ensure!(
            !self.local_shell_busy(),
            "Wait for the local shell to finish"
        );
        anyhow::ensure!(
            self.pending.is_none(),
            "Wait for e-server to acknowledge the previous request"
        );
        Ok(Some(AttachTarget::Existing {
            conversation: target.to_owned(),
            cursor: None,
        }))
    }

    fn cursor(&self) -> Cursor {
        Cursor {
            stream: self.stream.clone(),
            sequence: self.sequence,
            before: self.before,
        }
    }

    async fn apply_preamble(
        &mut self,
        page: HistoryPage,
        events: Vec<AgentEvent>,
    ) -> anyhow::Result<()> {
        self.history(page.before, page.entries)?;
        for event in events {
            let actions = self.project(event);
            self.effects(actions).await?;
        }
        Ok(())
    }

    async fn install_reconnect(&mut self, attached: Attachment) -> anyhow::Result<Reader> {
        let Attachment {
            reader,
            writer,
            conversation,
            backend,
            route,
            cwd,
            title,
            stream,
            sequence,
            control,
            binding,
            page,
            events,
            children,
            prompts,
            steering,
            ..
        } = attached;
        anyhow::ensure!(
            conversation == self.conversation.as_str(),
            "Reconnected to a different conversation"
        );
        self.cwd = cwd;
        if let Some(page) = page {
            self.binding = binding;
            self.install_route(Route {
                backend,
                model: route,
            });
            self.queued = queue_projection(prompts, steering);
            self.question = None;
            let history_view = {
                let mut state = self.state.lock().unwrap();
                let reading = state.reading.take();
                let preview_fullscreen = state.preview.fullscreen;
                let history_view = state.history_page.take();
                state.reset_transcript();
                state.reading = reading;
                state.preview.fullscreen = preview_fullscreen;
                state.catalogs = Default::default();
                state.session.session_id = None;
                state.session.status = Default::default();
                state.session.provider = None;
                state.session.model = None;
                state.session.session_cwd = Some(self.cwd.to_string_lossy().into_owned());
                state.session.session_title = Some(title);
                state.pending_backend = binding.is_none().then_some(self.backend);
                state.starting_backend = false;
                state.interaction.approval = None;
                if state.interaction.question.take().is_some() {
                    state.interaction.input_page = None;
                }
                history_view
            };
            self.apply_preamble(page, events).await?;
            let mut state = self.state.lock().unwrap();
            state.history_page = history_view;
            self.children = ChildDecisions::default();
            self.children.replace(children, &mut state);
        } else {
            anyhow::ensure!(
                stream == self.stream && sequence == self.sequence,
                "Reconnect returned the wrong stream cursor"
            );
        }
        self.stream = stream;
        self.sequence = sequence;
        self.control = control;
        self.next_id = 1;
        self.writer = Some(writer);
        Ok(reader)
    }

    async fn send_connected(&mut self, message: ClientMessage) {
        if let Some(writer) = &mut self.writer {
            if let Err(error) = send(writer, message).await {
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::InvalidInput)
                {
                    let mut message = error.to_string();
                    if let Some(pending) = self.pending.take() {
                        message = self.recover_draft(pending, message);
                    }
                    self.error(message);
                } else {
                    self.writer = None;
                }
            }
        }
    }

    fn draw(
        &self,
        terminal: &mut TerminalOwner,
        presentation: &mut Presentation,
    ) -> anyhow::Result<()> {
        let mut candidate = None;
        terminal.draw(|frame| {
            let mut state = self.state.lock().unwrap();
            let mut interaction = std::mem::take(&mut state.interaction);
            let output = e_tui::ui::render_with_cursor_and_selection(
                frame,
                &mut state,
                &interaction.input,
                &mut interaction.scroll,
                &self.theme,
                RenderOverlays {
                    help_visible: interaction.help_visible,
                    help_scroll: Some(&mut interaction.help_scroll),
                    toast: interaction
                        .notice
                        .visible_text(self.config.copy_toast_secs, Instant::now()),
                    input_page: interaction.input_page.as_mut(),
                    settings: None,
                    login: None,
                    approval: interaction.approval.as_ref(),
                    queue: &self.queued,
                    pane_resize: interaction.pane_resize,
                },
                &interaction.mouse_selection,
                presentation,
            );
            if interaction.mouse_selection.is_dragging() {
                e_tui::ui::suppress_graphics(frame.area());
            }
            candidate = Some(output.presentation);
            state.interaction = interaction;
            output.cursor
        })?;
        if let Some(candidate) = candidate {
            *presentation = candidate;
        }
        Ok(())
    }

    async fn terminal(
        &mut self,
        event: Event,
        size: TerminalSize,
        presentation: &Presentation,
        state_dir: &Path,
        drafts: Option<&mut Drafts>,
    ) -> anyhow::Result<bool> {
        if let Event::Key(key) = &event {
            if key.code == KeyCode::Esc && key.kind != KeyEventKind::Release {
                if let Some((generation, binding, selection)) =
                    self.pending.as_ref().and_then(|p| {
                        p.route_source
                            .map(|(generation, binding)| (generation, binding, p.id))
                    })
                {
                    self.send_connected(ClientMessage::CancelRouteSelection {
                        generation,
                        binding,
                        selection,
                    })
                    .await;
                    return Ok(false);
                }
            }
            if key.kind != KeyEventKind::Release
                && key.modifiers == KeyModifiers::NONE
                && key.code == KeyCode::F(12)
            {
                if !self.control.controller {
                    self.request(None, None).await?;
                }
                return Ok(false);
            }
            if key.kind == KeyEventKind::Press
                && self
                    .config
                    .key_mapping
                    .resolve_global(e_tui::key_mapping::Scope::Global, key)
                    == Some(e_tui::key_mapping::Action::QuitConversation)
            {
                return Ok(true);
            }
        }
        let (mut interaction, focus) = {
            let mut state = self.state.lock().unwrap();
            let interaction = std::mem::take(&mut state.interaction);
            let review = interaction
                .approval
                .as_ref()
                .is_some_and(|card| card.review.is_some());
            let focus = TerminalFocus {
                help_visible: interaction.help_visible,
                input_page_open: interaction.input_page.is_some() && !review,
                approval_open: interaction.approval.is_some(),
                reading_view_open: state.reading.is_some(),
                history_view_open: state.history_page.is_some(),
            };
            (interaction, focus)
        };
        let route = route_terminal_event(event, focus, &self.config.key_mapping);
        let (mapped, compacting) = if let TerminalRoute::Ordinary(ref key) = route {
            let state = self.state.lock().unwrap();
            let idle = state.is_fully_idle();
            (
                self.config
                    .key_mapping
                    .resolve(interaction.input.key_scope(idle), key),
                state.is_compacting(),
            )
        } else {
            (None, false)
        };
        if mapped == Some(KeyAction::CancelOrInterrupt) {
            if self.local_shell_busy() {
                self.state.lock().unwrap().interaction = interaction;
                self.cancel_local_shell();
                return Ok(false);
            }
            if let Some(first) = self.queued.first() {
                let steering = first.delivery == PromptDelivery::Asap;
                self.state.lock().unwrap().interaction = interaction;
                if steering && self.control.controller {
                    self.error("Codex cannot clear a native steer; wait for consumption");
                } else {
                    self.request(Some(Action::CancelQueuedPrompt), None).await?;
                }
                return Ok(false);
            }
        }
        let approval = interaction.approval.clone();
        // Reuse the controller's detached-send path to extract a prompt without a
        // speculative user echo, local queue, or composer clear before Reply.
        let text = interaction.input.buf.trim_start();
        let defer_prompt = matches!(route, TerminalRoute::Ordinary(_))
            && (!text.starts_with('/') || text.starts_with("//"));
        if defer_prompt {
            self.state.lock().unwrap().pending_backend = Some(self.backend);
        }
        let state = Arc::clone(&self.state);
        let mut actions = RuntimeController::apply_terminal_route(
            route,
            size,
            Instant::now(),
            &state,
            presentation.selection_frame(),
            &mut self.terminal_ui(&mut interaction),
        );
        interaction.input.history_limit = self.config.history_limit.max(1);
        let answered_question = actions.iter().any(|action| {
            matches!(
                action,
                UiAction::Agent(
                    AgentRequest::AnswerQuestions { .. } | AgentRequest::CancelQuestions { .. }
                )
            )
        });
        if actions.iter().any(|action| {
            matches!(
                action,
                UiAction::Agent(
                    AgentRequest::DecideApproval { .. } | AgentRequest::ApprovalAnswer { .. }
                )
            )
        }) {
            interaction.approval = approval;
        }
        let (prompt, task, model, worktree, unsupported) = {
            let mut state = self.state.lock().unwrap();
            state.pending_backend = self.binding.is_none().then_some(self.backend);
            state.interaction = interaction;
            let unsupported = !state.side_commands.is_empty();
            state.side_commands.clear();
            (
                state.first_send.take(),
                state.app_task_action.take(),
                state.take_model_route_intent(),
                state.worktree_command.take(),
                unsupported,
            )
        };
        if answered_question {
            let needs_restore = self.state.lock().unwrap().interaction.input_page.is_none();
            if needs_restore {
                if let Some(event) = self.question.clone() {
                    actions.extend(self.project(event));
                }
            }
        }
        if let Some(selector) = worktree {
            if selector.is_empty() {
                match e_server::worktrees::discover(&self.cwd).await {
                    Ok(Some(checkout)) => match e_server::worktrees::describe(
                        &checkout.project,
                        &checkout.root,
                        &self.cwd,
                    )
                    .await
                    {
                        Ok(message) => self.notice(message),
                        Err(error) => self.error(error.to_string()),
                    },
                    Ok(None) => self.error("This conversation has no Git project"),
                    Err(error) => self.error(error.to_string()),
                }
            } else {
                let selector = selector
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(&selector)
                    .to_owned();
                self.request(Some(Action::SwitchWorkspace { selector }), None)
                    .await?;
            }
        }
        if let Some(task) = task {
            self.task_command(task, state_dir).await?;
        }
        if let Some(ModelRouteIntent { backend, target }) = model {
            let model = match target {
                ModelRouteTarget::BackendDefault => None,
                ModelRouteTarget::Exact(model) => Some(model),
            };
            self.request(
                Some(Action::SelectRoute {
                    route: Route { backend, model },
                }),
                None,
            )
            .await?;
        }
        if unsupported {
            self.error("This command is unavailable in shared sessions");
        }
        if let Some(prompt) = prompt {
            let delivery = if self.binding.is_none() {
                None
            } else if compacting || mapped == Some(KeyAction::SendAfterTurn) {
                Some(PromptDelivery::AfterTurn)
            } else if mapped == Some(KeyAction::SendAsap) {
                Some(PromptDelivery::Asap)
            } else {
                None
            };
            self.try_checkpoint_draft(drafts);
            self.prompt(prompt, delivery).await?;
        }
        let quit = self.effects(actions).await?;
        if let Some(pending) = &mut self.pending {
            if let Some(prompt) = &pending.prompt {
                pending.draft_unchanged &= self
                    .state
                    .lock()
                    .unwrap()
                    .interaction
                    .input
                    .composer_matches(prompt);
            }
        }
        Ok(quit)
    }

    async fn task_command(&mut self, task: AppTaskAction, state_dir: &Path) -> anyhow::Result<()> {
        let result = match task {
            AppTaskAction::List => {
                Store::read_task_list(state_dir.to_owned(), self.conversation.clone())
                    .await
                    .map(|tasks| task_view::list(&tasks))
                    .map_err(Into::into)
            }
            AppTaskAction::Show(task) => {
                async {
                    let details = Store::read_task_details(
                        state_dir.to_owned(),
                        self.conversation.clone(),
                        TaskId::parse(&task)?,
                    )
                    .await?
                    .context("Application task not found in this conversation")?;
                    task_view::show(details)
                }
                .await
            }
            AppTaskAction::Dismiss(task) => {
                return self.request(Some(Action::DismissTask { task }), None).await;
            }
            AppTaskAction::Delegate { agent, prompt }
                if matches!(self.backend, BackendId::Pi | BackendId::Codex) =>
            {
                return self
                    .request(
                        Some(Action::Delegate {
                            agent,
                            brief: prompt,
                        }),
                        None,
                    )
                    .await;
            }
            AppTaskAction::Cancel(task)
                if matches!(self.backend, BackendId::Pi | BackendId::Codex) =>
            {
                return self.request(Some(Action::CancelChild { task }), None).await;
            }
            _ => Err(anyhow::anyhow!(
                "Manual delegation and task cancellation require a shared Pi or Codex binding"
            )),
        };
        match result {
            Ok(message) => self.notice(message),
            Err(error) => self.error(error.to_string()),
        }
        Ok(())
    }

    async fn inbound(&mut self, message: ServerMessage) -> anyhow::Result<bool> {
        match message {
            ServerMessage::Attached { .. }
            | ServerMessage::SnapshotEvent { .. }
            | ServerMessage::SnapshotChildDecisions { .. }
            | ServerMessage::SnapshotPromptQueue { .. }
            | ServerMessage::SnapshotSteering { .. } => {
                bail!("Unexpected shared session attachment state")
            }
            ServerMessage::Error { message } => bail!("e-server: {message}"),
            ServerMessage::History { before, entries } => self.history(before, entries)?,
            ServerMessage::Reply { id, error } => {
                anyhow::ensure!(
                    self.pending
                        .as_ref()
                        .is_some_and(|request| request.id == id),
                    "Unexpected shared session Reply {id}"
                );
                let mut pending = self.pending.take().unwrap();
                if let Some(shell) = pending.shell.take() {
                    self.local_shell_reply(id, shell, error).await;
                } else if let Some(error) = error {
                    let message = self.recover_draft(pending, error);
                    self.error(message);
                } else if let Some(prompt) = pending.prompt {
                    let mut state = self.state.lock().unwrap();
                    state.starting_backend = false;
                    if pending.draft_unchanged && state.interaction.input.composer_matches(&prompt)
                    {
                        state.interaction.input.clear_after_first_send();
                        state.interaction.scroll = Default::default();
                    }
                } else if let Some(task) = pending.dismissed_task {
                    self.notice(format!("Application task {task} dismissed, not consumed."));
                }
            }
            ServerMessage::Update { sequence, update } => {
                anyhow::ensure!(self.sequence.checked_add(1) == Some(sequence), "Shared session update gap after {} (received {sequence}); reattach to resynchronize", self.sequence);
                self.sequence = sequence;
                match update {
                    Update::Control(control) => {
                        if self.control.controller != control.controller {
                            let message =
                                format!("Shared session: {} · F12: take control", role(control));
                            self.state
                                .lock()
                                .unwrap()
                                .interaction
                                .notice
                                .show(message.clone(), Instant::now());
                            self.notice(message);
                        }
                        self.control = control;
                    }
                    Update::Workspace(cwd) => {
                        let previous = std::mem::replace(&mut self.cwd, cwd);
                        let next = self.cwd.to_string_lossy();
                        let mut state = self.state.lock().unwrap();
                        state.session.session_cwd = Some(next.to_string());
                        state.session.session_id = None;
                        state.catalogs = Default::default();
                        state.interaction.input.sync_path_workspace(&next);
                        state.preview.select(None);
                        state.preview.cache = Default::default();
                        state.push_system_message(format!(
                            "Workspace: {} → {next}",
                            previous.display()
                        ));
                    }
                    Update::Route(route) => self.install_route(route),
                    Update::Binding(binding) => {
                        self.binding = binding;
                        let mut state = self.state.lock().unwrap();
                        state.pending_backend = binding.is_none().then_some(self.backend);
                        if binding.is_some() {
                            state.set_pending_model_route(None);
                        }
                        state.starting_backend = false;
                        if self.binding.is_none() {
                            self.children = ChildDecisions::default();
                            self.question = None;
                            state.interaction.approval = None;
                            if state.interaction.question.take().is_some() {
                                state.interaction.input_page = None;
                            }
                        }
                    }
                    Update::Agent(event) => {
                        let actions = self.project(event);
                        return self.effects(actions).await;
                    }
                    Update::ChildDecisions(decisions) => {
                        anyhow::ensure!(
                            self.binding.is_some(),
                            "Child decisions have no active parent binding"
                        );
                        self.children
                            .replace(decisions, &mut self.state.lock().unwrap());
                    }
                    Update::ChildResult {
                        task,
                        label,
                        first_line,
                    } => {
                        self.state
                            .lock()
                            .unwrap()
                            .push_task_return(&task, label, 0, first_line);
                    }
                    Update::PromptQueue(prompts) => {
                        self.queued
                            .retain(|entry| entry.delivery == PromptDelivery::Asap);
                        self.queued.extend(queue_projection(prompts, None));
                    }
                    Update::Steering(text) => {
                        self.queued
                            .retain(|entry| entry.delivery != PromptDelivery::Asap);
                        self.queued.splice(..0, queue_projection(Vec::new(), text));
                    }
                    Update::Notice(message) => self.notice(message),
                    Update::Failure(message) => {
                        self.state.lock().unwrap().starting_backend = false;
                        self.error(message);
                    }
                }
            }
        }
        Ok(false)
    }

    fn install_route(&mut self, route: Route) {
        let mut state = self.state.lock().unwrap();
        if self.backend != route.backend {
            self.backend = route.backend;
            self.config = self.config.for_backend(self.backend.name());
            state.tui.config = self.config.clone();
            state.frontend = frontend(self.backend);
            state.catalogs = Default::default();
        }
        state.pending_backend = self.binding.is_none().then_some(self.backend);
        state.set_pending_model_route(
            self.binding
                .is_none()
                .then(|| route_intent(route.backend, route.model)),
        );
    }

    fn project(&mut self, event: AgentEvent) -> Vec<UiAction> {
        match &event {
            // The service owns history; a native snapshot is not an additional page.
            AgentEvent::Timeline(
                TimelineEvent::Snapshot { .. } | TimelineEvent::History { .. },
            ) => return Vec::new(),
            AgentEvent::Interaction(
                InteractionEvent::SetEditorText { .. } | InteractionEvent::AsapQueue { .. },
            ) => return Vec::new(),
            AgentEvent::Interaction(InteractionEvent::Question { .. }) => {
                self.question = Some(event.clone())
            }
            AgentEvent::Interaction(InteractionEvent::ApprovalWithdrawn { key })
                if self.backend == BackendId::Pi && self.binding == Some(key.binding) =>
            {
                let mut state = self.state.lock().unwrap();
                if state
                    .interaction
                    .approval
                    .as_ref()
                    .is_some_and(|card| card.review.is_none() && card.id == key.request_id)
                {
                    state.interaction.approval = None;
                }
            }
            AgentEvent::Interaction(InteractionEvent::QuestionResolved { request_id, .. }) => {
                if matches!(&self.question, Some(AgentEvent::Interaction(InteractionEvent::Question { request_id: id, .. })) if id == request_id)
                {
                    self.question = None;
                }
            }
            _ => {}
        }
        let mut interaction = std::mem::take(&mut self.state.lock().unwrap().interaction);
        let actions = RuntimeController::apply_agent(
            event.into(),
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
        actions
    }

    fn history(&mut self, before: Option<u64>, entries: Vec<HistoryEntry>) -> anyhow::Result<()> {
        anyhow::ensure!(
            entries
                .windows(2)
                .all(|pair| pair[0].sequence < pair[1].sequence),
            "Shared session history is out of order"
        );
        self.before = before;
        let entries = entries.into_iter().map(history_entry).collect::<Vec<_>>();
        let mut state = self.state.lock().unwrap();
        state.prepend_local_transcript(&entries);
        state.session.history_exhausted = before.is_none();
        state.session.history_loading = false;
        Ok(())
    }

    async fn prompt(
        &mut self,
        prompt: PromptInput,
        delivery: Option<PromptDelivery>,
    ) -> anyhow::Result<()> {
        let Some(text) = prompt
            .plain_text()
            .filter(|text| !text.trim().is_empty() && !text.trim_start().starts_with('/'))
        else {
            self.error("Only ordinary text prompts are supported in shared sessions");
            return Ok(());
        };
        let text = text.to_owned();
        let action = match delivery {
            Some(PromptDelivery::AfterTurn) => Action::QueueAfterTurn { text },
            Some(PromptDelivery::Asap) => Action::Steer { text },
            None => Action::Prompt { text },
        };
        self.request(Some(action), Some(prompt)).await
    }

    async fn request(
        &mut self,
        action: Option<Action>,
        prompt: Option<PromptInput>,
    ) -> anyhow::Result<()> {
        self.request_with_shell(action, prompt, None).await
    }

    async fn request_with_shell(
        &mut self,
        action: Option<Action>,
        prompt: Option<PromptInput>,
        shell: Option<PendingShell>,
    ) -> anyhow::Result<()> {
        let blocked = if self.switching {
            Some("Wait for the conversation to reopen; nothing was sent")
        } else if self.writer.is_none() {
            Some("Shared session is disconnected; nothing was sent")
        } else if action.is_some() && !self.control.controller {
            Some("Read-only observer. Press F12 to take control.")
        } else if self.pending.is_some() {
            Some("Wait for e-server to acknowledge the previous request")
        } else if shell.is_some() && self.shell.runner.is_running() {
            Some("A local shell command is still stopping")
        } else {
            None
        };
        if let Some(message) = blocked {
            if let Some(shell) = shell {
                self.finish_shell_admission(shell, Some(message.to_owned()));
            }
            self.error(message);
            return Ok(());
        }
        let id = self.next_id;
        self.next_id = id.checked_add(1).context("shared request ID exhausted")?;
        let generation = self.control.generation;
        let dismissed_task = match &action {
            Some(Action::DismissTask { task }) => Some(task.clone()),
            _ => None,
        };
        let route_source = if matches!(action, Some(Action::SelectRoute { .. })) {
            self.binding.map(|binding| (generation, binding))
        } else {
            None
        };
        let message = match action {
            Some(action) => ClientMessage::Act {
                generation,
                id,
                binding: self.binding,
                action,
            },
            None => ClientMessage::TakeControl { generation, id },
        };
        if prompt.is_some() && self.binding.is_none() {
            self.state.lock().unwrap().starting_backend = true;
        }
        if route_source.is_some() {
            self.notice("Preparing agent; Esc cancels the switch");
        }
        self.pending = Some(Pending {
            id,
            route_source,
            prompt,
            draft_unchanged: true,
            dismissed_task,
            shell,
        });
        self.send_connected(message).await;
        Ok(())
    }

    fn recover_draft(&self, pending: Pending, mut message: String) -> String {
        if let Some(shell) = pending.shell {
            self.finish_shell_admission(shell, Some("Shell was not started".to_owned()));
        }
        if let Some(prompt) = pending.prompt {
            let mut state = self.state.lock().unwrap();
            state.starting_backend = false;
            if let Some(text) = prompt.plain_text() {
                let input = &mut state.interaction.input;
                if input.history.last().is_none_or(|previous| previous != text) {
                    input.push_history(text.to_owned());
                }
                message.push_str(" Submitted text is in local prompt history.");
            }
        }
        message
    }

    fn terminal_ui<'a>(&'a mut self, interaction: &'a mut InteractionModel) -> TerminalUiState<'a> {
        TerminalUiState {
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
            config: &mut self.config,
            themes: &mut self.themes,
            theme: &mut self.theme,
        }
    }

    async fn effects(&mut self, actions: Vec<UiAction>) -> anyhow::Result<bool> {
        let mut ports = PrivatePorts(frontend(self.backend));
        let mut actions = VecDeque::from(actions);
        // This runner already schedules a frame for each input and update.
        let mut scheduler = FrameScheduler::new(Instant::now());
        while let Some(action) = actions.pop_front() {
            let action = match action {
                UiAction::StartShell(request) => {
                    self.acquire_local_shell(request).await?;
                    continue;
                }
                UiAction::CancelShell(id) => {
                    self.cancel_local_shell_id(&id);
                    continue;
                }
                action => action,
            };
            if let UiAction::FileOpener(action) = action {
                if let Err(error) = self.file_opener.open(action, &self.config, &self.cwd) {
                    self.error(error);
                }
                continue;
            }
            let execution =
                execute_ui_actions(vec![action], self, &mut scheduler, &mut ports).await;
            for result in execution.completed {
                match result {
                    EffectResult::ConfigReloaded { config, themes } => {
                        let config = config.for_backend(self.backend.name());
                        let state = Arc::clone(&self.state);
                        let mut interaction =
                            std::mem::take(&mut state.lock().unwrap().interaction);
                        RuntimeController::apply_reloaded_config(
                            config,
                            themes,
                            &state,
                            &mut self.terminal_ui(&mut interaction),
                        );
                        interaction.input.history_limit = self.config.history_limit.max(1);
                        state.lock().unwrap().interaction = interaction;
                    }
                    other => {
                        RuntimeController::apply_effect_result(other, &self.state, Instant::now());
                    }
                }
            }
            if let Some(message) = execution.fatal {
                bail!("{message}");
            }
            if execution.quit {
                return Ok(true);
            }
            if let Some(action) = RuntimeController::take_clipboard_paste_action(&self.state) {
                actions.push_front(action);
            }
        }
        Ok(false)
    }

    async fn agent_request(&mut self, request: AgentRequest) -> anyhow::Result<()> {
        if let Some(action) = self.children.answer(&request) {
            return self.request(Some(action), None).await;
        }
        let action = match request {
            AgentRequest::History { .. } => {
                if let Some(before) = self.before.filter(|_| self.writer.is_some()) {
                    self.send_connected(ClientMessage::Older { before }).await;
                } else {
                    self.state.lock().unwrap().session.history_loading = false;
                }
                return Ok(());
            }
            AgentRequest::Interrupt => Action::Interrupt,
            AgentRequest::DecideApproval { key, decision } => {
                Action::DecideApproval { key, decision }
            }
            AgentRequest::ApprovalAnswer { id, allow } if self.backend == BackendId::Pi => {
                let Some(session_id) = self.state.lock().unwrap().session.session_id.clone() else {
                    return Ok(());
                };
                Action::AnswerConfirmation {
                    session_id,
                    request_id: id,
                    allow,
                }
            }
            AgentRequest::AnswerQuestions {
                request_id,
                answers,
            } => {
                let Some(session_id) = self.pending_question_session(&request_id) else {
                    return Ok(());
                };
                Action::AnswerQuestions {
                    session_id,
                    request_id,
                    answers,
                }
            }
            AgentRequest::CancelQuestions { request_id } => {
                let Some(session_id) = self.pending_question_session(&request_id) else {
                    return Ok(());
                };
                Action::CancelQuestions {
                    session_id,
                    request_id,
                }
            }
            _ => {
                self.error("This agent action is unavailable in shared sessions");
                return Ok(());
            }
        };
        self.request(Some(action), None).await
    }

    fn pending_question_session(&self, request_id: &str) -> Option<String> {
        match self.question.as_ref()? {
            AgentEvent::Interaction(InteractionEvent::Question {
                request_id: id,
                session_id,
                ..
            }) if id == request_id => Some(session_id.clone()),
            _ => None,
        }
    }

    fn notice(&self, message: impl Into<String>) {
        self.state.lock().unwrap().push_system_message(message);
    }

    fn error(&self, message: impl Into<String>) {
        let message = message.into();
        let mut state = self.state.lock().unwrap();
        state
            .interaction
            .notice
            .show(message.clone(), Instant::now());
        state.push_error_message(message);
    }
}

impl AgentRequestPort for Client {
    async fn send_agent_request(&mut self, request: AgentRequest) -> Result<(), String> {
        self.agent_request(request)
            .await
            .map_err(|error| error.to_string())
    }
}

fn history_entry(entry: HistoryEntry) -> LocalTranscriptEntry {
    let fact = match entry.fact {
        HistoryFact::User(text) => TimelineFact::UserMessage {
            text,
            source_kind: None,
            content: Vec::new(),
            source: Default::default(),
        },
        HistoryFact::Assistant(text) => TimelineFact::AssistantMessage {
            text,
            reasoning: String::new(),
            content: Vec::new(),
            turn: None,
            step: None,
            usage: None,
        },
        HistoryFact::Tool { tool, summary } => {
            return LocalTranscriptEntry::CenteredNotice(format!("{tool}: {summary}"))
        }
        HistoryFact::Notice(text) => return LocalTranscriptEntry::CenteredNotice(text),
    };
    LocalTranscriptEntry::Timeline(Box::new(TimelineRecord {
        // Storage cursor and native surface ownership are different sequence domains.
        sequence: None,
        time_ms: None,
        surface: None,
        source_sequences: Vec::new(),
        fact,
    }))
}
