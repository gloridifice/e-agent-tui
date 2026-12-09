//! Independently scheduled Pi session I/O. Terminal input never waits for this loop.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use e_runtime::{
    agent::{AuthOutcomeKind, CatalogEvent, InteractionEvent, SessionEvent, TimelineEvent},
    side::{SessionEnvelope, SessionId, SideCreation, SidePreparationResult, SideSessionSeed},
    spawn_runtime, AgentEvent, AgentRequest, Binding, Capabilities, CommandEnvelope,
    RuntimeCommand, RuntimeError, RuntimeErrorKind, RuntimeEventKind, RuntimeEventSender,
    RuntimeHandle, Support,
};
use tokio::sync::{mpsc, watch};

use super::{
    adapter::{AdapterOutput, AUTH_REFRESH_COMMAND},
    auth::{control_from_record, AuthAction, AuthAssets, AuthControl, AuthManager},
    process::{PiLaunchOptions, PiProcessEvent},
    protocol::RpcCommand,
    session_runtime::PiSessionRuntime,
    side::PreparedSideFile,
    Availability,
};

type EventObserver = dyn FnMut(&mut AgentEvent) -> Option<String> + Send;

pub enum SessionWorkerEvent {
    Agent(Box<AgentEvent>),
    Availability(Availability),
    Ready,
    SidePrepared {
        creation: SideCreation,
        result: SidePreparationResult,
        artifact: Option<PreparedSideFile>,
    },
    Fatal(String),
}

pub struct SessionWorker {
    id: SessionId,
    runtime: RuntimeHandle,
    preparations: mpsc::Sender<SideCreation>,
    retry_config: watch::Sender<bool>,
    cancellation: watch::Sender<Option<SideCreation>>,
    events: mpsc::Receiver<SessionEnvelope<SessionWorkerEvent>>,
    switch_idle: watch::Receiver<bool>,
}

impl SessionWorker {
    pub fn start_seeded(
        binding: Binding,
        launch: PiLaunchOptions,
        compaction_path: Option<std::path::PathBuf>,
        observe: impl FnMut(&mut AgentEvent) -> Option<String> + Send + 'static,
        error_auto_retry: bool,
        seed: Option<SideSessionSeed>,
    ) -> Self {
        let (preparations, preparation_rx) = mpsc::channel(1);
        let (retry_config, retry_rx) = watch::channel(error_auto_retry);
        let (cancellation, cancel_rx) = watch::channel(None);
        let (event_tx, events) = mpsc::channel(16);
        let (idle_tx, switch_idle) = watch::channel(false);
        let id = SessionId(binding.instance);
        let runtime = start_runtime(
            binding,
            launch,
            compaction_path,
            Box::new(observe),
            seed,
            SidePorts {
                preparations: preparation_rx,
                retry_config: retry_rx,
                cancellation: cancel_rx,
                events: event_tx,
                switch_idle: idle_tx,
            },
        );
        Self {
            id,
            runtime,
            preparations,
            retry_config,
            cancellation,
            events,
            switch_idle,
        }
    }

    pub fn switch_idle(&self) -> bool {
        *self.switch_idle.borrow()
    }

    pub fn requests(&self) -> mpsc::Sender<CommandEnvelope> {
        self.runtime.command_sender()
    }

    pub fn prepare_side(&self, creation: SideCreation) -> Result<(), String> {
        if creation.source() != self.id {
            return Err("The side source no longer belongs to this worker".into());
        }
        self.preparations
            .try_send(creation)
            .map_err(|_| "Side preparation is unavailable or already queued".into())
    }

    pub fn cancel_side(&self, creation: SideCreation) {
        self.cancellation.send_replace(Some(creation));
    }

    pub fn set_error_auto_retry(&self, value: bool) {
        self.retry_config.send_if_modified(|current| {
            if *current == value {
                false
            } else {
                *current = value;
                true
            }
        });
    }

