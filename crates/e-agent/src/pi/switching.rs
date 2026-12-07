use super::*;
use crate::transcript::LiveTranscript;
use e_agent::storage::{BindingId, NativeSession, Watermark};
use e_runtime::{agent::AttachedSession, Binding, NativeContinuation};
use std::path::{Path, PathBuf};

pub(super) struct LaunchPlan {
    pub binding: Binding,
    pub backend: BackendId,
    pub route: Option<e_runtime::agent::ModelSelection>,
    pub compatibility: String,
    pub watermark: Watermark,
    pub reuse: Option<(BindingId, NativeContinuation)>,
    pub pi_dir: Option<PathBuf>,
}

pub(super) struct Candidate {
    pub source_epoch: u64,
    pub plan: LaunchPlan,
    pub worker: Worker,
    pub bridge: Option<delegation::Bridge>,
    pub aliases: Option<config::ModelAliasSnapshot>,
    pub history: Arc<std::sync::Mutex<HistoryRecorder>>,
    pub events: Vec<AgentEvent>,
    pub continuation: Option<NativeContinuation>,
    pub availability: Option<e_pi::Availability>,
    pub capabilities: Option<e_runtime::Capabilities>,
    pub deadline: Instant,
}

impl LaunchOptions {
    pub(super) fn native_launch(
        &self,
        backend: BackendId,
        cwd: &Path,
    ) -> crate::backends::NativeLaunch {
        let mut launch = self
            .native
            .clone()
            .filter(|launch| launch.backend == backend)
            .unwrap_or_else(|| crate::backends::NativeLaunch::defaults(backend, cwd.to_path_buf()));
        launch.cwd = cwd.to_path_buf();
        if backend == BackendId::Pi {
            launch = launch.with_executable(self.pi.locate_executable());
        }
        launch
    }
}

pub(super) fn matches_route(
    expected: &e_runtime::agent::ModelSelection,
    actual: &e_runtime::agent::ModelSelection,
) -> bool {
    expected.provider == actual.provider
        && expected.model == actual.model
        && (expected.reasoning_effort.is_none()
            || expected.reasoning_effort == actual.reasoning_effort)
}

impl LaunchPlan {
    pub async fn reserve(
        slot: &mut Conversation,
        options: &LaunchOptions,
        backend: BackendId,
        seeded: bool,
    ) -> anyhow::Result<Self> {
        use sha2::{Digest, Sha256};
        slot.local().ensure_workspace().await?;
        slot.local().ensure_no_unsettled_input("Unsettled native delivery. Inspect `e history pending <e-id>` after closing; do not replay uncertain input").await?;
        let lease = slot.local().lease();
        let watermark = lease.watermark().await?;
        anyhow::ensure!(
            backend != BackendId::Dsh || watermark == Watermark::default(),
            "DSH does not support an application history handoff; open a separate conversation"
        );
        let cwd = slot.local().cwd.canonicalize()?;
        let executable = options.native_launch(backend, &cwd);
        let profile = match backend {
            BackendId::Pi => serde_json::json!([
                options
                    .pi
                    .locate_executable()
                    .and_then(|path| path.canonicalize().ok()),
                format!("{:?}", options.pi.trust),
                std::env::var("PI_CODING_AGENT_DIR").ok()
            ]),
            BackendId::Codex => serde_json::json!([
                executable
                    .locate_executable()
                    .and_then(|path| path.canonicalize().ok()),
                "native-default; approval-review",
                std::env::var("CODEX_HOME").ok()
            ]),
            _ => serde_json::json!([executable.locate_executable(), "native-default"]),
        };
        let digest: [u8; 32] =
            Sha256::digest(serde_json::to_vec(&(backend.name(), &cwd, profile))?).into();
        let compatibility = format!("{}-v2:{digest:02x?}", backend.name());
        let pi_dir = if backend == BackendId::Pi {
            Some(lease.pi_session_dir().await?)
        } else {
            None
        };
        let mut reuse = None;
        if !seeded && matches!(backend, BackendId::Pi | BackendId::Codex) {
            if let Some(entry) = lease.bindings().await?.into_iter().find(|entry| {
                entry.agent_instance == backend.name()
                    && entry.compatibility == compatibility
                    && entry.native.is_some()
            }) {
                let native = entry.native.expect("filtered continuation");
                if backend == BackendId::Pi
                    && verified_pi(pi_dir.as_deref(), &cwd, &native.resume_ref)
                        .is_none_or(|session| session.id != native.source_id)
                {
                    slot.error("Saved Pi session is missing or incompatible; using a fresh binding with application history.");
                } else {
                    reuse = Some((
                        entry.id,
                        NativeContinuation {
                            backend,
                            resume_ref: native.resume_ref,
                            source_id: native.source_id,
                        },
                    ));
                }
            }
        }
        let epoch = slot.allocate_epoch()?;
        Ok(Self {
            binding: Binding {
                instance: slot.id.0,
                epoch,
            },
            backend,
            route: None,
            compatibility,
            watermark,
            reuse,
            pi_dir,
        })
    }

