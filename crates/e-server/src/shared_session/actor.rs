use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use anyhow::{ensure, Context};
use e_runtime::{
    agent::{
        AgentStatus, AttachedSession, CatalogEvent, InteractionEvent, ModelSelection, SessionEvent,
        TimelineEvent,
    },
    prompt_queue::{PendingPromptQueue, PromptDelivery},
    shared_session::{
        Action, AttachMode, ClientMessage, Control, Cursor, HistoryEntry, HistoryFact, Route,
        ServerMessage, Update,
    },
    AgentEvent, AgentRequest, ApprovalKey, BackendId, Binding, CommandEnvelope, NativeContinuation,
    OperationId, PromptInput, RuntimeCommand, RuntimeErrorKind, RuntimeEvent, RuntimeEventKind,
    RuntimeHandle, Support,
};
use tokio::{
    sync::{mpsc, watch},
    time::Instant,
};

use crate::{
    live_transcript::LiveTranscript,
    storage::{
        Conversation, ConversationId, GitCheckout, LocalRecord, RecordContent, Store, TaskId,
        UsedModel, Watermark, DEFAULT_CONVERSATION_TITLE, MAX_TEXT_BYTES,
    },
    worktrees,
};

use super::{activation, dsh, lifecycle, measure, pi, presence, Command, Wire};

mod routes;
mod snapshot;
mod tasks;
use snapshot::LiveState;
use tasks::Tasks;

const REPLAY_EVENTS: usize = 2048;
const REPLAY_BYTES: usize = 8 * 1024 * 1024;
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const DETACHED_IDLE: Duration = Duration::from_secs(30);
const MAX_QUEUED_PROMPTS: usize = 4;

struct Peer {
    out: mpsc::Sender<Wire>,
    last_id: u64,
    before: Option<Watermark>,
}

enum Replay {
    Shared(Wire),
    Control,
}

struct Starting {
    plan: activation::Plan,
    prompt: String,
    deadline: Instant,
    attached: Option<AttachedSession>,
    catalog: Option<CatalogEvent>,
    continuation: Option<NativeContinuation>,
    snapshot: bool,
}

struct PendingPrompt {
    reply_to: Option<(u64, u64)>,
    operation: Option<OperationId>,
}

struct PendingSteer {
    request: (u64, u64),
    operation: OperationId,
    text: String,
}

struct Actor {
    store: Store,
    id: ConversationId,
    instance: u64,
    epoch: u64,
    operation: u64,
    lease: Option<Conversation>,
    backend: BackendId,
    cwd: PathBuf,
    owned_scratch: Option<PathBuf>,
    pi_approval: Option<(PathBuf, bool)>,
    checkout: Option<GitCheckout>,
    previous_workspace: Option<PathBuf>,
    executable: Option<(BackendId, PathBuf)>,
    route: Option<ModelSelection>,
    dsh: Option<dsh::Options>,
    dsh_admission: bool,
    dsh_settlement: bool,
    title: String,
    seed_draft: Option<String>,
    initial_history: Wire,
    initial_before: Option<Watermark>,
    worktree_discovery_us: Option<u64>,
    worker: Option<RuntimeHandle>,
    switching: Option<routes::Switching>,
    native_children_unverified: bool,
    starting: Option<Starting>,
    prompt: Option<PendingPrompt>,
    steer: Option<PendingSteer>,
    steering_available: bool,
    queue: PendingPromptQueue,
    pi_idle: Option<watch::Receiver<bool>>,
    log: Option<LiveTranscript>,
    status: AgentStatus,
    model: Option<ModelSelection>,
    can_review: bool,
    approval: Option<ApprovalKey>,
    question: Option<(String, Vec<e_runtime::agent::Question>)>,
    pi_decision_ids: HashSet<String>,
    controller: Option<u64>,
    generation: u64,
    local_shell: Option<(u64, u64, u64)>, // connection, generation, acquisition request ID
    peers: HashMap<u64, Peer>,
    stream: String,
    sequence: u64,
    replay: VecDeque<(Replay, usize)>,
    replay_bytes: usize,
    live: LiveState,
    tasks: Tasks,
}

enum Event {
    Deadline,
    SwitchDeadline,
    Candidate(Option<RuntimeEvent>),
    Command(Option<Command>),
    Bridge(Binding, crate::delegation::Request),
    Task(crate::delegation::Progress),
    PiIdle,
    Native(Option<RuntimeEvent>),
}

pub(super) async fn run(
    store: Store,
    id: ConversationId,
    instance: u64,
    new: Option<activation::New>,
    mut commands: mpsc::Receiver<Command>,
    presence: presence::Publisher,
    activity: lifecycle::Activity,
) {
    let mut stop = activity.stop_signal();
    let mut actor = match Actor::open(store, id, instance, new).await {
        Ok(actor) => actor,
        Err(error) => {
            commands.close();
            while let Some(command) = commands.recv().await {
                if let Command::Join { reply, .. } = command {
                    let _ = reply.send(Err(error.to_string()));
                }
            }
            return;
        }
    };
    let mut detached_deadline = None;
    loop {
        use e_runtime::shared_session::FrontendPresence;
        presence.publish(actor.lease.is_some().then(|| {
            if actor
                .controller
                .is_some_and(|client| actor.peers.contains_key(&client))
            {
                FrontendPresence::Controller
            } else if actor.peers.is_empty() {
                FrontendPresence::Unattached
            } else {
                FrontendPresence::ObserversOnly
            }
        }));
        if actor.peers.is_empty()
            && actor.worker.is_none()
            && !actor.tasks.coordinator.has_live_children()
        {
            detached_deadline.get_or_insert_with(|| Instant::now() + DETACHED_IDLE);
        } else {
            detached_deadline = None;
        }
        let deadline =
            detached_deadline.or_else(|| actor.starting.as_ref().map(|startup| startup.deadline));
        let switch_deadline = actor.switching.as_ref().map(|candidate| candidate.deadline);
        let delivery_deadline = actor
            .tasks
            .delivery
            .as_ref()
            .map(|delivery| delivery.deadline);
        // Sample the Pi watch version before evaluating the actor's idle fence.
        let pi_fence = actor.pi_idle.clone().map(|mut fence| {
            fence.borrow_and_update();
            fence
        });
        let idle = actor.shutdown_idle();
        activity.report(idle, pi_fence.filter(|_| idle));
        let event = tokio::select! {
            _ = async { let _ = stop.wait_for(|stop| *stop).await; } => break,
            _ = until(deadline) => Event::Deadline,
            _ = until(switch_deadline) => Event::SwitchDeadline,
            event = routes::receive(&mut actor.switching) => Event::Candidate(event),
            command = commands.recv() => Event::Command(command),
            (binding, request) = tasks::receive(&mut actor.tasks.bridge) => Event::Bridge(binding, request),
            progress = actor.tasks.coordinator.next(delivery_deadline) => Event::Task(progress),
            _ = idle_changed(&mut actor.pi_idle) => Event::PiIdle,
            event = receive(&mut actor.worker) => Event::Native(event),
        };
        if !activity.begin() {
            break;
        }
        match event {
            Event::Deadline if detached_deadline.is_some() => break,
            Event::Deadline => {
                actor
                    .retire("Timed out waiting for native readiness; nothing was sent")
                    .await
            }
            Event::SwitchDeadline => actor.cancel_switch("Native route confirmation timed out"),
            Event::Candidate(event) => actor.candidate_event(event).await,
            Event::Command(Some(Command::Join {
                client,
                cursor,
                out,
                reply,
            })) => {
                let joined = actor
                    .join(client, cursor, out)
                    .await
                    .map_err(|err| err.to_string());
                let failed = joined.is_err();
                if reply.send(joined).is_err() || failed {
                    actor.leave(client);
                }
            }
            Event::Command(Some(Command::Leave { client, attachment })) => {
                actor.leave(client);
                drop(attachment);
            }
            Event::Command(Some(Command::Message { client, message })) => {
                actor.message(client, message).await
            }
            Event::Command(None) => break,
            Event::Bridge(binding, request) => actor.bridge_request(binding, request).await,
            Event::Task(progress) => {
                if let Err(error) = actor.task_progress(progress).await {
                    actor.retire(&error.to_string()).await;
                }
            }
            Event::PiIdle => (),
            Event::Native(Some(event)) => {
                if let Err(error) = actor.native(event).await {
                    actor.retire(&error.to_string()).await;
                }
            }
            Event::Native(None) => {
                actor
                    .retire("Native worker disconnected; unsettled input will not be replayed")
                    .await
            }
        }
        if actor
            .switching
            .as_ref()
            .is_some_and(|candidate| !actor.owns_switch(candidate))
        {
            actor.cancel_switch("Source binding or controller changed while preparing the route");
        }
        if actor.switching.is_some() {
            continue;
        }
        if let Err(error) = async {
            actor.offer_task_result().await?;
            actor.dispatch_queued().await
        }
        .await
        {
            actor.retire(&error.to_string()).await;
        }
    }
    drop(presence);
    actor.cancel_switch("Shared service stopped");
    actor.stop_worker().await;
    if let Err(error) = actor.stop_tasks().await {
        eprintln!("Could not reconcile shared tasks: {error}");
    }
    if let Some(lease) = actor.lease {
        let _ = lease.discard_if_empty().await;
    }
    if let Some(path) = actor.owned_scratch {
        if let Err(error) = actor.store.clean_scratch_workspace(path).await {
            eprintln!("Could not clean shared scratch workspace: {error}");
        }
    }
}

