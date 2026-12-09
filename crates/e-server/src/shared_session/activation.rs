use std::path::{Path, PathBuf};

use e_runtime::{
    agent::{AttachedSession, ModelSelection, TimelineRecord},
    BackendId, Binding, NativeContinuation, RuntimeHandle,
};

use crate::{
    delegation::Bridge, live_transcript::LiveTranscript, model_aliases::Snapshot,
    storage::Conversation,
};

use super::{antigravity, codex, dsh, pi};

pub(super) struct New {
    pub project_approval: Option<bool>,
    pub backend: BackendId,
    pub cwd: Option<PathBuf>,
    pub executable: Option<PathBuf>,
    pub route: Option<ModelSelection>,
    pub dsh: Option<dsh::Options>,
}

pub(super) enum Plan {
    Codex(codex::Plan, Bridge),
    Pi(pi::Plan, Bridge, Snapshot),
    Antigravity(antigravity::Plan),
    Dsh(dsh::Plan),
}

impl Plan {
    #[allow(clippy::too_many_arguments)]
    pub async fn open(
        backend: BackendId,
        lease: &Conversation,
        cwd: &Path,
        executable: Option<PathBuf>,
        route: Option<ModelSelection>,
        binding: Binding,
        previous_workspace: bool,
        pi_approval: Option<bool>,
        dsh: Option<dsh::Options>,
        fresh: bool,
    ) -> anyhow::Result<(Self, RuntimeHandle)> {
        match backend {
            BackendId::Codex => {
                let bridge = Bridge::shared_codex().await?;
                let (plan, worker) = codex::Plan::open(
                    lease,
                    cwd,
                    executable,
                    route,
                    binding,
                    previous_workspace,
                    bridge.host_mcp(),
                    fresh,
                )
                .await?;
                Ok((Self::Codex(plan, bridge), worker))
            }
            BackendId::Pi => {
                let bridge = Bridge::shared_pi().await?;
                let aliases = Snapshot::new().await?;
                let (plan, worker) = pi::Plan::open(
                    lease,
                    cwd,
                    executable,
                    route,
                    binding,
                    previous_workspace,
                    bridge.pi_launch(),
                    aliases.path(),
                    pi_approval,
                    fresh,
                )
                .await?;
                Ok((Self::Pi(plan, bridge, aliases), worker))
            }
            BackendId::Antigravity => {
                let (plan, worker) = antigravity::Plan::open(
                    lease,
                    cwd,
                    executable,
                    route,
                    binding,
                    previous_workspace,
                )
                .await?;
                Ok((Self::Antigravity(plan), worker))
            }
            BackendId::Dsh => {
                let options = dsh.ok_or_else(|| {
                    anyhow::anyhow!("Saved DSH history is read-only without a live shared binding")
                })?;
                let (plan, worker) = dsh::Plan::open(lease, cwd, options, binding).await?;
                Ok((Self::Dsh(plan), worker))
            }
        }
    }

    pub fn pi_idle(&self) -> Option<tokio::sync::watch::Receiver<bool>> {
        match self {
            Self::Pi(plan, _, _) => Some(plan.idle.clone()),
            _ => None,
        }
    }

    pub fn requires_snapshot(&self) -> bool {
        !matches!(self, Self::Antigravity(_))
    }

    pub fn validate_snapshot(
        &self,
        records: &[TimelineRecord],
        truncated: bool,
    ) -> anyhow::Result<()> {
        match self {
            Self::Codex(plan, _) => plan.validate_snapshot(records, truncated),
            Self::Pi(plan, _, _) => plan.validate_snapshot(records, truncated),
            Self::Dsh(_) => dsh::Plan::validate_snapshot(records, truncated),
            Self::Antigravity(_) => {
                anyhow::bail!("Fresh ACP setup unexpectedly replayed native history")
            }
        }
    }

    pub async fn commit(
        self,
        lease: &Conversation,
        attached: &AttachedSession,
        current: Option<&ModelSelection>,
        continuation: Option<NativeContinuation>,
        shared_route: Option<String>,
    ) -> anyhow::Result<(
        LiveTranscript,
        Option<String>,
        Option<Bridge>,
        Option<Snapshot>,
    )> {
        match self {
            Self::Codex(plan, bridge) => {
                let (log, notice) = plan
                    .commit(lease, attached, current, continuation, shared_route)
                    .await?;
                Ok((log, notice, Some(bridge), None))
            }
            Self::Pi(plan, bridge, aliases) => {
                anyhow::ensure!(continuation.is_none(), "Unexpected Pi continuation event");
                let (log, notice) = plan.commit(lease, attached, current, shared_route).await?;
                Ok((log, notice, Some(bridge), Some(aliases)))
            }
            Self::Antigravity(plan) => {
                let (log, notice) = plan
                    .commit(lease, attached, current, continuation, shared_route)
                    .await?;
                Ok((log, notice, None, None))
            }
            Self::Dsh(plan) => {
                anyhow::ensure!(continuation.is_none(), "Unexpected DSH continuation event");
                let (log, notice) = plan.commit(lease, attached).await?;
                Ok((log, notice, None, None))
            }
        }
    }
}