    pub fn pi_native(&self, cwd: &Path, session: &str) -> Option<NativeSession> {
        let native = verified_pi(self.pi_dir.as_deref(), cwd, session)?;
        Some(NativeSession {
            resume_ref: session.into(),
            source_id: native.id,
        })
    }

    pub fn confirm(
        &self,
        attached: &AttachedSession,
        continuation: Option<&NativeContinuation>,
        cwd: &Path,
    ) -> anyhow::Result<()> {
        if let Some((_, expected)) = &self.reuse {
            let matched = match self.backend {
                BackendId::Pi => self.pi_native(cwd, &attached.id).is_some_and(|actual| {
                    actual.source_id == expected.source_id
                        && actual.resume_ref == expected.resume_ref
                }),
                _ => continuation.is_some_and(|actual| {
                    actual.backend == expected.backend
                        && actual.resume_ref == expected.resume_ref
                        && actual.source_id == expected.source_id
                        && actual.source_id == attached.id
                }),
            };
            anyhow::ensure!(
                matched,
                "Native continuation did not match the saved binding; no prompt was sent"
            );
        }
        Ok(())
    }
}

pub(super) fn verified_pi(
    dir: Option<&Path>,
    cwd: &Path,
    session: &str,
) -> Option<e_pi::session_index::SavedSession> {
    let path = Path::new(session);
    let root = dir?.canonicalize().ok()?;
    let actual = path.canonicalize().ok()?;
    if !path.is_absolute()
        || actual.parent() != Some(root.as_path())
        || !actual.is_file()
        || std::fs::symlink_metadata(path)
            .ok()?
            .file_type()
            .is_symlink()
    {
        return None;
    }
    let native = e_pi::session_index::read_saved_session(&actual).ok()?;
    (native.cwd.canonicalize().ok()? == cwd.canonicalize().ok()?).then_some(native)
}

