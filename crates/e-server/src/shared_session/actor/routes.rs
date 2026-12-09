use super::*;
use e_runtime::agent::{TimelineFact, ToolCapability};

pub(super) struct Switching {
    pub(super) request: (u64, u64),
    pub(super) deadline: Instant,
    generation: u64,
    source: Binding,
    route: Route,
    worker: RuntimeHandle,
    plan: activation::Plan,
    attached: Option<AttachedSession>,
    catalog: Option<CatalogEvent>,
    continuation: Option<NativeContinuation>,
    snapshot: bool,
}

pub(super) async fn receive(candidate: &mut Option<Switching>) -> Option<RuntimeEvent> {
    match candidate {
        Some(candidate) => candidate.worker.recv().await,
        None => std::future::pending().await,
    }
}

pub(super) fn observed_collaboration(event: &RuntimeEventKind) -> bool {
    let collaboration = |record: &e_runtime::agent::TimelineRecord| {
        matches!(&record.fact, TimelineFact::ToolCall(tool) if matches!(&tool.capability,
            ToolCapability::Custom { namespace, name } if namespace == "codex" && name == "collaboration"))
    };
    match event {
        RuntimeEventKind::Agent(AgentEvent::Timeline(TimelineEvent::Snapshot {
            records, ..
        })) => records.iter().any(collaboration),
        RuntimeEventKind::Agent(AgentEvent::Timeline(TimelineEvent::Append(record))) => {
            collaboration(record)
        }
        _ => false,
    }
}

impl Actor {
    pub(super) fn switch_idle(&self) -> anyhow::Result<()> {
        ensure!(
            self.backend != BackendId::Dsh,
            "Attached DSH does not participate in route switching"
        );
        self.settled_binding().map_err(anyhow::Error::msg)
    }