async fn until(deadline: Option<Instant>) {
    if let Some(deadline) = deadline {
        tokio::time::sleep_until(deadline).await;
    } else {
        std::future::pending::<()>().await;
    }
}

async fn receive(worker: &mut Option<RuntimeHandle>) -> Option<RuntimeEvent> {
    match worker {
        Some(worker) => worker.recv().await,
        None => std::future::pending().await,
    }
}

async fn idle_changed(idle: &mut Option<watch::Receiver<bool>>) {
    if let Some(idle) = idle {
        if idle.changed().await.is_ok() {
            return;
        }
    }
    std::future::pending().await
}

async fn discover_worktree(
    cwd: &std::path::Path,
    timing: &mut Option<u64>,
) -> anyhow::Result<Option<GitCheckout>> {
    let start = Instant::now();
    let checkout = worktrees::discover(cwd).await?;
    *timing = Some(start.elapsed().as_micros().min(u128::from(u64::MAX)) as u64);
    Ok(checkout)
}

fn validate_prompt(text: &str) -> anyhow::Result<()> {
    ensure!(
        !text.trim().is_empty()
            && !text.trim_start().starts_with(['/', '!'])
            && text.len() <= MAX_TEXT_BYTES,
        "Send a bounded ordinary text prompt"
    );
    Ok(())
}

impl Actor {
    async fn open(
        store: Store,
        id: ConversationId,
        instance: u64,
        new: Option<activation::New>,
    ) -> anyhow::Result<Self> {
        let mut owned_scratch = None;
        let mut pi_approval = None;
        let mut worktree_discovery_us = None;
        let (
            lease,
            backend,
            cwd,
            checkout,
            previous_workspace,
            executable,
            route,
            dsh,
            title,
            seed_draft,
        ) = if let Some(new) = new {
            let cwd = match new.cwd {
                Some(path) => path,
                None => {
                    let path = store.create_scratch_workspace().await?;
                    owned_scratch = Some(path.clone());
                    path
                }
            };
            ensure!(
                cwd.is_absolute() && cwd.is_dir(),
                "The workspace must be an existing absolute directory"
            );
            if let Some(approve) = new.project_approval {
                pi_approval = Some((cwd.canonicalize()?, approve));
            }
            let checkout =
                if owned_scratch.is_some() || store.is_scratch_workspace(cwd.clone()).await? {
                    None
                } else {
                    discover_worktree(&cwd, &mut worktree_discovery_us).await?
                };
            (
                None,
                new.backend,
                cwd,
                checkout,
                None,
                new.executable.map(|path| (new.backend, path)),
                new.route,
                new.dsh,
                DEFAULT_CONVERSATION_TITLE.to_owned(),
                None,
            )
        } else {
            let lease = store.acquire(id.clone()).await?;
            let mut info = lease.info().await?;
            let draft = lease.draft().await?;
            let decoded: Option<SavedDraft> =
                draft.as_deref().map(serde_json::from_str).transpose()?;
            let selected: Option<Route> = lease
                .shared_route()
                .await?
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?;
            let bindings = lease.bindings().await?;
            let legacy_backend = decoded
                .as_ref()
                .map(|draft| draft.agent.as_str())
                .or_else(|| {
                    bindings
                        .iter()
                        .find(|binding| Some(&binding.id) == info.active_binding.as_ref())
                        .map(|binding| binding.agent_instance.as_str())
                });
            let backend = selected
                .as_ref()
                .map(|route| route.backend)
                .or_else(|| legacy_backend.and_then(BackendId::from_name))
                .context("The saved conversation has no recognized backend")?;
            let route = match selected {
                Some(route) => route.model,
                None => decoded.and_then(|draft| {
                    draft.route.map(|route| ModelSelection {
                        provider: route.provider,
                        model: route.model,
                        reasoning_effort: route.effort,
                    })
                }),
            };
            lease.recover_tasks().await?;
            if info.checkout.is_none()
                && !store.is_scratch_workspace(info.workspace.clone()).await?
            {
                if let Some(checkout) =
                    discover_worktree(&info.workspace, &mut worktree_discovery_us).await?
                {
                    lease.remember_project(&checkout).await?;
                    info.checkout = Some(checkout);
                }
            }
            (
                Some(lease),
                backend,
                info.workspace,
                info.checkout,
                info.previous_workspace,
                None,
                route,
                None,
                info.title,
                draft,
            )
        };
        let (initial_history, initial_before) = page(lease.as_ref(), None).await?;
        Ok(Self {
            store,
            id,
            instance,
            epoch: 0,
            owned_scratch,
            pi_approval,
            operation: 0,
            lease,
            backend,
            cwd,
            checkout,
            previous_workspace,
            executable,
            route,
            dsh,
            dsh_admission: false,
            dsh_settlement: false,
            title,
            seed_draft,
            initial_history,
            initial_before,
            worktree_discovery_us,
            worker: None,
            switching: None,
            native_children_unverified: false,
            starting: None,
            prompt: None,
            steer: None,
            steering_available: false,
            queue: PendingPromptQueue::default(),
            pi_idle: None,
            log: None,
            status: AgentStatus::Idle,
            model: None,
            can_review: false,
            approval: None,
            question: None,
            pi_decision_ids: HashSet::new(),
            controller: None,
            generation: 0,
            local_shell: None,
            peers: HashMap::new(),
            stream: ConversationId::random()?.as_str().to_owned(),
            sequence: 0,
            replay: VecDeque::new(),
            replay_bytes: 0,
            live: LiveState::default(),
            tasks: Tasks::default(),
        })
    }

    fn control(&self, client: u64) -> Control {
        Control {
            generation: self.generation,
            controller: self.controller == Some(client),
        }
    }