pub(super) fn scope_timeline(epoch: u64, turn_in_binding: u32, event: &mut AgentEvent) {
    use e_runtime::agent::{timeline::SurfaceOperation, TimelineEvent, TimelineFact};
    let AgentEvent::Timeline(TimelineEvent::Append(record)) = event else {
        return;
    };
    let number = |id: u64| (id <= u64::from(u32::MAX)).then_some(epoch << 32 | id);
    let key = |id: &mut String| *id = format!("{epoch}/{id}");
    record.sequence = record.sequence.and_then(number);
    record.source_sequences = record
        .source_sequences
        .iter()
        .filter_map(|&id| number(id))
        .collect();
    if let Some(SurfaceOperation::Replace { start, end }) = record.surface {
        record.surface = number(start)
            .zip(number(end))
            .map(|(start, end)| SurfaceOperation::Replace { start, end });
    }
    match &mut record.fact {
        TimelineFact::AssistantChunk { turn, .. }
        | TimelineFact::AssistantMessage { turn, .. }
        | TimelineFact::StepStart { turn, .. }
        | TimelineFact::StepEnd { turn, .. } => {
            *turn = number(turn.unwrap_or(u64::from(turn_in_binding)));
        }
        TimelineFact::ToolCall(activity) => key(&mut activity.id),
        TimelineFact::ToolResult { activity_id, .. }
        | TimelineFact::ToolPreparation {
            id: activity_id, ..
        } => key(activity_id),
        TimelineFact::RetryScheduled {
            id,
            covered_turn_end,
            ..
        }
        | TimelineFact::RetryProgress {
            id,
            covered_turn_end,
            ..
        }
        | TimelineFact::RetryFinished {
            id,
            covered_turn_end,
            ..
        } => {
            key(id);
            *covered_turn_end = covered_turn_end.and_then(number);
        }
        TimelineFact::RetryStarted { id, .. } | TimelineFact::RetryPaused { id, .. } => key(id),
        _ => {}
    }
}

impl Conversation {
    pub(super) fn allocate_epoch(&mut self) -> anyhow::Result<u64> {
        self.next_epoch = self
            .next_epoch
            .checked_add(1)
            .filter(|epoch| *epoch < (1 << 31))
            .context("Backend epochs exhausted")?;
        Ok(self.next_epoch)
    }