    pub(super) fn settled_binding(&self) -> Result<(), &'static str> {
        if !self.verified_idle() || !self.queue.is_empty() {
            return Err("Wait for native input, decisions and the prompt queue to settle");
        }
        if self.native_children_unverified {
            return Err("Cannot verify that native collaboration is settled");
        }
        if !self.tasks.decisions.is_empty() {
            return Err("The source binding still owns a pending child decision");
        }
        if self.tasks.delivery.is_some() || self.tasks.coordinator.awaiting_receipt() {
            return Err("Wait for the in-flight child result receipt");
        }
        Ok(())
    }

    pub(super) async fn begin_switch(
        &mut self,
        route: Route,
        client: u64,
        id: u64,
    ) -> anyhow::Result<()> {
        let source = self.binding().context("No committed source binding")?;
        if route.backend == self.backend
            && route.model.as_ref().is_some_and(|expected| {
                self.model.as_ref().is_some_and(|actual| {
                    actual.provider == expected.provider
                        && actual.model == expected.model
                        && expected
                            .reasoning_effort
                            .as_ref()
                            .is_none_or(|effort| actual.reasoning_effort.as_ref() == Some(effort))
                })
            })
        {
            return Ok(());
        }
        self.switch_idle()?;
        ensure!(
            worktrees::available(&self.cwd, self.checkout.as_ref()).await?,
            "Saved workspace is unavailable or changed"
        );
        let binding = self.allocate_binding()?;
        let lease = self.lease.as_ref().context("Missing source lease")?;
        ensure!(
            lease.unsettled(None).await?.is_empty(),
            "Unsettled input; inspect history pending and do not replay uncertain work"
        );
        let (plan, worker) = activation::Plan::open(
            route.backend,
            lease,
            &self.cwd,
            self.executable_for(route.backend),
            route.model.clone(),
            binding,
            self.previous_workspace.is_some(),
            None,
            None,
            true,
        )
        .await?;
        self.switching = Some(Switching {
            request: (client, id),
            deadline: Instant::now() + STARTUP_TIMEOUT,
            generation: self.generation,
            source,
            route,
            worker,
            plan,
            attached: None,
            catalog: None,
            continuation: None,
            snapshot: false,
        });
        Ok(())
    }

    pub(super) fn owns_switch(&self, candidate: &Switching) -> bool {
        let client = candidate.request.0;
        self.generation == candidate.generation
            && self.controller == Some(client)
            && self
                .peers
                .get(&client)
                .is_some_and(|peer| !peer.out.is_closed())
            && self.binding() == Some(candidate.source)
    }

    pub(super) fn cancel_switch(&mut self, reason: &str) {
        if let Some(candidate) = self.switching.take() {
            let (client, id) = candidate.request;
            self.reply(client, id, Some(reason.to_owned()));
        }
    }

    pub(super) async fn candidate_event(&mut self, event: Option<RuntimeEvent>) {
        let result = self.advance_candidate(event).await;
        if let Err(error) = result {
            self.cancel_switch(&error.to_string());
        }
    }

    async fn advance_candidate(&mut self, event: Option<RuntimeEvent>) -> anyhow::Result<()> {
        let event = event.context("Candidate disconnected before route confirmation")?;
        let candidate = self.switching.as_mut().expect("candidate is active");
        ensure!(
            event.binding == candidate.worker.binding(),
            "Unexpected candidate binding"
        );
        ensure!(
            event.operation.is_none(),
            "Candidate emitted an unsolicited native operation"
        );
        let capabilities = match event.kind {
            RuntimeEventKind::Agent(AgentEvent::Session(SessionEvent::Attached(attached))) => {
                ensure!(
                    candidate.attached.replace(attached).is_none(),
                    "Ambiguous candidate attachment"
                );
                return Ok(());
            }
            RuntimeEventKind::Agent(AgentEvent::Timeline(TimelineEvent::Snapshot {
                records,
                truncated,
            })) => {
                ensure!(!candidate.snapshot, "Ambiguous candidate snapshot");
                candidate.plan.validate_snapshot(&records, truncated)?;
                candidate.snapshot = true;
                return Ok(());
            }
            RuntimeEventKind::Agent(AgentEvent::Catalog(catalog @ CatalogEvent::Models { .. })) => {
                candidate.catalog = Some(catalog);
                return Ok(());
            }
            RuntimeEventKind::Continuation(continuation) => {
                ensure!(
                    candidate.continuation.replace(continuation).is_none(),
                    "Ambiguous candidate continuation"
                );
                return Ok(());
            }
            RuntimeEventKind::Agent(
                AgentEvent::Catalog(CatalogEvent::Commands(_) | CatalogEvent::Skills(_))
                | AgentEvent::Session(
                    SessionEvent::Cost { .. }
                    | SessionEvent::Delegation { .. }
                    | SessionEvent::FastMode(_),
                )
                | AgentEvent::Mcp(_),
            ) if candidate.route.backend == BackendId::Pi => return Ok(()),
            RuntimeEventKind::Ready(capabilities) => capabilities,
            RuntimeEventKind::Error(error) => return Err(error.into()),
            _ => anyhow::bail!("Candidate emitted unexpected work before readiness"),
        };

        // A simultaneously ready source event must not be hidden by candidate readiness.
        match self
            .worker
            .as_mut()
            .context("Source native binding retired")?
            .try_recv()
        {
            Ok(source_event) => {
                if let Err(error) = self.native(source_event).await {
                    self.retire(&error.to_string()).await;
                }
                anyhow::bail!("Source emitted native activity while preparing the route");
            }
            Err(mpsc::error::TryRecvError::Disconnected) => {
                anyhow::bail!("Source worker disconnected")
            }
            Err(mpsc::error::TryRecvError::Empty) => {}
        }
        let candidate = self.switching.as_ref().expect("candidate is active");
        ensure!(
            self.owns_switch(candidate),
            "Source binding or controller changed while preparing the route"
        );
        self.switch_idle()?;
        ensure!(
            candidate.snapshot || !candidate.plan.requires_snapshot(),
            "Candidate readiness omitted its startup snapshot"
        );
        let (client, id) = candidate.request;
        let candidate = self.switching.take().expect("candidate is active");
        let result = async {
            let attached = candidate
                .attached
                .context("Candidate readiness omitted attachment")?;
            let catalog = candidate.catalog;
            let model = match &catalog {
                Some(CatalogEvent::Models { current, .. }) => current.clone(),
                _ => None,
            };
            let pi_idle = candidate.plan.pi_idle();
            let persisted = serde_json::to_string(&candidate.route)?;
            let (log, notice, bridge, aliases) = candidate
                .plan
                .commit(
                    self.lease.as_ref().context("Missing source lease")?,
                    &attached,
                    model.as_ref(),
                    candidate.continuation,
                    Some(persisted),
                )
                .await?;

            let binding = candidate.worker.binding();
            self.worker = Some(candidate.worker);
            self.backend = candidate.route.backend;
            self.route.clone_from(&candidate.route.model);
            self.model = model;
            self.log = Some(log);
            self.pi_idle = pi_idle;
            self.pi_decision_ids.clear();
            self.native_children_unverified = false;
            self.can_review = matches!(capabilities.approvals, Support::Available { .. });
            self.tasks.replace_parent(binding, bridge, aliases);
            self.live = LiveState::default();
            self.broadcast(Update::Route(candidate.route))?;
            self.broadcast(Update::Binding(Some(binding)))?;
            self.broadcast(Update::Agent(AgentEvent::Session(SessionEvent::Attached(
                attached,
            ))))?;
            if let Some(notice) = notice {
                self.broadcast(Update::Notice(notice))?;
            }
            if let Some(catalog) = catalog {
                self.broadcast(Update::Agent(AgentEvent::Catalog(catalog)))?;
            }
            Ok::<_, anyhow::Error>(())
        }
        .await;
        self.reply(client, id, result.err().map(|error| error.to_string()));
        Ok(())
    }
}