    async fn join(
        &mut self,
        client: u64,
        cursor: Option<Cursor>,
        out: mpsc::Sender<Wire>,
    ) -> anyhow::Result<Vec<Wire>> {
        self.peers.retain(|_, peer| !peer.out.is_closed());
        self.clear_abandoned_control();
        if self.peers.is_empty() && self.controller.is_none() {
            self.advance_control(Some(client))?;
        }
        let control = self.control(client);
        let replay_base = self.sequence - self.replay.len() as u64;
        let sequence = cursor
            .as_ref()
            .filter(|c| {
                c.stream == self.stream && (replay_base..=self.sequence).contains(&c.sequence)
            })
            .map(|c| c.sequence);
        let (sequence, before, mode, binding, mut initial) = if let Some(sequence) = sequence {
            let before = match (cursor.as_ref().and_then(|c| c.before), &self.lease) {
                (Some(sequence), Some(lease)) => {
                    let before =
                        Watermark::from_sequence(sequence).context("Invalid history cursor")?;
                    ensure!(
                        before <= lease.watermark().await?,
                        "History cursor exceeds durable records"
                    );
                    Some(before)
                }
                (Some(_), None) => anyhow::bail!("Invalid history cursor"),
                (None, _) => None,
            };
            (sequence, before, AttachMode::Resume, None, Vec::new())
        } else if cursor.is_none() && replay_base == 0 {
            (
                0,
                self.initial_before,
                AttachMode::Initial,
                None,
                vec![self.initial_history.clone()],
            )
        } else {
            let durable = match &self.lease {
                Some(lease) => lease.watermark().await?,
                None => Watermark::default(),
            };
            let (history, before) = page(self.lease.as_ref(), None).await?;
            let mut state = self
                .live
                .events(self.approval.is_some(), self.question.is_some());
            if !self.tasks.decisions.is_empty() {
                let children = ServerMessage::SnapshotChildDecisions {
                    decisions: self.tasks.decisions.clone(),
                };
                measure(&children)?;
                state.push(Arc::new(children));
            }
            if !self.queue.is_empty() {
                let queue = ServerMessage::SnapshotPromptQueue {
                    prompts: self.queued_text(),
                };
                measure(&queue)?;
                state.push(Arc::new(queue));
            }
            if let Some(steer) = &self.steer {
                let pending = ServerMessage::SnapshotSteering {
                    text: steer.text.clone(),
                };
                measure(&pending)?;
                state.push(Arc::new(pending));
            }
            let mode = AttachMode::Snapshot {
                durable_through: durable.sequence(),
                state_events: state.len(),
            };
            let mut initial = vec![history];
            initial.extend(state);
            (self.sequence, before, mode, self.binding(), initial)
        };
        let attached = ServerMessage::Attached {
            conversation: self.id.as_str().into(),
            backend: self.backend,
            route: self
                .binding()
                .is_none()
                .then(|| self.route.clone())
                .flatten(),
            cwd: self.cwd.clone(),
            title: self.title.clone(),
            seed_draft: cursor.is_none().then(|| self.seed_draft.clone()).flatten(),
            stream: self.stream.clone(),
            mode,
            sequence,
            control,
            binding,
            before: before.map(Watermark::sequence),
            worktree_discovery_us: self.worktree_discovery_us.take(),
        };
        measure(&attached)?;
        initial.insert(0, Arc::new(attached));
        initial.extend(
            self.replay
                .iter()
                .enumerate()
                .skip((sequence - replay_base) as usize)
                .map(|(index, (item, _))| match item {
                    Replay::Shared(wire) => wire.clone(),
                    Replay::Control => Arc::new(ServerMessage::Update {
                        sequence: replay_base + index as u64 + 1,
                        update: Update::Control(control),
                    }),
                }),
        );
        self.peers.insert(
            client,
            Peer {
                out,
                last_id: 0,
                before,
            },
        );
        Ok(initial)
    }

    fn leave(&mut self, client: u64) {
        self.peers.remove(&client);
        self.clear_abandoned_control();
    }

    fn clear_abandoned_control(&mut self) {
        while self
            .controller
            .is_some_and(|client| !self.peers.contains_key(&client))
        {
            self.local_shell = None;
            if self.advance_control(None).is_err() {
                self.controller = None;
            }
        }
    }

    fn advance_control(&mut self, controller: Option<u64>) -> anyhow::Result<()> {
        self.generation = self
            .generation
            .checked_add(1)
            .context("Control generations exhausted")?;
        let sequence = self.advance_sequence()?;
        self.controller = controller;
        self.remember(Replay::Control, 128);
        let generation = self.generation;
        self.peers.retain(|id, peer| {
            peer.out
                .try_send(Arc::new(ServerMessage::Update {
                    sequence,
                    update: Update::Control(Control {
                        generation,
                        controller: Some(*id) == controller,
                    }),
                }))
                .is_ok()
        });
        Ok(())
    }

    fn advance_sequence(&mut self) -> anyhow::Result<u64> {
        self.sequence = self
            .sequence
            .checked_add(1)
            .context("Session event sequence exhausted")?;
        Ok(self.sequence)
    }

    fn remember(&mut self, replay: Replay, size: usize) {
        self.replay_bytes += size;
        self.replay.push_back((replay, size));
        while self.replay_bytes > REPLAY_BYTES || self.replay.len() > REPLAY_EVENTS {
            self.replay_bytes -= self.replay.pop_front().expect("nonempty replay window").1;
        }
    }

    fn broadcast(&mut self, update: Update) -> anyhow::Result<()> {
        let sequence = self
            .sequence
            .checked_add(1)
            .context("Session event sequence exhausted")?;
        let wire = Arc::new(ServerMessage::Update { sequence, update });
        let size = measure(&wire)?;
        if let ServerMessage::Update { update, .. } = wire.as_ref() {
            self.live.observe(self.backend, update, size);
        }
        self.advance_sequence()?;
        self.remember(Replay::Shared(wire.clone()), size);
        self.peers
            .retain(|_, peer| peer.out.try_send(wire.clone()).is_ok());
        self.clear_abandoned_control();
        Ok(())
    }

    fn direct(&mut self, client: u64, message: Wire) {
        if self
            .peers
            .get(&client)
            .is_some_and(|peer| peer.out.try_send(message).is_err())
        {
            self.leave(client);
        }
    }

    fn fence(&mut self, client: u64, id: u64, generation: u64) -> anyhow::Result<()> {
        let peer = self.peers.get_mut(&client).context("Not subscribed")?;
        ensure!(id > peer.last_id, "Stale or duplicate request ID");
        peer.last_id = id;
        ensure!(generation == self.generation, "Stale control generation");
        Ok(())
    }

    async fn message(&mut self, client: u64, message: ClientMessage) {
        match message {
            ClientMessage::Act {
                generation,
                id,
                binding,
                action,
            } => {
                let compaction =
                    self.supports_queue() && self.binding().is_some() && self.live.compacting();
                let prompt = matches!(action, Action::Prompt { .. }) && !compaction;
                let result = async {
                    self.fence(client, id, generation)?;
                    ensure!(
                        self.controller == Some(client),
                        "Observer cannot modify this conversation"
                    );
                    ensure!(binding == self.binding(), "Stale native binding");
                    ensure!(
                        self.switching.is_none(),
                        "Wait for the shared route selection to settle"
                    );
                    match action {
                        Action::AcquireLocalShell => {
                            self.require_no_local_shell()?;
                            ensure!(self.starting.is_none(), "Wait for native startup to settle");
                            self.local_shell = Some((client, generation, id));
                            Ok(None)
                        }
                        Action::SelectRoute { route } => {
                            self.require_no_local_shell()?;
                            self.select_route(route, client, id).await?;
                            Ok(None)
                        }
                        Action::SwitchWorkspace { selector } => {
                            self.require_no_local_shell()?;
                            self.switch_workspace(&selector).await?;
                            Ok(None)
                        }
                        Action::Prompt { text } | Action::Steer { text } if compaction => {
                            self.act(Action::QueueAfterTurn { text }).await
                        }
                        Action::Steer { text } => {
                            self.start_steer(client, id, text).await.map(Some)
                        }
                        action => self.act(action).await,
                    }
                }
                .await;
                match result {
                    Ok(operation) if prompt => {
                        self.prompt = Some(PendingPrompt {
                            reply_to: Some((client, id)),
                            operation,
                        });
                    }
                    Ok(_)
                        if self
                            .switching
                            .as_ref()
                            .is_some_and(|switching| switching.request == (client, id))
                            || self
                                .steer
                                .as_ref()
                                .is_some_and(|steer| steer.request == (client, id)) => {}
                    result => self.reply(client, id, result.err().map(|error| error.to_string())),
                }
            }
            ClientMessage::TakeControl { generation, id } => {
                let result = self
                    .fence(client, id, generation)
                    .and_then(|()| self.require_no_local_shell())
                    .and_then(|()| self.advance_control(Some(client)));
                self.direct(
                    client,
                    Arc::new(ServerMessage::Reply {
                        id,
                        error: result.err().map(|error| error.to_string()),
                    }),
                );
                self.clear_abandoned_control();
            }
            ClientMessage::CancelRouteSelection {
                generation,
                binding,
                selection,
            } => {
                if self.generation == generation
                    && self.binding() == Some(binding)
                    && self.switching.as_ref().is_some_and(|candidate| {
                        candidate.request == (client, selection) && self.owns_switch(candidate)
                    })
                {
                    self.cancel_switch("Switch cancelled; current agent and draft retained");
                }
            }
            ClientMessage::ReleaseLocalShell { generation, hold } => {
                if self.local_shell == Some((client, generation, hold)) {
                    self.local_shell = None;
                }
            }
            ClientMessage::Older { before } => {
                let Some(cursor) = self
                    .peers
                    .get(&client)
                    .and_then(|peer| peer.before)
                    .filter(|cursor| cursor.sequence() == before)
                else {
                    return;
                };
                match page(self.lease.as_ref(), Some(cursor)).await {
                    Ok((message, next)) => {
                        if let Some(peer) = self.peers.get_mut(&client) {
                            peer.before = next;
                        }
                        self.direct(client, message);
                    }
                    Err(error) => self.direct(
                        client,
                        Arc::new(ServerMessage::Error {
                            message: error.to_string(),
                        }),
                    ),
                }
            }
            _ => (),
        }
    }