    pub async fn recv(&mut self) -> Option<SessionEnvelope<SessionWorkerEvent>> {
        loop {
            tokio::select! {
                local = self.events.recv(), if !(self.events.is_closed() && self.events.is_empty()) => {
                    if local.is_some() { return local; }
                }
                event = self.runtime.recv() => {
                    let event = event?;
                    if event.binding != self.runtime.binding() { continue; }
                    let payload = match event.kind {
                        RuntimeEventKind::Agent(value) => SessionWorkerEvent::Agent(Box::new(value)),
                        RuntimeEventKind::Ready(_) => SessionWorkerEvent::Ready,
                        RuntimeEventKind::Error(error) if event.operation.is_none() => SessionWorkerEvent::Fatal(error.to_string()),
                        RuntimeEventKind::Error(error) => SessionWorkerEvent::Agent(Box::new(error_event("pi-request", error.to_string()))),
                        _ => continue,
                    };
                    return Some(SessionEnvelope { session: self.id, payload });
                }
            }
        }
    }

    pub fn request_shutdown(&self) {
        self.runtime.request_shutdown();
    }

    pub async fn shutdown(&mut self) -> Result<(), RuntimeError> {
        self.runtime.shutdown().await
    }
}

struct SidePorts {
    preparations: mpsc::Receiver<SideCreation>,
    retry_config: watch::Receiver<bool>,
    cancellation: watch::Receiver<Option<SideCreation>>,
    events: mpsc::Sender<SessionEnvelope<SessionWorkerEvent>>,
    switch_idle: watch::Sender<bool>,
}

fn start_runtime(
    binding: Binding,
    launch: PiLaunchOptions,
    compaction_path: Option<std::path::PathBuf>,
    observe: Box<EventObserver>,
    seed: Option<SideSessionSeed>,
    side: SidePorts,
) -> RuntimeHandle {
    spawn_runtime(binding, |endpoint| async move {
        let mut stop_rx = endpoint.shutdown;
        let prepared = tokio::select! {
            biased;
            _ = stop_rx.wait_for(|stop| *stop) => return Ok(()),
            prepared = tokio::time::timeout(Duration::from_secs(30), prepare(launch, compaction_path)) => prepared.unwrap_or_else(|_| Err("Pi process startup timed out".into())),
        };
        let result = match prepared {
            Ok((mut runtime, mut auth)) => {
                let mut io = WorkerIo {
                    id: SessionId(binding.instance),
                    events: &side.events,
                    runtime_events: endpoint.events,
                    observe,
                    reported_history_error: None,
                    pending: VecDeque::new(),
                };
                let result = tokio::select! {
                    biased;
                    _ = stop_rx.wait_for(|stop| *stop) => Ok(()),
                    result = async {
                        if let Some(seed) = seed {
                            tokio::time::timeout(Duration::from_secs(30), initialize_seed(&mut runtime, &mut auth, seed)).await
                                .map_err(|_| "Side session initialization timed out".to_owned())??;
                        }
                        run(&mut runtime, &mut auth, &mut io, WorkerInbox {
                            requests: endpoint.commands, preparations: side.preparations, retry_config: side.retry_config, cancellation: side.cancellation, switch_idle: side.switch_idle,
                        }).await
                    } => result,
                };
                auth.shutdown().await;
                runtime.process.shutdown().await;
                result
            }
            Err(error) => Err(error),
        };
        result.map_err(|message| RuntimeError::new(RuntimeErrorKind::Transport, message))
    })
}

/// Default Pi launch without the application's optional second-pane controls.
#[derive(Default)]
pub struct PiFactory {
    pub executable: Option<String>,
    pub compaction_path: Option<std::path::PathBuf>,
}

impl PiFactory {
    pub fn open_session(
        binding: Binding,
        options: PiLaunchOptions,
        compaction_path: Option<std::path::PathBuf>,
        error_auto_retry: bool,
    ) -> RuntimeHandle {
        Self::open_with_idle(binding, options, compaction_path, error_auto_retry).0
    }

