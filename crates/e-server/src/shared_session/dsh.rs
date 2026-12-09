use std::path::{Path, PathBuf};

use anyhow::ensure;
use e_runtime::{
    agent::{AgentStatus, AttachedSession, TimelineFact, TimelineRecord},
    BackendId, Binding, LaunchPolicy, LaunchRequest, RuntimeFactory, RuntimeHandle,
};

use crate::{
    backends::dsh::{
        protocol::{MAX_WIRE_FRAME_BYTES, WIRE_PROTOCOL_VERSION},
        runtime::DshFactory,
    },
    live_transcript::LiveTranscript,
    storage::{Conversation, Watermark},
};

pub(super) const STATUS_KEY: &str = "dsh-shared-delivery";
pub(super) const UNCONFIRMED: &str =
    "DSH submission and settlement cannot be confirmed; it will not be retried. Only one prompt is allowed on this shared DSH binding.";
pub(super) const ADMITTED: &str =
    "DSH admitted this prompt, but native settlement cannot be confirmed. It will not be retried; no further prompts are allowed on this binding.";
pub(super) const SETTLING: &str =
    "Waiting for native DSH input settlement; it will not be retried.";

#[derive(Clone)]
pub(super) struct Options {
    url: String,
    mode: String,
}

impl Options {
    pub fn new(url: String, mode: String) -> anyhow::Result<Self> {
        ensure!(url.len() <= 4096, "DSH WebSocket URL is too long");
        let parsed = url::Url::parse(&url)?;
        ensure!(
            matches!(parsed.scheme(), "ws" | "wss") && parsed.has_host(),
            "DSH requires a valid WebSocket URL"
        );
        ensure!(mode.len() <= 256, "DSH preset name is too long");
        Ok(Self { url, mode })
    }
}

pub(super) struct Plan {
    cwd: PathBuf,
    watermark: Watermark,
}

impl Plan {
    pub async fn open(
        lease: &Conversation,
        cwd: &Path,
        options: Options,
        binding: Binding,
    ) -> anyhow::Result<(Self, RuntimeHandle)> {
        let watermark = lease.watermark().await?;
        let worker = DshFactory::new(options.url, options.mode, MAX_WIRE_FRAME_BYTES)
            .shared()
            .open(LaunchRequest {
                binding,
                cwd: cwd.to_owned(),
                continuation: None,
                initial_route: None,
                policy: LaunchPolicy::FullAccess,
                host_tools: Vec::new(),
                host_mcp: None,
                system_guidance: Vec::new(),
            })?;
        Ok((
            Self {
                cwd: cwd.into(),
                watermark,
            },
            worker,
        ))
    }

    pub fn validate_snapshot(records: &[TimelineRecord], truncated: bool) -> anyhow::Result<()> {
        ensure!(
            !truncated
                && records.iter().all(|record| matches!(
                    record.fact,
                    TimelineFact::SessionTitle { .. }
                        | TimelineFact::PresetSelected { .. }
                        | TimelineFact::SessionState { .. }
                        | TimelineFact::ModeChanged { .. }
                        | TimelineFact::Audit { .. }
                )),
            "Fresh DSH attachment reported prior or incomplete work"
        );
        Ok(())
    }

    pub async fn commit(
        self,
        lease: &Conversation,
        attached: &AttachedSession,
    ) -> anyhow::Result<(LiveTranscript, Option<String>)> {
        ensure!(
            !attached.id.is_empty()
                && attached.status == AgentStatus::Idle
                && attached.protocol_version == Some(WIRE_PROTOCOL_VERSION)
                && attached
                    .workspace
                    .as_deref()
                    .is_some_and(|cwd| crate::worktrees::same_path(Path::new(cwd), &self.cwd)),
            "DSH did not confirm an idle bridge session in the requested workspace"
        );
        ensure!(
            lease.watermark().await? == self.watermark
                && lease.unsettled(None).await?.is_empty()
                && !lease.has_unsettled_tasks().await?,
            "Source history or delivery changed during startup; nothing was sent"
        );
        LiveTranscript::attach(
            lease.clone(),
            BackendId::Dsh,
            attached,
            None,
            "dsh-shared-fresh-v1".into(),
            None,
            None,
        )
        .await
    }
}