    fn require_no_local_shell(&self) -> anyhow::Result<()> {
        ensure!(
            self.local_shell.is_none(),
            "Wait for the controller's local shell to finish"
        );
        Ok(())
    }

    fn binding(&self) -> Option<Binding> {
        self.log
            .as_ref()
            .and_then(|_| self.worker.as_ref().map(RuntimeHandle::binding))
    }

    fn reply(&mut self, client: u64, id: u64, error: Option<String>) {
        self.direct(client, Arc::new(ServerMessage::Reply { id, error }));
    }

    fn owns_prompt(&self, operation: Option<OperationId>) -> bool {
        operation.is_some()
            && self
                .prompt
                .as_ref()
                .is_some_and(|prompt| prompt.operation == operation)
    }

    fn finish_prompt(&mut self, error: Option<String>) -> anyhow::Result<()> {
        if let Some(prompt) = self.prompt.take() {
            if let Some((client, id)) = prompt.reply_to {
                self.reply(client, id, error);
            } else {
                self.queue.complete_submission(error.is_some());
                self.publish_queue()?;
                if let Some(error) = error {
                    self.broadcast(Update::Failure(error))?;
                }
            }
        }
        Ok(())
    }

    async fn start_steer(
        &mut self,
        client: u64,
        id: u64,
        text: String,
    ) -> anyhow::Result<OperationId> {
        validate_prompt(&text)?;
        self.require_no_local_shell()?;
        ensure!(
            self.backend == BackendId::Codex,
            "{} cannot confirm native steering consumption in shared sessions",
            self.backend.name()
        );
        ensure!(
            self.steer.is_none(),
            "Wait for the outstanding Codex steer to be consumed"
        );
        ensure!(
            self.steering_available && self.status == AgentStatus::Running
                && self.prompt.is_none() && self.approval.is_none() && self.question.is_none()
                && self.tasks.delivery.is_none() && !self.tasks.coordinator.awaiting_receipt(),
            "Codex steering requires an active turn with confirmed native input identity and no pending decision"
        );
        let operation = self
            .dispatch(AgentRequest::Steer {
                prompt: PromptInput::text(text.clone()),
            })
            .await?;
        self.steer = Some(PendingSteer {
            request: (client, id),
            operation,
            text: text.clone(),
        });
        self.broadcast(Update::Steering(Some(text)))?;
        Ok(operation)
    }

    fn finish_steer(&mut self, error: Option<String>) -> anyhow::Result<()> {
        if let Some(pending) = self.steer.take() {
            self.broadcast(Update::Steering(None))?;
            self.reply(pending.request.0, pending.request.1, error);
        }
        Ok(())
    }

    fn supports_queue(&self) -> bool {
        matches!(self.backend, BackendId::Pi | BackendId::Codex)
    }

    fn verified_idle(&self) -> bool {
        self.status == AgentStatus::Idle
            && self.steer.is_none()
            && !self.live.compacting()
            && self.prompt.is_none()
            && self.approval.is_none()
            && self.question.is_none()
            && self.log.as_ref().is_some_and(LiveTranscript::switch_ready)
            && (self.backend != BackendId::Pi
                || self
                    .pi_idle
                    .as_ref()
                    .is_some_and(|idle| idle.has_changed().is_ok() && *idle.borrow()))
    }

    fn shutdown_idle(&self) -> bool {
        self.starting.is_none()
            && self.switching.is_none()
            && self.local_shell.is_none()
            && !self.tasks.coordinator.has_live_children()
            && if self.worker.is_some() {
                self.settled_binding().is_ok()
            } else {
                self.queue.is_empty()
            }
    }

    fn queued_text(&self) -> Vec<String> {
        self.queue
            .entries()
            .iter()
            .filter_map(|entry| entry.prompt.plain_text().map(str::to_owned))
            .collect()
    }

    fn publish_queue(&mut self) -> anyhow::Result<()> {
        self.broadcast(Update::PromptQueue(self.queued_text()))
    }

    async fn dispatch_queued(&mut self) -> anyhow::Result<()> {
        if self.tasks.delivery.is_some()
            || self.tasks.coordinator.awaiting_receipt()
            || self.queue.peek_next(false).is_none()
            || !self.verified_idle()
        {
            return Ok(());
        }
        let available = worktrees::available(&self.cwd, self.checkout.as_ref()).await;
        // The Pi adapter may have received more native activity during the workspace check.
        if !self.verified_idle() {
            return Ok(());
        }
        let entry = self.queue.take_next(false).expect("qualified queue head");
        let prompt = entry.prompt.clone();
        self.queue.begin_submission(entry);
        let result = async {
            ensure!(available?, "Saved workspace is unavailable or changed");
            self.dispatch(AgentRequest::Input { prompt }).await
        }
        .await;
        match result {
            Ok(operation) => {
                self.prompt = Some(PendingPrompt {
                    reply_to: None,
                    operation: Some(operation),
                })
            }
            Err(error) => {
                self.queue.complete_submission(true);
                self.publish_queue()?;
                self.broadcast(Update::Failure(format!(
                    "Queued prompt was not retried: {error}"
                )))?;
            }
        }
        Ok(())
    }

    async fn select_route(&mut self, route: Route, client: u64, id: u64) -> anyhow::Result<()> {
        ensure!(
            route.backend != BackendId::Dsh,
            "Shared DSH model selection is unavailable"
        );
        ensure!(
            route.model.as_ref().is_none_or(|model| {
                [&model.provider, &model.model]
                    .into_iter()
                    .chain(model.reasoning_effort.iter())
                    .all(|part| {
                        !part.trim().is_empty()
                            && part.len() <= 256
                            && !part.chars().any(char::is_control)
                    })
            }),
            "Invalid model route"
        );
        ensure!(
            self.starting.is_none() && self.prompt.is_none() && self.queue.is_empty(),
            "Wait for outstanding native input and queued work"
        );
        if self.worker.is_some() {
            return self.begin_switch(route, client, id).await;
        }
        if let Some(lease) = &self.lease {
            ensure!(
                lease.unsettled(None).await?.is_empty(),
                "Unsettled input; inspect history pending and do not replay uncertain work"
            );
            lease
                .save_shared_route(serde_json::to_string(&route)?)
                .await?;
        }
        self.backend = route.backend;
        self.route.clone_from(&route.model);
        self.broadcast(Update::Route(route))
    }