    pub(super) async fn reattach_pi_branch(
        &mut self,
        attached: &AttachedSession,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.frontend == e_tui::FrontendKind::Pi && self.command_port.pi_branch_pending(),
            "Unexpected native session replacement; reopen the e conversation to recover"
        );
        self.local().confirm_attachment(attached)?;
        let epoch = self.allocate_epoch()?;
        let plan = self
            .active_plan
            .as_ref()
            .context("Missing launch reservation")?;
        let (log, _) = LiveTranscript::attach(
            self.local().lease().clone(),
            self.frontend,
            attached,
            None,
            plan.compatibility.clone(),
            None,
            None,
        )
        .await?;
        if let Some(native) = plan.pi_native(&self.local().cwd, &attached.id) {
            log.save_native(native).await?;
        }
        *self.command_port.transcript() = Some(log);
        self.projection_epoch = epoch;
        self.projection_run = 0;
        Ok(())
    }

    pub(super) fn observe_native_children(&mut self, event: &AgentEvent) {
        use e_runtime::agent::{TimelineEvent, TimelineFact, TimelineRecord, ToolCapability};
        fn collaborative(record: &TimelineRecord) -> bool {
            matches!(&record.fact, TimelineFact::ToolCall(tool) if matches!(&tool.capability,
                ToolCapability::Custom { namespace, name } if namespace == "codex" && name == "collaboration"))
        }
        match event {
            AgentEvent::Timeline(TimelineEvent::Append(record)) => {
                self.native_children_unverified |= collaborative(record)
            }
            AgentEvent::Timeline(TimelineEvent::Snapshot { records, .. }) => {
                self.native_children_unverified |= records.iter().any(collaborative)
            }
            _ => {}
        }
    }

    pub(super) async fn prepare_context(
        &self,
        plan: &LaunchPlan,
    ) -> anyhow::Result<Option<crate::transcript::ContextReference>> {
        let lease = self.local().lease();
        let after = match &plan.reuse {
            Some((id, _)) => lease.covered(id.clone()).await?,
            None => Watermark::default(),
        };
        Ok(
            e_agent::history::publish_handoff(lease, after, plan.watermark)
                .await?
                .map(|export| crate::transcript::ContextReference {
                    watermark: plan.watermark,
                    export,
                    prepared: None,
                }),
        )
    }

    pub(super) async fn commit_binding(
        &self,
        plan: &LaunchPlan,
        attached: &AttachedSession,
        continuation: Option<NativeContinuation>,
        context: Option<crate::transcript::ContextReference>,
    ) -> anyhow::Result<(LiveTranscript, Option<String>)> {
        let lease = self.local().lease();
        anyhow::ensure!(
            lease.watermark().await? == plan.watermark && lease.unsettled(None).await?.is_empty(),
            "Source history or delivery changed while preparing the agent; retry when idle"
        );
        LiveTranscript::attach(
            lease.clone(),
            plan.backend.into(),
            attached,
            continuation,
            plan.compatibility.clone(),
            plan.reuse.as_ref().map(|(id, _)| id.clone()),
            context,
        )
        .await
    }

    pub(super) async fn task_switch_barrier(&self) -> anyhow::Result<()> {
        if let Some(lease) = &self.local().lease {
            anyhow::ensure!(
                !lease.has_unsettled_tasks().await?,
                "Unsettled application tasks or results block switching; inspect /tasks"
            );
        }
        Ok(())
    }

    pub(super) async fn switch_barrier(&mut self, side_preparing: bool) -> anyhow::Result<()> {
        self.task_switch_barrier().await?;
        self.idle_source_barrier(side_preparing)
    }

    pub(super) fn idle_source_barrier(&mut self, side_preparing: bool) -> anyhow::Result<()> {
        anyhow::ensure!(!self.native_children_unverified, "Cannot verify that native collaboration is settled. Keep this binding or use a separate /new conversation");
        anyhow::ensure!(
            !self.command_port.pi_branch_pending(),
            "Wait for the native Pi branch to settle before switching"
        );
        if let Some(Worker::Pi(worker)) = &self.worker {
            anyhow::ensure!(
                worker.switch_idle(),
                "Wait for current work in the native Pi worker to settle before switching"
            );
        }
        self.idle_binding(side_preparing)
    }

    pub(super) fn idle_binding(&mut self, side_preparing: bool) -> anyhow::Result<()> {
        let state = self.state.lock().unwrap();
        anyhow::ensure!(self.ready && !self.failed && !side_preparing
            && state.session.status == e_tui::SessionStatus::Idle && !state.session.working
            && !state.is_compacting() && !state.has_active_command() && !state.session.interrupt_pending
            && state.session.macro_execution.is_none() && state.pending_submissions.is_empty()
            && state.interaction.queue.is_empty() && state.interaction.approval.is_none()
            && state.interaction.question.is_none() && state.shell.active.is_none()
            && self.first_admission.is_none()
            && !state.session.delegation.as_ref().is_some_and(|delegation| delegation.entries.iter().any(|task| task.status == e_runtime::agent::DelegatedStatus::Running)),
            "Wait for current work, queues, approvals, shell and child tasks to settle before switching");
        anyhow::ensure!(self.command_port.transcript().as_ref().is_some_and(|log| log.switch_ready()), "Native delivery is unsettled; close and inspect `e history pending <e-id>` if acceptance is uncertain");
        Ok(())
    }

    pub(super) async fn worktree_command(
        &mut self,
        selector: &str,
        side_preparing: bool,
        cleanup: &mut tokio::task::JoinSet<WorkerCleanup>,
    ) -> anyhow::Result<String> {
        use crate::worktrees;
        let local = self.local();
        let checkout = local
            .checkout
            .as_ref()
            .context("This conversation has no saved Git project")?;
        if selector.is_empty() {
            return worktrees::describe(&checkout.project, &checkout.root, &local.cwd).await;
        }
        let selector = selector
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .unwrap_or(selector);
        let target = worktrees::resolve(&checkout.project, selector).await?;
        if worktrees::same_path(&target, &local.cwd) {
            self.state.lock().unwrap().workspace_unavailable = false;
            return Ok(format!("Already in {}", target.display()));
        }
        let (backend, route) = {
            let state = self.state.lock().unwrap();
            anyhow::ensure!(
                !side_preparing
                    && !state.starting_backend
                    && !state.awaiting_first_admission
                    && state.first_send.is_none()
                    && !state.session.working
                    && state.shell.active.is_none()
                    && !state.has_active_command()
                    && !state.is_compacting()
                    && !state.session.interrupt_pending
                    && state.pending_submissions.is_empty()
                    && state.interaction.queue.is_empty()
                    && state.session.macro_execution.is_none()
                    && state.interaction.approval.is_none()
                    && state.interaction.question.is_none()
                    && self.candidate.is_none(),
                "Wait for current work to settle before switching worktrees"
            );
            let backend = state.pending_backend.unwrap_or_else(|| {
                BackendId::from_name(self.frontend.label()).expect("registered frontend")
            });
            let route = if state.pending_backend.is_some() {
                local.pending_route.clone()
            } else {
                state.catalogs.current_model.clone()
            };
            (backend, route)
        };
        anyhow::ensure!(
            self.first_admission.is_none()
                && self.first_send.is_none()
                && self.first_files.is_none(),
            "Wait for the initial submission to settle before switching worktrees"
        );
        if self.worker.is_some() && !self.failed {
            anyhow::ensure!(backend != BackendId::Dsh,
                "An attached DSH session cannot move its remote workspace; open a separate e conversation");
            self.idle_source_barrier(side_preparing)?;
        }
        self.task_switch_barrier().await?;
        self.local().ensure_no_unsettled_input(
            "Unsettled native delivery blocks switching worktrees; inspect `e history pending <e-id>` after closing",
        ).await?;

        let old = self.local().cwd.clone();
        self.local_mut().switch_workspace(target.clone()).await?;
        let local = self.local_mut();
        local.agent = backend;
        local.pending_route = route.clone();
        self.bridge = None;
        self.delegation.drop_receiver();
        if let Some(worker) = self.worker.take() {
            retire(worker, cleanup);
        }
        self.command_port = crate::command_port::CommandPort::detached();
        self.ready = false;
        self.failed = false;
        self.failure = None;
        self.active_plan = None;
        self.continuation = None;
        self.availability = None;
        self.model_aliases = None;
        self.startup.clear();
        let mut state = self.state.lock().unwrap();
        state.catalogs = Default::default();
        state.pending_backend = Some(backend);
        state.set_pending_model_route(route.map(|route| e_tui::model_picker::ModelRouteIntent {
            backend,
            target: e_tui::model_picker::ModelRouteTarget::Exact(route),
        }));
        state.workspace_unavailable = false;
        state.stop_retry_activities();
        state.session.session_id = None;
        state.session.delegation = None;
        state.session.clear_app_tasks();
        state.session.cost_usd = None;
        state.side_session_failed = false;
        state.side_sessions_available = false;
        state.mcp_available = false;
        state.mcp_reload_required = false;
        let cwd = target.to_string_lossy().into_owned();
        state.interaction.input.sync_path_workspace(&cwd);
        state.session.session_cwd = Some(cwd);
        state.preview.select(None);
        state.preview.cache = Default::default();
        drop(state);
        Ok(format!(
            "Workspace: {} → {}",
            old.display(),
            target.display()
        ))
    }

    pub(super) async fn select_route(
        &mut self,
        options: &LaunchOptions,
        config: &Config,
        side_preparing: bool,
        cleanup: &mut tokio::task::JoinSet<WorkerCleanup>,
    ) -> anyhow::Result<()> {
        use e_tui::model_picker::ModelRouteTarget;
        let (intent, pending, starting, current) = {
            let mut state = self.state.lock().unwrap();
            let Some(intent) = state.take_model_route_intent() else {
                return Ok(());
            };
            (
                intent,
                state.pending_backend.is_some(),
                state.starting_backend,
                state.catalogs.current_model.clone(),
            )
        };
        let target = intent.backend;
        let route = match &intent.target {
            ModelRouteTarget::Exact(route) => Some(route.clone()),
            ModelRouteTarget::BackendDefault => None,
        };
        anyhow::ensure!(
            !starting && self.candidate.is_none(),
            "An agent is already preparing; wait or press Esc to cancel the switch"
        );
        let same_backend = target.name() == self.frontend.label();
        if !pending
            && same_backend
            && route
                .as_ref()
                .is_none_or(|r| current.as_ref().is_some_and(|c| matches_route(r, c)))
        {
            return Ok(());
        }
        if pending {
            self.task_switch_barrier().await?;
            self.local().ensure_no_unsettled_input(
                "Unsettled native delivery. Inspect `e history pending <e-id>` after closing; do not replay uncertain input",
            ).await?;
            if self.failed {
                anyhow::ensure!(
                    !self.ready
                        && self.first_admission.is_none()
                        && self.command_port.transcript().is_none(),
                    "Close and reopen this e conversation to recover the binding"
                );
                if let Some(worker) = self.worker.take() {
                    retire(worker, cleanup);
                }
                self.active_plan = None;
                self.failure = None;
                self.failed = false;
            }
            self.frontend = target.into();
            let local = self.local_mut();
            local.pending_route = route;
            local.resolve_startup_effort = false;
            let mut state = self.state.lock().unwrap();
            state.frontend = target.into();
            state.config = config.for_backend(target.name());
            state.pending_backend = Some(target);
            state.set_pending_model_route(Some(intent));
            self.ports.set_frontend(self.frontend, &mut state)?;
            return Ok(());
        }
        if same_backend && target != BackendId::Codex {
            self.switch_barrier(side_preparing).await?;
            if let Some(route) = route {
                self.command_port
                    .send_agent_request(AgentRequest::ModelSet {
                        provider: route.provider,
                        model: route.model,
                        reasoning_effort: route.reasoning_effort,
                    })
                    .await
                    .map_err(|e| anyhow::anyhow!(e))?;
            }
            return Ok(());
        }
        anyhow::ensure!(
            target != BackendId::Dsh,
            "DSH cannot be an attached switch target; open a new conversation"
        );
        anyhow::ensure!(
            matches!(
                self.frontend,
                e_tui::FrontendKind::Pi
                    | e_tui::FrontendKind::Codex
                    | e_tui::FrontendKind::Antigravity
            ),
            "Switch-away is not qualified for this backend; use a separate /new conversation"
        );
        self.switch_barrier(side_preparing).await?;
        let mut plan = LaunchPlan::reserve(self, options, target, same_backend).await?;
        plan.route = route;
        self.candidate = Some(self.spawn(options, config, plan, None).await?);
        self.state
            .lock()
            .unwrap()
            .push_system_message(format!("Preparing {} (Esc cancels)…", target.name()));
        Ok(())
    }

    pub(super) async fn candidate_event(
        &mut self,
        epoch: u64,
        inbound: Option<Inbound>,
        side_preparing: bool,
        scheduler: &mut FrameScheduler,
        cleanup: &mut tokio::task::JoinSet<WorkerCleanup>,
    ) -> Result<bool, String> {
        if self
            .candidate
            .as_ref()
            .is_none_or(|candidate| candidate.plan.binding.epoch != epoch)
        {
            return Ok(false);
        }
        let mut candidate = self.candidate.take().expect("matched switch");
        let result = self
            .advance_candidate(&mut candidate, inbound, side_preparing)
            .await;
        match result {
            Ok(None) => {
                self.candidate = Some(candidate);
                Ok(false)
            }
            Ok(Some((log, notice))) => {
                self.bridge = None;
                self.delegation.drop_receiver();
                if let Some(worker) = self.worker.take() {
                    retire(worker, cleanup);
                }
                self.command_port = crate::command_port::CommandPort::detached();
                *self.command_port.transcript() = Some(log);
                self.install(candidate);
                self.ready = false;
                {
                    let mut state = self.state.lock().unwrap();
                    if let Some(text) = notice {
                        state.push_centered_notice(text);
                    }
                    state.frontend = self.frontend;
                    state.config = state.config.for_backend(self.frontend.label());
                    state.pending_backend =
                        Some(self.active_plan.as_ref().expect("installed plan").backend);
                    state.catalogs = Default::default();
                    state.stop_retry_activities();
                    state.session.session_id = None;
                    state.session.cost_usd = None;
                    state.session.delegation = None;
                    state.session.clear_app_tasks();
                    let history = Arc::clone(&self.ports.history);
                    self.ports
                        .set_frontend(self.frontend, &mut state)
                        .map_err(|error| error.to_string())?;
                    if self.frontend == e_tui::FrontendKind::Pi {
                        self.ports.history = history;
                    }
                }
                Box::pin(self.finish_startup(scheduler)).await
            }
            Err(error) => {
                let continuation = if candidate.plan.reuse.is_some() {
                    "Saved native continuation was not installed. "
                } else {
                    ""
                };
                self.error(format!(
                    "Switch cancelled; source and draft retained: {continuation}{error}"
                ));
                retire(candidate.worker, cleanup);
                Ok(false)
            }
        }
    }

    async fn advance_candidate(
        &mut self,
        candidate: &mut Candidate,
        inbound: Option<Inbound>,
        side_preparing: bool,
    ) -> anyhow::Result<Option<(LiveTranscript, Option<String>)>> {
        use e_runtime::RuntimeEventKind;
        match inbound {
            Some(Inbound::Worker(Some(envelope))) if envelope.session == self.id => {
                match envelope.payload {
                    SessionWorkerEvent::Ready => {}
                    SessionWorkerEvent::Agent(event) => {
                        candidate.buffer(*event)?;
                        return Ok(None);
                    }
                    SessionWorkerEvent::Availability(value) => {
                        candidate.availability = Some(value);
                        return Ok(None);
                    }
                    SessionWorkerEvent::Fatal(error) => anyhow::bail!("{error}"),
                    _ => anyhow::bail!("Unexpected callback from an uncommitted Pi candidate"),
                }
            }
            Some(Inbound::Native(Some(event))) if event.binding == candidate.plan.binding => {
                match event.kind {
                    RuntimeEventKind::Ready(capabilities) => {
                        candidate.capabilities = Some(capabilities)
                    }
                    RuntimeEventKind::Continuation(continuation) => {
                        anyhow::ensure!(
                            candidate.continuation.replace(continuation).is_none(),
                            "Ambiguous candidate continuation"
                        );
                        return Ok(None);
                    }
                    RuntimeEventKind::Agent(event) => {
                        candidate.buffer(event)?;
                        return Ok(None);
                    }
                    RuntimeEventKind::Error(error) => anyhow::bail!("{error}"),
                    _ => anyhow::bail!("Unexpected event before candidate readiness"),
                }
            }
            None => anyhow::bail!("Agent startup timed out"),
            _ => anyhow::bail!("Candidate worker closed or sent stale readiness"),
        }
        let attached = self
            .validate_startup(
                &candidate.plan,
                &candidate.events,
                candidate.continuation.as_ref(),
                true,
            )
            .map_err(anyhow::Error::msg)?;
        let context = self.prepare_context(&candidate.plan).await?;
        self.switch_barrier(side_preparing).await?;
        anyhow::ensure!(
            self.active_plan
                .as_ref()
                .is_some_and(|plan| plan.binding.epoch == candidate.source_epoch),
            "Source epoch changed before commit"
        );
        let committed = self
            .commit_binding(
                &candidate.plan,
                attached,
                candidate.continuation.clone(),
                context,
            )
            .await?;
        Ok(Some(committed))
    }
}

impl Candidate {
    fn buffer(&mut self, event: AgentEvent) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.events.len() < 64,
            "Too many events before candidate readiness"
        );
        self.events.push(event);
        Ok(())
    }
}

pub(super) fn retire(mut worker: Worker, cleanup: &mut tokio::task::JoinSet<WorkerCleanup>) {
    worker.request_shutdown();
    cleanup.spawn(async move { worker.shutdown().await });
}