    pub(crate) fn open_with_idle(
        binding: Binding,
        options: PiLaunchOptions,
        compaction_path: Option<std::path::PathBuf>,
        error_auto_retry: bool,
    ) -> (RuntimeHandle, watch::Receiver<bool>) {
        let (switch_idle, idle) = watch::channel(false);
        let (_preparations, preparations) = mpsc::channel(1);
        let (_retry_config, retry_config) = watch::channel(error_auto_retry);
        let (_cancellation, cancellation) = watch::channel(None);
        let (events, _event_rx) = mpsc::channel(1);
        let runtime = start_runtime(
            binding,
            options,
            compaction_path,
            Box::new(|_| None),
            None,
            SidePorts {
                preparations,
                retry_config,
                cancellation,
                events,
                switch_idle,
            },
        );
        (runtime, idle)
    }
}

impl e_runtime::RuntimeFactory for PiFactory {
    fn backend(&self) -> e_runtime::BackendId {
        e_runtime::BackendId::Pi
    }

    fn open(&self, launch: e_runtime::LaunchRequest) -> Result<RuntimeHandle, RuntimeError> {
        let mut options = PiLaunchOptions::for_cwd(&launch.cwd);
        if let Some(executable) = &self.executable {
            options.executable = executable.clone();
        }
        if matches!(
            launch.policy,
            e_runtime::LaunchPolicy::ConstrainedChild { .. }
        ) {
            return super::constrained_child::open(launch, options);
        }
        options.system_guidance = launch.system_guidance;
        options.session = match launch.continuation {
            Some(value) if value.backend == self.backend() && !value.resume_ref.is_empty() => {
                Some(value.resume_ref)
            }
            None => None,
            _ => {
                return Err(RuntimeError::new(
                    RuntimeErrorKind::Rejected,
                    "invalid Pi continuation",
                ))
            }
        };
        if !launch.host_tools.is_empty() || launch.host_mcp.is_some() {
            return Err(RuntimeError::new(
                RuntimeErrorKind::Unsupported,
                "Pi does not expose application host tools through this factory",
            ));
        }
        options.initial_route = launch.initial_route;
        Ok(Self::open_session(
            launch.binding,
            options,
            self.compaction_path.clone(),
            true,
        ))
    }
}

async fn prepare(
    mut launch: PiLaunchOptions,
    compaction_path: Option<std::path::PathBuf>,
) -> Result<(PiSessionRuntime, AuthManager), String> {
    let assets = tokio::task::spawn_blocking(AuthAssets::materialize)
        .await
        .map_err(|error| format!("Pi companion preparation failed: {error}"))?
        .map_err(|error| format!("Pi companion preparation failed: {error}"))?;
    if !launch.delegated_child {
        launch
            .extension_paths
            .push(assets.companion().to_path_buf());
    }
    let runtime = PiSessionRuntime::spawn(&launch, compaction_path)
        .await
        .map_err(|error| error.to_string())?;
    Ok((runtime, AuthManager::new(assets)))
}

async fn initialize_seed(
    runtime: &mut PiSessionRuntime,
    auth: &mut AuthManager,
    seed: SideSessionSeed,
) -> Result<(), String> {
    let mut commands = Vec::new();
    if seed.session_id.is_none() {
        commands.push((
            "side-init-new",
            RpcCommand::NewChildSession {
                id: "side-init-new".into(),
                parent_session: seed.parent_session_id,
            },
        ));
    }
    if let Some(model) = seed.model {
        commands.push((
            "side-init-model",
            RpcCommand::SetModel {
                id: Some("side-init-model".into()),
                provider: model.provider,
                model_id: model.model,
            },
        ));
        if let Some(level) = model.reasoning_effort {
            commands.push((
                "side-init-effort",
                RpcCommand::SetThinkingLevel {
                    id: Some("side-init-effort".into()),
                    level,
                },
            ));
        }
    }
    for (id, command) in commands {
        runtime
            .process
            .sender()
            .send(command)
            .await
            .map_err(|_| "Pi stdin closed during side initialization")?;
        loop {
            let record = match runtime.process.recv().await {
                Some(PiProcessEvent::Record(record)) => record,
                _ => return Err("Pi exited during side initialization".into()),
            };
            if record.kind == "response" && record.string("id") == Some(id) {
                let response =
                    super::protocol::response(&record).map_err(|error| error.to_string())?;
                if !response.success
                    || response
                        .data
                        .as_ref()
                        .and_then(|data| data.get("cancelled"))
                        .and_then(serde_json::Value::as_bool)
                        == Some(true)
                {
                    return Err(response
                        .error
                        .unwrap_or_else(|| "Side initialization was cancelled".into()));
                }
                break;
            }
            if let Some(Ok(AuthControl::Context { context })) = control_from_record(&record) {
                auth.configure(context).await?;
            }
        }
    }
    Ok(())
}