    fn executable_for(&self, backend: BackendId) -> Option<PathBuf> {
        self.executable
            .as_ref()
            .filter(|(owner, _)| *owner == backend)
            .map(|(_, path)| path.clone())
    }

    async fn switch_workspace(&mut self, selector: &str) -> anyhow::Result<()> {
        ensure!(selector.len() <= 4096, "Worktree selector is too long");
        let project = &self
            .checkout
            .as_ref()
            .context("This conversation has no saved Git project")?
            .project;
        let target = worktrees::resolve(project, selector).await?;
        if worktrees::same_path(&self.cwd, &target) {
            return Ok(());
        }
        ensure!(
            self.starting.is_none() && self.prompt.is_none() && self.queue.is_empty(),
            "Wait for input and queues to settle before switching worktrees"
        );
        if let Some(lease) = &self.lease {
            ensure!(
                lease.unsettled(None).await?.is_empty() && !lease.has_unsettled_tasks().await?,
                "Unsettled delivery or application tasks block switching worktrees"
            );
        }
        if self.worker.is_some() {
            self.switch_idle()?;
        }
        if let Some(lease) = &self.lease {
            lease.switch_workspace(&self.cwd, &target).await?;
        }
        self.stop_worker().await;
        self.tasks.coordinator.retire_parent();
        self.pi_approval = None;
        self.log = None;
        self.model = None;
        self.status = AgentStatus::Idle;
        self.can_review = false;
        self.pi_decision_ids.clear();
        self.previous_workspace = Some(std::mem::replace(&mut self.cwd, target.clone()));
        self.checkout.as_mut().expect("validated checkout").root = target.clone();
        self.broadcast(Update::Binding(None))?;
        self.broadcast(Update::Workspace(target))?;
        self.broadcast(Update::Route(Route {
            backend: self.backend,
            model: self.route.clone(),
        }))
    }

    async fn act(&mut self, action: Action) -> anyhow::Result<Option<OperationId>> {
        let supported = if self.backend == BackendId::Dsh {
            matches!(&action, Action::Prompt { .. } | Action::DismissTask { .. })
        } else {
            match &action {
                Action::QueueAfterTurn { .. } | Action::CancelQueuedPrompt => self.supports_queue(),
                Action::DelegateCodex { .. } => self.backend == BackendId::Codex,
                Action::Delegate { .. } => matches!(self.backend, BackendId::Pi | BackendId::Codex),
                Action::DecideApproval { .. } => self.backend != BackendId::Pi,
                Action::CancelChild { .. }
                | Action::RespondToChild { .. }
                | Action::AnswerQuestions { .. }
                | Action::CancelQuestions { .. } => self.backend != BackendId::Antigravity,
                Action::AnswerConfirmation { .. } => self.backend == BackendId::Pi,
                Action::Prompt { .. } | Action::Interrupt | Action::DismissTask { .. } => true,
                Action::Steer { .. } => unreachable!("handled by the session owner"),
                Action::AcquireLocalShell
                | Action::SelectRoute { .. }
                | Action::SwitchWorkspace { .. } => {
                    unreachable!("handled by the session owner")
                }
            }
        };
        ensure!(
            supported,
            "This action is unsupported in shared {} sessions",
            self.backend.name()
        );
        let request = match action {
            Action::AcquireLocalShell
            | Action::Steer { .. }
            | Action::SwitchWorkspace { .. }
            | Action::SelectRoute { .. } => {
                unreachable!("handled by the session owner")
            }
            Action::QueueAfterTurn { text } => {
                validate_prompt(&text)?;
                ensure!(
                    self.binding().is_some(),
                    "Queueing requires a live native binding"
                );
                ensure!(
                    self.queue.len() < MAX_QUEUED_PROMPTS,
                    "The after-turn queue is full"
                );
                self.queue
                    .push(PromptInput::text(text), PromptDelivery::AfterTurn);
                self.publish_queue()?;
                return Ok(None);
            }
            Action::CancelQueuedPrompt => {
                ensure!(
                    self.steer.is_none(),
                    "Codex cannot clear a native steer; wait for consumption"
                );
                ensure!(
                    self.queue.cancel_latest().is_some(),
                    "No cancellable queued prompt"
                );
                self.publish_queue()?;
                return Ok(None);
            }
            Action::DelegateCodex { brief } => {
                self.start_child("codex", brief).await?;
                return Ok(None);
            }
            Action::Delegate { agent, brief } => {
                self.start_child(&agent, brief).await?;
                return Ok(None);
            }
            Action::CancelChild { task } => {
                self.cancel_child(&task).await?;
                return Ok(None);
            }
            Action::DismissTask { task } => {
                self.lease
                    .as_ref()
                    .context("No saved application tasks")?
                    .dismiss_task(TaskId::parse(&task)?)
                    .await?;
                return Ok(None);
            }
            Action::RespondToChild { task, response } => {
                self.answer_child(&task, response)?;
                return Ok(None);
            }
            Action::Prompt { text } => {
                if self.backend == BackendId::Dsh {
                    ensure!(
                        self.dsh.is_some(),
                        "Saved DSH history is read-only without a live shared binding"
                    );
                    ensure!(
                        self.log.as_ref().is_none_or(LiveTranscript::switch_ready),
                        "{}",
                        if self.log.as_ref().is_some_and(LiveTranscript::admitted) {
                            if self.dsh_settlement {
                                dsh::SETTLING
                            } else {
                                dsh::ADMITTED
                            }
                        } else {
                            dsh::UNCONFIRMED
                        }
                    );
                }
                validate_prompt(&text)?;
                ensure!(
                    self.queue.is_empty(),
                    "Use the after-turn queue; an earlier queued prompt is pending"
                );
                ensure!(
                    self.prompt.is_none()
                        && self.tasks.delivery.is_none()
                        && !self.tasks.coordinator.awaiting_receipt()
                        && self.status == AgentStatus::Idle
                        && self.approval.is_none()
                        && self.question.is_none(),
                    "Wait for the current work to settle"
                );
                ensure!(
                    worktrees::available(&self.cwd, self.checkout.as_ref()).await?,
                    "Saved workspace is unavailable or changed"
                );
                if self.worker.is_none() {
                    self.activate(text).await?;
                    return Ok(None);
                }
                if self.supports_queue() {
                    ensure!(self.verified_idle(), "Wait for verified native idle");
                }
                AgentRequest::Input {
                    prompt: PromptInput::text(text),
                }
            }
            Action::Interrupt => {
                ensure!(
                    self.steer.is_none(),
                    "Wait for outstanding steering before interrupting"
                );
                ensure!(
                    self.queue.is_empty(),
                    "Cancel queued prompts before interrupting"
                );
                ensure!(
                    self.status != AgentStatus::Idle,
                    "No active native work to interrupt"
                );
                AgentRequest::Interrupt
            }
            Action::DecideApproval { key, decision } => {
                ensure!(
                    self.can_review
                        && self.approval.as_ref() == Some(&key)
                        && self.binding() == Some(key.binding),
                    "Approval is no longer pending on this binding"
                );
                self.dispatch(AgentRequest::DecideApproval { key, decision })
                    .await?;
                self.approval = None;
                return Ok(None);
            }
            Action::AnswerConfirmation {
                session_id,
                request_id,
                allow,
            } => {
                ensure!(
                    self.backend == BackendId::Pi
                        && self.matches_session(&session_id)
                        && self
                            .approval
                            .as_ref()
                            .is_some_and(|key| key.request_id == request_id
                                && self.binding() == Some(key.binding)),
                    "Confirmation is no longer pending on this binding and session"
                );
                self.dispatch(AgentRequest::ApprovalAnswer {
                    id: request_id,
                    allow,
                })
                .await?;
                self.withdraw_approval()?;
                return Ok(None);
            }
            Action::AnswerQuestions {
                session_id,
                request_id,
                answers,
            } => {
                let questions = self.pending_questions(&session_id, &request_id)?;
                if self.backend == BackendId::Pi {
                    ensure!(
                        matches!((questions, answers.as_slice()), ([question], [answer])
                        if answer.id == question.id && answer.custom.is_none()
                            && matches!(answer.selected.as_slice(), [selected]
                                if question.options.iter().flatten().any(|option| &option.label == selected))),
                        "Choose one of the options from the pending Pi question"
                    );
                }
                self.dispatch(AgentRequest::AnswerQuestions {
                    request_id,
                    answers,
                })
                .await?;
                self.withdraw_question("answered")?;
                return Ok(None);
            }
            Action::CancelQuestions {
                session_id,
                request_id,
            } => {
                self.pending_questions(&session_id, &request_id)?;
                self.dispatch(AgentRequest::CancelQuestions { request_id })
                    .await?;
                self.withdraw_question("cancelled")?;
                return Ok(None);
            }
        };
        self.dispatch(request).await.map(Some)
    }

