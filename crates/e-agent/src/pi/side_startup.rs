use super::*;
use e_server::composition::pi::side::PreparedSideFile;
use tokio::{sync::oneshot, task::JoinHandle};

struct Seed {
    session: SideSessionSeed,
    artifact: Option<PreparedSideFile>,
}

pub(super) struct SideStartup {
    creation: SideCreation,
    source_session: Option<String>,
    seed: Option<oneshot::Sender<Result<Seed, String>>>,
    job: Option<JoinHandle<anyhow::Result<SideLaunch>>>,
}

pub(super) struct SideLaunch {
    local: LocalConversation,
    candidate: Result<SideCandidate, String>,
}

struct SideCandidate {
    candidate: Candidate,
    artifact: Option<PreparedSideFile>,
    editor: String,
}

impl SideStartup {
    pub(super) fn start(
        creation: SideCreation,
        source: &Conversation,
        store: e_agent::storage::Store,
        options: LaunchOptions,
        config: Config,
    ) -> Self {
        let source_session = source.state.lock().unwrap().session.session_id.clone();
        let cwd = source.local().cwd.clone();
        let (seed, prepared) = oneshot::channel::<Result<Seed, String>>();
        let job = tokio::spawn(async move {
            let local = LocalConversation::open(&store, None, cwd, BackendId::Pi).await?;
            let mut side = Conversation::open(creation.session(), local, &config, false)?;
            let candidate = async {
                let Seed {
                    mut session,
                    artifact,
                } = prepared
                    .await
                    .context("Side preparation ended")?
                    .map_err(anyhow::Error::msg)?;
                side.local_mut().materialize().await?;
                let mut plan =
                    LaunchPlan::reserve(&mut side, &options, BackendId::Pi, true).await?;
                plan.route = session.model.clone();
                let editor = std::mem::take(&mut session.editor_text);
                let candidate = side.spawn(&options, &config, plan, Some(session)).await?;
                Ok::<_, anyhow::Error>(SideCandidate {
                    candidate,
                    artifact,
                    editor,
                })
            }
            .await
            .map_err(|error| error.to_string());
            Ok(SideLaunch {
                local: side.local.take().expect("opened side conversation"),
                candidate,
            })
        });
        Self {
            creation,
            source_session,
            seed: Some(seed),
            job: Some(job),
        }
    }

    pub(super) fn source_is_current(&self, conversations: &[Conversation]) -> bool {
        conversations
            .iter()
            .find(|slot| slot.id == self.creation.source())
            .is_some_and(|source| {
                !source.failed
                    && source.state.lock().unwrap().session.session_id == self.source_session
            })
    }

    pub(super) fn accepts(&self, creation: SideCreation) -> bool {
        self.creation == creation && self.seed.is_some()
    }

    pub(super) fn prepared(
        &mut self,
        result: SidePreparationResult,
        artifact: Option<PreparedSideFile>,
    ) {
        if let Some(send) = self.seed.take() {
            let seed = match result {
                SidePreparationResult::Ready(session) => Ok(Seed { session, artifact }),
                SidePreparationResult::Failed(error) => Err(error),
                SidePreparationResult::Cancelled => Err("Preparation cancelled".into()),
            };
            let _ = send.send(seed);
        }
    }

    pub(super) async fn next(startup: &mut Option<Self>) -> anyhow::Result<SideLaunch> {
        let Some(startup) = startup else {
            return std::future::pending().await;
        };
        let Some(job) = &mut startup.job else {
            return std::future::pending().await;
        };
        let result = job.await;
        startup.job = None;
        result?
    }

    pub(super) fn cancel(
        self,
        conversations: &[Conversation],
        cleanup: &mut tokio::task::JoinSet<WorkerCleanup>,
    ) {
        if self.seed.is_some() {
            if let Some(worker) = conversations
                .iter()
                .find(|slot| slot.id == self.creation.source())
                .and_then(|slot| slot.worker.as_ref())
            {
                worker.cancel_side(self.creation);
            }
        }
        drop(self.seed);
        if let Some(job) = self.job {
            cleanup.spawn(async move {
                let Ok(Ok(launch)) = job.await else {
                    return Ok(());
                };
                if let Ok(side) = launch.candidate {
                    retire(Some(side.candidate.worker), side.artifact, None).await?;
                }
                if let Some(lease) = &launch.local.lease {
                    lease.discard_if_empty().await.map_err(|error| {
                        e_runtime::RuntimeError::new(
                            e_runtime::RuntimeErrorKind::Uncertain,
                            error.to_string(),
                        )
                    })?;
                }
                Ok(())
            });
        }
    }
}

impl SideLaunch {
    pub(super) fn install(self, side: &mut Conversation) -> anyhow::Result<()> {
        side.local = Some(self.local);
        let launched = self.candidate.map_err(anyhow::Error::msg)?;
        side.ports.paste_files =
            crate::composer_artifacts::ComposerArtifacts::new(side.local().lease().clone());
        side.state.lock().unwrap().application_conversation = true;
        side.next_epoch = launched.candidate.plan.binding.epoch;
        side.artifact = launched.artifact;
        side.editor = Some(launched.editor);
        side.install(launched.candidate);
        Ok(())
    }
}

pub(super) async fn retire(
    mut worker: Option<Worker>,
    artifact: Option<PreparedSideFile>,
    reported_error: Option<String>,
) -> WorkerCleanup {
    let result = if let Some(worker) = &mut worker {
        worker.shutdown().await
    } else {
        Ok(())
    };
    if let Some(artifact) = artifact {
        artifact.cleanup().await;
    }
    match result {
        Err(error) if reported_error.as_deref() == Some(error.to_string().as_str()) => Ok(()),
        result => result,
    }
}