struct WorkerIo<'a> {
    id: SessionId,
    events: &'a mpsc::Sender<SessionEnvelope<SessionWorkerEvent>>,
    runtime_events: RuntimeEventSender,
    observe: Box<EventObserver>,
    reported_history_error: Option<String>,
    pending: VecDeque<AgentEvent>,
}

impl WorkerIo<'_> {
    async fn publish(&mut self, payload: SessionWorkerEvent) -> Result<(), String> {
        self.events
            .send(SessionEnvelope {
                session: self.id,
                payload,
            })
            .await
            .map_err(|_| "Pi frontend event channel closed".into())
    }

    async fn output(
        &mut self,
        output: AdapterOutput,
        rpc: &mpsc::Sender<RpcCommand>,
    ) -> Result<(), String> {
        for command in output.commands {
            rpc.send(command)
                .await
                .map_err(|_| "Pi RPC stdin channel closed".to_owned())?;
        }
        for mut event in output.events {
            let attached = matches!(&event, AgentEvent::Session(SessionEvent::Attached(_)));
            let error = (self.observe)(&mut event);
            self.pending.push_back(event);
            if attached {
                self.reported_history_error = None;
            }
            if let Some(error) =
                error.filter(|error| self.reported_history_error.as_ref() != Some(error))
            {
                self.reported_history_error = Some(error.clone());
                self.pending
                    .push_back(error_event("history-recording", error));
            }
        }
        Ok(())
    }
}

fn error_event(code: &str, message: String) -> AgentEvent {
    AgentEvent::Interaction(InteractionEvent::Error {
        code: code.into(),
        message,
    })
}

pub async fn route_auth_action(
    action: AuthAction,
    rpc: &mpsc::Sender<RpcCommand>,
    pending: &mut VecDeque<AgentEvent>,
) -> Result<(), String> {
    match action {
        AuthAction::Event(event) => pending.push_back(event),
        AuthAction::RefreshRuntime { flow_id, provider } => {
            let payload = serde_json::to_string(
                &serde_json::json!({ "flowId": &flow_id, "provider": &provider }),
            )
            .map_err(|error| format!("cannot encode Pi authentication refresh: {error}"))?;
            rpc.send(RpcCommand::Prompt {
                id: Some(format!("auth-refresh-{flow_id}")),
                message: format!("/{AUTH_REFRESH_COMMAND} {payload}"),
                streaming_behavior: None,
            })
            .await
            .map_err(|_| "Pi RPC stdin channel closed".to_owned())?;
        }
        AuthAction::Ignore | AuthAction::Deadline => {}
        AuthAction::Fatal(message) => pending.push_back(error_event("pi-authentication", message)),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn auth_refresh_control_uses_correlated_json_arguments() {
        let (rpc, mut commands) = mpsc::channel(1);
        let mut pending = VecDeque::new();
        route_auth_action(
            AuthAction::RefreshRuntime {
                flow_id: "flow-1".into(),
                provider: "provider with spaces".into(),
            },
            &rpc,
            &mut pending,
        )
        .await
        .unwrap();
        let RpcCommand::Prompt { message, .. } = commands.recv().await.unwrap() else {
            panic!("expected refresh prompt")
        };
        let payload = message
            .strip_prefix(&format!("/{AUTH_REFRESH_COMMAND} "))
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(payload).unwrap(),
            serde_json::json!({
                "flowId": "flow-1",
                "provider": "provider with spaces",
            })
        );
        assert!(pending.is_empty());
    }
}