    fn matches_session(&self, session_id: &str) -> bool {
        self.log
            .as_ref()
            .is_some_and(|log| log.session() == session_id)
    }

    fn pending_questions(
        &self,
        session_id: &str,
        request_id: &str,
    ) -> anyhow::Result<&[e_runtime::agent::Question]> {
        self.question
            .as_ref()
            .filter(|(id, _)| id == request_id && self.matches_session(session_id))
            .map(|(_, questions)| questions.as_slice())
            .context("Question is no longer pending on this binding and session")
    }

    fn register_pi_decision(&mut self, id: &str) -> anyhow::Result<()> {
        ensure!(
            self.approval.is_none()
                && self.question.is_none()
                && self.pi_decision_ids.len() < 4096
                && self.pi_decision_ids.insert(id.into()),
            "Pi sent an overlapping, repeated, or excessive extension decision"
        );
        Ok(())
    }

    fn withdraw_approval(&mut self) -> anyhow::Result<()> {
        if let Some(key) = self.approval.take() {
            self.broadcast(Update::Agent(AgentEvent::Interaction(
                InteractionEvent::ApprovalWithdrawn { key },
            )))?;
        }
        Ok(())
    }

    fn withdraw_question(&mut self, outcome: &str) -> anyhow::Result<()> {
        if let Some((request_id, _)) = self.question.take() {
            self.broadcast(Update::Agent(AgentEvent::Interaction(
                InteractionEvent::QuestionResolved {
                    request_id,
                    outcome: outcome.into(),
                },
            )))?;
        }
        Ok(())
    }

    fn allocate_binding(&mut self) -> anyhow::Result<Binding> {
        self.epoch = self
            .epoch
            .checked_add(1)
            .filter(|epoch| *epoch < 1 << 31)
            .context("Binding epochs exhausted")?;
        Ok(Binding {
            instance: self.instance,
            epoch: self.epoch,
        })
    }

    async fn activate(&mut self, prompt: String) -> anyhow::Result<()> {
        self.require_no_local_shell()?;
        if self.lease.is_none() {
            let lease = self
                .store
                .create_provisional(
                    self.id.clone(),
                    self.cwd.clone(),
                    self.checkout.clone(),
                    self.previous_workspace.as_deref(),
                )
                .await?;
            self.lease = Some(lease.clone());
            lease
                .save_shared_route(serde_json::to_string(&Route {
                    backend: self.backend,
                    model: self.route.clone(),
                })?)
                .await?;
        }
        let binding = self.allocate_binding()?;
        let lease = self.lease.as_ref().expect("lease reserved");
        ensure!(
            lease.unsettled(None).await?.is_empty(),
            "Unsettled input; inspect history pending and do not replay uncertain work"
        );
        if self.backend == BackendId::Dsh {
            ensure!(
                !lease.has_unsettled_tasks().await?,
                "Unsettled application tasks or results; inspect history tasks"
            );
        }
        let (plan, worker) = activation::Plan::open(
            self.backend,
            lease,
            &self.cwd,
            self.executable_for(self.backend),
            self.route.clone(),
            binding,
            self.previous_workspace.is_some(),
            self.pi_approval.as_ref().and_then(|(owner, approve)| {
                (self.cwd.canonicalize().as_ref().ok() == Some(owner)).then_some(*approve)
            }),
            self.dsh.clone(),
            false,
        )
        .await?;
        self.pi_idle = plan.pi_idle();
        self.worker = Some(worker);
        self.starting = Some(Starting {
            plan,
            prompt,
            deadline: Instant::now() + STARTUP_TIMEOUT,
            attached: None,
            catalog: None,
            continuation: None,
            snapshot: false,
        });
        Ok(())
    }

    async fn dispatch(&mut self, mut request: AgentRequest) -> anyhow::Result<OperationId> {
        let log = self
            .log
            .as_mut()
            .context("Wait for a confirmed application binding")?;
        let sender = self
            .worker
            .as_ref()
            .context("No active worker")?
            .command_sender();
        self.operation = self
            .operation
            .checked_add(1)
            .context("Native operation IDs exhausted")?;
        let operation = OperationId(self.operation);
        let is_input = matches!(request, AgentRequest::Input { .. });
        if is_input {
            ensure!(log.switch_ready(), "Previous native input is not settled");
        }
        drop(
            sender
                .try_reserve()
                .map_err(|_| anyhow::anyhow!("Native request queue is unavailable"))?,
        );
        if self.backend == BackendId::Dsh && is_input {
            log.prepare_shared_dsh(operation, &mut request, !self.dsh_admission)
                .await?;
        } else if let AgentRequest::Steer { prompt } = &request {
            log.prepare_steer(operation, prompt).await?;
        } else {
            log.before_send(operation, &mut request, Vec::new()).await?;
        }
        if sender
            .try_send(CommandEnvelope {
                operation,
                command: RuntimeCommand::Agent(request),
            })
            .is_err()
        {
            log.rejection(Some(operation), RuntimeErrorKind::Rejected)
                .await?;
            anyhow::bail!("Native request queue is unavailable");
        }
        Ok(operation)
    }

    async fn native(&mut self, event: RuntimeEvent) -> anyhow::Result<()> {
        if self
            .worker
            .as_ref()
            .is_none_or(|worker| worker.binding() != event.binding)
        {
            return Ok(());
        }
        if self.backend == BackendId::Codex {
            self.native_children_unverified |= routes::observed_collaboration(&event.kind);
        }
        if let Some(starting) = &mut self.starting {
            match event.kind {
                RuntimeEventKind::Agent(AgentEvent::Session(SessionEvent::Attached(attached))) => {
                    ensure!(
                        starting.attached.replace(attached).is_none(),
                        "Ambiguous native startup attachment"
                    );
                }
                RuntimeEventKind::Agent(AgentEvent::Timeline(TimelineEvent::Snapshot {
                    records,
                    truncated,
                })) => {
                    ensure!(!starting.snapshot, "Ambiguous native startup snapshot");
                    starting.plan.validate_snapshot(&records, truncated)?;
                    starting.snapshot = true;
                }
                RuntimeEventKind::Agent(AgentEvent::Catalog(
                    catalog @ CatalogEvent::Models { .. },
                )) => starting.catalog = Some(catalog),
                RuntimeEventKind::Continuation(continuation) => {
                    ensure!(
                        starting.continuation.replace(continuation).is_none(),
                        "Ambiguous native continuation"
                    );
                }
                RuntimeEventKind::Agent(
                    AgentEvent::Catalog(CatalogEvent::Commands(_) | CatalogEvent::Skills(_))
                    | AgentEvent::Session(
                        SessionEvent::Cost { .. }
                        | SessionEvent::Delegation { .. }
                        | SessionEvent::FastMode(_),
                    )
                    | AgentEvent::Mcp(_),
                ) if self.backend == BackendId::Pi => {}
                RuntimeEventKind::Agent(
                    AgentEvent::Catalog(
                        CatalogEvent::Commands(_)
                        | CatalogEvent::Skills(_)
                        | CatalogEvent::Presets(_),
                    )
                    | AgentEvent::Session(
                        SessionEvent::Title(_) | SessionEvent::Status(AgentStatus::Idle),
                    ),
                ) if self.backend == BackendId::Dsh => {}
                RuntimeEventKind::Agent(AgentEvent::Interaction(InteractionEvent::AsapQueue {
                    prompts,
                    operation: None,
                    error: None,
                    ..
                })) if self.backend == BackendId::Dsh && prompts.is_empty() => {}
                RuntimeEventKind::Ready(capabilities) => {
                    let starting = self.starting.take().expect("startup active");
                    let attached = starting
                        .attached
                        .context("Native readiness omitted attachment")?;
                    ensure!(
                        starting.snapshot || !starting.plan.requires_snapshot(),
                        "Native readiness omitted its startup snapshot"
                    );
                    let model = match &starting.catalog {
                        Some(CatalogEvent::Models { current, .. }) => current.as_ref(),
                        _ => None,
                    };
                    let (log, notice, bridge, aliases) = starting
                        .plan
                        .commit(
                            self.lease.as_ref().expect("startup lease"),
                            &attached,
                            model,
                            starting.continuation,
                            None,
                        )
                        .await?;
                    self.log = Some(log);
                    self.tasks.bridge = bridge.map(|bridge| (event.binding, bridge));
                    self.tasks.aliases = aliases;
                    if self.backend == BackendId::Dsh {
                        self.dsh_admission =
                            matches!(capabilities.prompt_admission, Support::Available { .. });
                        self.dsh_settlement =
                            matches!(capabilities.prompt_settlement, Support::Available { .. });
                    }
                    self.can_review = self.backend != BackendId::Dsh
                        && matches!(capabilities.approvals, Support::Available { .. });
                    self.model = model.cloned();
                    self.broadcast(Update::Binding(Some(event.binding)))?;
                    self.broadcast(Update::Agent(AgentEvent::Session(SessionEvent::Attached(
                        attached,
                    ))))?;
                    if let Some(notice) = notice {
                        self.broadcast(Update::Notice(notice))?;
                    }
                    if let Some(catalog) = starting.catalog {
                        self.broadcast(Update::Agent(AgentEvent::Catalog(catalog)))?;
                    }
                    let operation = self
                        .dispatch(AgentRequest::Input {
                            prompt: PromptInput::text(starting.prompt),
                        })
                        .await?;
                    self.prompt
                        .as_mut()
                        .expect("reserved startup prompt")
                        .operation = Some(operation);
                    if self.backend == BackendId::Dsh && !self.dsh_admission {
                        self.dsh_delivery_status(Some(dsh::UNCONFIRMED))?;
                        self.finish_prompt(Some(dsh::UNCONFIRMED.into()))?;
                    }
                }
                RuntimeEventKind::Error(error) => return Err(error.into()),
                _ => anyhow::bail!("Native worker emitted unexpected work before readiness"),
            }
            return Ok(());
        }
        let operation = event.operation;
        match event.kind {
            RuntimeEventKind::SteeringAvailable => {
                ensure!(
                    self.backend == BackendId::Codex
                        && self.log.as_ref().is_some_and(|log| log.owns(operation)),
                    "Unexpected native steering capability"
                );
                self.steering_available = true;
            }
            RuntimeEventKind::SteerConsumed(record) => {
                let steer = self
                    .steer
                    .as_ref()
                    .filter(|steer| Some(steer.operation) == operation)
                    .context("Unexpected native steering consumption")?;
                self.log
                    .as_mut()
                    .context("No steering transcript")?
                    .consume_steer(steer.operation)
                    .await?;
                self.broadcast(Update::Agent(AgentEvent::Timeline(TimelineEvent::Append(
                    record,
                ))))?;
                self.finish_steer(None)?;
            }
            RuntimeEventKind::Agent(mut event) => {
                let is_pi = self.backend == BackendId::Pi;
                if self.backend == BackendId::Dsh {
                    match &event {
                        AgentEvent::Interaction(
                            InteractionEvent::Approval { .. } | InteractionEvent::Question { .. },
                        ) => {
                            return self.broadcast(Update::Failure(
                                "The native DSH session requested input that this shared route cannot answer".into(),
                            ));
                        }
                        AgentEvent::Catalog(
                            CatalogEvent::Commands(_)
                            | CatalogEvent::Presets(_)
                            | CatalogEvent::Skills(_),
                        )
                        | AgentEvent::Interaction(
                            InteractionEvent::AsapQueue { .. }
                            | InteractionEvent::QuestionResolved { .. },
                        ) => return Ok(()),
                        _ => {}
                    }
                }
                match &event {
                    AgentEvent::Interaction(InteractionEvent::Error { code, message })
                        if is_pi
                            && code
                                == crate::backends::pi::adapter::UNSUPPORTED_SHARED_DECISION =>
                    {
                        anyhow::bail!("{message}")
                    }
                    AgentEvent::Interaction(InteractionEvent::Approval {
                        id,
                        review: None,
                        ..
                    }) if is_pi => {
                        self.register_pi_decision(id)?;
                        self.approval = Some(ApprovalKey {
                            binding: self.binding().context("Missing Pi decision binding")?,
                            request_id: id.clone(),
                        });
                    }
                    AgentEvent::Session(SessionEvent::Attached(_) | SessionEvent::List { .. })
                    | AgentEvent::Timeline(
                        TimelineEvent::Snapshot { .. } | TimelineEvent::History { .. },
                    ) => anyhow::bail!("Unexpected native attachment or history replacement"),
                    AgentEvent::Session(SessionEvent::Status(status)) => {
                        self.status = status.clone();
                        if *status == AgentStatus::Idle {
                            self.steering_available = false;
                        }
                    }
                    AgentEvent::Catalog(CatalogEvent::Models { current, .. }) => {
                        self.model.clone_from(current)
                    }
                    AgentEvent::Interaction(InteractionEvent::Approval {
                        review: Some(review),
                        label,
                        ..
                    }) => {
                        ensure!(
                            Some(review.key.binding) == self.binding()
                                && self.can_review
                                && review.is_reviewable(label),
                            "Native approval review did not match the active binding"
                        );
                        self.approval = Some(review.key.clone());
                    }
                    AgentEvent::Interaction(InteractionEvent::ApprovalWithdrawn { key })
                        if self.approval.as_ref() == Some(key) =>
                    {
                        self.approval = None
                    }
                    AgentEvent::Interaction(InteractionEvent::Question {
                        request_id,
                        session_id,
                        questions,
                    }) if self.matches_session(session_id) => {
                        if is_pi {
                            self.register_pi_decision(request_id)?;
                        }
                        self.question = Some((request_id.clone(), questions.clone()));
                    }
                    AgentEvent::Interaction(InteractionEvent::Question { .. }) if is_pi => {
                        anyhow::bail!("Pi sent an extension decision for another native session");
                    }
                    AgentEvent::Interaction(InteractionEvent::QuestionResolved {
                        request_id,
                        ..
                    }) if self
                        .question
                        .as_ref()
                        .is_some_and(|(id, _)| id == request_id) =>
                    {
                        self.question = None;
                    }
                    // Unowned decisions and local/private controls are not shared.
                    AgentEvent::Interaction(
                        InteractionEvent::Approval { .. }
                        | InteractionEvent::Question { .. }
                        | InteractionEvent::SetEditorText { .. }
                        | InteractionEvent::AuthStarted { .. }
                        | InteractionEvent::AuthPrompt(_)
                        | InteractionEvent::AuthPromptWithdrawn { .. }
                        | InteractionEvent::AuthNotice(_)
                        | InteractionEvent::AuthFinished { .. },
                    )
                    | AgentEvent::Catalog(
                        CatalogEvent::Login { .. } | CatalogEvent::Authentication { .. },
                    )
                    | AgentEvent::Mcp(_) => return Ok(()),
                    _ => (),
                }
                let awaiting_admission = self.owns_prompt(operation)
                    || (is_pi
                        && self
                            .prompt
                            .as_ref()
                            .is_some_and(|prompt| prompt.operation.is_some()));
                let pi_finished = is_pi
                    && matches!(&event, AgentEvent::Timeline(TimelineEvent::Append(record))
                    if matches!(record.fact, e_runtime::agent::TimelineFact::RunFinished));
                if pi_finished {
                    self.withdraw_approval()?;
                    self.withdraw_question("retired")?;
                }
                let mut admitted = false;
                if let Some(log) = &mut self.log {
                    if is_pi && log.pi_rejection(&event).await?.is_some() {
                        self.finish_prompt(Some("Pi rejected the prompt".into()))?;
                        return Ok(());
                    }
                    if !is_pi {
                        log.original_echo(&mut event);
                    }
                    let model = self
                        .model
                        .as_ref()
                        .filter(|model| {
                            [&model.provider, &model.model].iter().all(|id| {
                                !id.trim().is_empty()
                                    && id.len() <= 256
                                    && !id.chars().any(char::is_control)
                            })
                        })
                        .map(|model| UsedModel {
                            backend: self.backend,
                            provider: model.provider.clone(),
                            model: model.model.clone(),
                        });
                    log.observe(operation, &event, model).await?;
                    admitted = awaiting_admission && log.admitted();
                    if is_pi {
                        log.original_echo(&mut event);
                        if pi_finished {
                            ensure!(
                                !awaiting_admission,
                                "Pi settled without confirming prompt admission"
                            );
                            if log.switch_ready() {
                                pi::save_native(
                                    self.lease.as_ref().expect("active lease"),
                                    &self.cwd,
                                    log,
                                )
                                .await?;
                            }
                        }
                    }
                }
                if pi_finished {
                    self.settle_pi_followup().await;
                }
                self.observe_task_result(operation, &event).await?;
                let dsh_settled = self.backend == BackendId::Dsh
                    && matches!(
                        &event,
                        AgentEvent::Interaction(InteractionEvent::PromptSettlement { .. })
                    );
                self.broadcast(Update::Agent(event))?;
                if self.backend == BackendId::Dsh {
                    if admitted {
                        self.dsh_delivery_status(Some(if self.dsh_settlement {
                            dsh::SETTLING
                        } else {
                            dsh::ADMITTED
                        }))?;
                    } else if dsh_settled
                        && self.log.as_ref().is_some_and(LiveTranscript::switch_ready)
                    {
                        self.dsh_delivery_status(None)?;
                    }
                }
                if admitted {
                    self.finish_prompt(None)?;
                }
            }
            RuntimeEventKind::Error(error) => {
                if self
                    .steer
                    .as_ref()
                    .is_some_and(|steer| Some(steer.operation) == operation)
                {
                    if self
                        .log
                        .as_mut()
                        .context("No steering transcript")?
                        .rejection(operation, error.kind)
                        .await?
                        .is_some()
                    {
                        self.steering_available = false;
                        return self
                            .finish_steer(Some(format!("Codex rejected steering: {error}")));
                    }
                    return Err(error.into());
                }
                if self.backend == BackendId::Dsh
                    && error.kind == RuntimeErrorKind::Uncertain
                    && self.owns_prompt(operation)
                {
                    self.dsh_delivery_status(Some(dsh::UNCONFIRMED))?;
                    self.finish_prompt(Some(dsh::UNCONFIRMED.into()))?;
                    return Ok(());
                }
                if let Some(log) = &mut self.log {
                    if log.rejection(operation, error.kind).await?.is_some()
                        && self.owns_prompt(operation)
                    {
                        self.finish_prompt(Some(format!(
                            "Native backend rejected the prompt: {error}"
                        )))?;
                        return Ok(());
                    }
                }
                if self
                    .tasks
                    .delivery
                    .as_ref()
                    .is_some_and(|delivery| delivery.owns(operation))
                {
                    self.finish_task_delivery(false).await?;
                }
                if operation.is_none()
                    || error.kind == RuntimeErrorKind::Transport
                    || (error.kind == RuntimeErrorKind::Uncertain
                        && self.owns_prompt(operation)
                        && self
                            .prompt
                            .as_ref()
                            .is_some_and(|prompt| prompt.reply_to.is_none()))
                {
                    return Err(error.into());
                }
                self.broadcast(Update::Failure(error.to_string()))?;
            }
            _ => (),
        }
        Ok(())
    }