struct WorkerInbox {
    switch_idle: watch::Sender<bool>,
    requests: mpsc::Receiver<CommandEnvelope>,
    preparations: mpsc::Receiver<SideCreation>,
    retry_config: watch::Receiver<bool>,
    cancellation: watch::Receiver<Option<SideCreation>>,
}

async fn run(
    runtime: &mut PiSessionRuntime,
    auth: &mut AuthManager,
    io: &mut WorkerIo<'_>,
    inbox: WorkerInbox,
) -> Result<(), String> {
    let WorkerInbox {
        switch_idle,
        mut requests,
        mut preparations,
        mut retry_config,
        mut cancellation,
    } = inbox;
    let rpc = runtime.process.sender();
    io.output(
        AdapterOutput {
            commands: runtime.adapter.startup_commands(),
            events: Vec::new(),
        },
        &rpc,
    )
    .await?;
    let mut last_availability = None;
    let (mut attached, mut history, mut commands, mut models, mut initialized) =
        (false, false, false, false, false);
    let mut creation = None;
    let mut materializing = None;
    let mut materializations = tokio::task::JoinSet::new();
    let initialization_deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let retry = *retry_config.borrow_and_update();
        io.output(runtime.adapter.set_error_auto_retry(retry), &rpc)
            .await?;
        let idle = attached
            && runtime.adapter.switch_idle()
            && requests.is_empty()
            && creation.is_none()
            && materializing.is_none();
        switch_idle.send_if_modified(|previous| {
            let changed = *previous != idle;
            *previous = idle;
            changed
        });
        while let Some(event) = io.pending.pop_front() {
            attached |= matches!(&event, AgentEvent::Session(SessionEvent::Attached(_)));
            history |= matches!(&event, AgentEvent::Timeline(TimelineEvent::Snapshot { .. }));
            commands |= matches!(&event, AgentEvent::Catalog(CatalogEvent::Commands(_)));
            models |= matches!(&event, AgentEvent::Catalog(CatalogEvent::Models { .. }));
            io.runtime_events
                .send(None, RuntimeEventKind::Agent(event))
                .await
                .map_err(|error| error.to_string())?;
        }
        let availability = runtime
            .adapter
            .tip_availability(auth.available_for_session(runtime.adapter.native_session_id()));
        if last_availability.as_ref() != Some(&availability) {
            if !io.events.is_closed() {
                io.publish(SessionWorkerEvent::Availability(availability.clone()))
                    .await?;
            }
            last_availability = Some(availability);
        }
        if !initialized && attached && history && commands && models {
            initialized = true;
            switch_idle.send_replace(runtime.adapter.switch_idle() && requests.is_empty());
            let available = || Support::Available {
                constraints: Vec::new(),
            };
            io.runtime_events
                .send(
                    None,
                    RuntimeEventKind::Ready(Capabilities {
                        resume: available(),
                        steering: available(),
                        questions: available(),
                        ..Capabilities::default()
                    }),
                )
                .await
                .map_err(|error| error.to_string())?;
        }
        let deadline = [
            runtime.adapter.retry_deadline(),
            runtime.adapter.mcp_deadline(),
            runtime.side.deadline(),
            (!initialized).then_some(initialization_deadline),
        ]
        .into_iter()
        .flatten()
        .min();
        tokio::select! {
            record = runtime.process.recv() => {
                let mut record = match record {
                    Some(PiProcessEvent::Record(record)) => record,
                    Some(PiProcessEvent::Fatal(error)) => return Err(error),
                    Some(PiProcessEvent::Eof) | None => {
                        let status = runtime.process.try_exit().ok().flatten().map(|status| status.to_string()).unwrap_or_else(|| "unknown status".into());
                        let stderr = runtime.process.stderr_tail();
                        return Err(if stderr.trim().is_empty() { format!("Pi RPC exited ({status})") } else { format!("Pi RPC exited ({status}): {}", stderr.trim()) });
                    }
                };
                if runtime.adapter.shared_extension_ui && super::side::is_chooser(&record) {
                    return Err("Pi side-session chooser is unsupported on this binding".into());
                }
                if let Some(cancel) = runtime.side.route_chooser(&mut record) {
                    rpc.send(cancel).await.map_err(|_| "Pi RPC stdin channel closed".to_owned())?;
                    continue;
                }
                if !matches!(record.string("command"), Some("get_session_stats")) {
                    switch_idle.send_replace(false);
                }
                if let Some(result) = runtime.side.record(&record, runtime.adapter.native_session_id(), Instant::now()) {
                    if let Some(creation) = creation.take() {
                        if let SidePreparationResult::Ready(mut seed) = result {
                            let directory = runtime.side.take_destination();
                            let staging_root = auth.companion_directory().to_owned();
                            materializing = Some(creation);
                            materializations.spawn(async move {
                                let (result, artifact) = match tokio::time::timeout(Duration::from_secs(15), PreparedSideFile::materialize(&mut seed, directory, &staging_root)).await {
                                    Ok(Ok(artifact)) => (SidePreparationResult::Ready(seed), artifact),
                                    Ok(Err(error)) => (SidePreparationResult::Failed(error), None),
                                    Err(_) => (SidePreparationResult::Failed("Side materialization timed out".into()), None),
                                };
                                SessionWorkerEvent::SidePrepared { creation, result, artifact }
                            });
                        } else {
                            io.publish(SessionWorkerEvent::SidePrepared { creation, result, artifact: None }).await?;
                        }
                    }
                }
                if let Some(control) = control_from_record(&record) {
                    match control {
                        Ok(AuthControl::Context { context }) => {
                            let configured = tokio::time::timeout(Duration::from_secs(15), auth.configure(context)).await;
                            let error = match configured {
                                Ok(Ok(())) => None,
                                Ok(Err(error)) => Some(error),
                                Err(_) => Some("Pi authentication helper startup timed out".into()),
                            };
                            if let Some(error) = error { io.pending.push_back(error_event("pi-authentication", error)); }
                        }
                        Ok(control) => {
                            for action in auth.control(control) { route_auth_action(action, &rpc, &mut io.pending).await?; }
                            io.output(runtime.adapter.request(AgentRequest::ModelGet), &rpc).await?;
                        }
                        Err(error) => io.pending.push_back(error_event("pi-authentication", error)),
                    }
                }
                let source = runtime.adapter.native_session_id().to_owned();
                if !super::side::is_control_record(&record) {
                    io.output(runtime.adapter.record(record), &rpc).await?;
                }
                if runtime.adapter.native_session_id() != source {
                    io.output(runtime.cancel_side(), &rpc).await?;
                    if let Some(creation) = creation.take() { io.publish(SessionWorkerEvent::SidePrepared { creation, result: SidePreparationResult::Cancelled, artifact: None }).await?; }
                }
            }
            request = requests.recv(), if initialized => {
                switch_idle.send_replace(false);
                let Some(request) = request else { return Ok(()); };
                let RuntimeCommand::Agent(request_body) = request.command else {
                    io.runtime_events.send(Some(request.operation), RuntimeEventKind::Error(RuntimeError::new(RuntimeErrorKind::Unsupported, "Pi does not expose application host tools"))).await.map_err(|error| error.to_string())?;
                    continue;
                };
                let operation = request.operation;
                let request = request_body;
                if runtime.adapter.shared_extension_ui
                    && matches!(&request, AgentRequest::Input { .. })
                    && !runtime.adapter.switch_idle()
                {
                    io.runtime_events.send(Some(operation), RuntimeEventKind::Error(RuntimeError::new(RuntimeErrorKind::Rejected, "Pi is not verifiably idle"))).await.map_err(|error| error.to_string())?;
                    continue;
                }
                if matches!(&request, AgentRequest::AuthGet { .. } | AgentRequest::AuthStart { .. } | AgentRequest::AuthReply { .. } | AgentRequest::AuthOpenUrl { .. } | AgentRequest::AuthCancel) {
                    let blocked = matches!(&request, AgentRequest::AuthStart { .. })
                        && !runtime.adapter.can_change_credentials();
                    if blocked {
                        io.pending.push_back(AgentEvent::Interaction(InteractionEvent::AuthStarted { flow_id: "blocked".into() }));
                        io.pending.push_back(AgentEvent::Interaction(InteractionEvent::AuthFinished { flow_id: "blocked".into(), outcome: AuthOutcomeKind::Failed, message: "Wait for the current Pi turn to finish before changing credentials".into() }));
                    } else {
                        for action in auth.request(request) { route_auth_action(action, &rpc, &mut io.pending).await?; }
                    }
                } else { io.output(runtime.adapter.request(request), &rpc).await?; }
            }
            completed = materializations.join_next(), if !materializations.is_empty() => {
                if let Some(creation) = materializing.take() {
                    let event = match completed {
                        Some(Ok(event)) => event,
                        _ => SessionWorkerEvent::SidePrepared { creation, result: SidePreparationResult::Failed("Side materialization stopped".into()), artifact: None },
                    };
                    io.publish(event).await?;
                }
            }
            requested = preparations.recv(), if initialized && !preparations.is_closed() && materializations.is_empty() => {
                let Some(requested) = requested else { continue; };
                if *cancellation.borrow() == Some(requested) { continue; }
                match runtime.prepare_side(requested.kind(), Instant::now()) {
                    Ok(command) => {
                        creation = Some(requested);
                        rpc.send(command).await.map_err(|_| "Pi RPC stdin channel closed".to_owned())?;
                    }
                    Err(message) => io.publish(SessionWorkerEvent::SidePrepared { creation: requested, result: SidePreparationResult::Failed(message), artifact: None }).await?,
                }
            }
            action = auth.recv() => {
                if let Some(action) = action {
                    route_auth_action(action, &rpc, &mut io.pending).await?;
                    for action in auth.expire_deadlines() { route_auth_action(action, &rpc, &mut io.pending).await?; }
                }
            }
            changed = cancellation.changed(), if cancellation.has_changed().is_ok() => {
                if changed.is_err() { continue; }
                let cancelled = *cancellation.borrow_and_update();
                if creation.is_some() && cancelled == creation {
                    io.output(runtime.cancel_side(), &rpc).await?;
                    if let Some(creation) = creation.take() { io.publish(SessionWorkerEvent::SidePrepared { creation, result: SidePreparationResult::Cancelled, artifact: None }).await?; }
                }
            }
            _ = retry_config.changed(), if retry_config.has_changed().is_ok() => {}
            _ = e_runtime::wait_for_deadline(deadline) => {
                if !initialized && Instant::now() >= initialization_deadline {
                    return Err("Pi session initialization timed out before state, history, commands and models were ready".into());
                }
                io.output(runtime.adapter.tick_retry(Instant::now()), &rpc).await?;
                io.output(runtime.adapter.tick_mcp(Instant::now()), &rpc).await?;
                if runtime.side.deadline().is_some_and(|deadline| deadline <= Instant::now()) {
                    io.output(runtime.cancel_side(), &rpc).await?;
                    if let Some(creation) = creation.take() { io.publish(SessionWorkerEvent::SidePrepared { creation, result: SidePreparationResult::Failed("Side preparation timed out".into()), artifact: None }).await?; }
                }
            }
        }
    }
}