    fn dsh_delivery_status(&mut self, text: Option<&str>) -> anyhow::Result<()> {
        self.broadcast(Update::Agent(AgentEvent::Session(
            SessionEvent::ExtensionStatus {
                key: dsh::STATUS_KEY.into(),
                text: text.map(str::to_owned),
            },
        )))
    }

    async fn stop_worker(&mut self) {
        self.tasks.bridge = None;
        self.steering_available = false;
        self.starting = None;
        self.pi_idle = None;
        if let Some(mut worker) = self.worker.take() {
            let _ = worker.shutdown().await;
        }
        self.tasks.aliases = None;
    }

    async fn retire(&mut self, error: &str) {
        self.cancel_switch("Source native binding retired before route confirmation");
        if let Some(prompt) = &self.prompt {
            let message = if prompt.operation.is_some() {
                format!("Prompt admission is unknown; it was not retried: {error}")
            } else {
                format!("Prompt was not sent: {error}")
            };
            let _ = self.finish_prompt(Some(message));
        }
        let _ = self.finish_steer(Some(format!(
            "Steering consumption is unknown; it was not retried: {error}"
        )));
        let message = if self.backend == BackendId::Dsh
            && self.log.as_ref().is_some_and(|log| !log.switch_ready())
        {
            format!(
                "Native DSH settlement was not confirmed; the prompt will not be retried: {error}"
            )
        } else {
            error.into()
        };
        let _ = self.broadcast(Update::Failure(message));
        let _ = self.withdraw_approval();
        let _ = self.withdraw_question("retired");
        self.pi_decision_ids.clear();
        if self.backend == BackendId::Dsh && self.log.is_some() {
            self.dsh = None;
        }
        self.log = None;
        self.status = AgentStatus::Idle;
        self.can_review = false;
        self.stop_worker().await;
        let _ = self.broadcast(Update::Binding(None));
        let _ = self.broadcast(Update::Route(Route {
            backend: self.backend,
            model: self.route.clone(),
        }));
        if let Err(error) = self.stop_tasks().await {
            let _ = self.broadcast(Update::Failure(format!(
                "Could not reconcile shared tasks: {error}"
            )));
        }
    }
}

#[derive(serde::Deserialize)]
struct SavedDraft {
    agent: String,
    route: Option<SavedRoute>,
}
#[derive(serde::Deserialize)]
struct SavedRoute {
    provider: String,
    model: String,
    effort: Option<String>,
}

async fn page(
    lease: Option<&Conversation>,
    before: Option<Watermark>,
) -> anyhow::Result<(Wire, Option<Watermark>)> {
    let mut next = None;
    let mut entries = Vec::new();
    if let Some(lease) = lease {
        let page = lease.recent_records(before).await?;
        // Worst-case JSON escaping of four bounded text records fits a single frame.
        let start = page.entries.len().saturating_sub(4);
        next = if start > 0 {
            Some(page.entries[start].0)
        } else {
            page.next_after
        };
        for (sequence, entry) in page.entries.into_iter().skip(start) {
            let fact = match entry {
                LocalRecord::CenteredNotice(text) => HistoryFact::Notice(text),
                LocalRecord::Captured(record) => match record.content {
                    RecordContent::User { text } => HistoryFact::User(text),
                    RecordContent::Assistant { text } => HistoryFact::Assistant(text),
                    RecordContent::ToolSummary { tool, summary } => {
                        HistoryFact::Tool { tool, summary }
                    }
                    _ => continue,
                },
            };
            entries.push(HistoryEntry {
                sequence: sequence.sequence(),
                fact,
            });
        }
    }
    let message = ServerMessage::History {
        before: next.map(Watermark::sequence),
        entries,
    };
    measure(&message)?;
    Ok((Arc::new(message), next))
}
