use e_agent::storage::{ArtifactId, Conversation, Error, Result};
use e_tui::{
    action::PasteEffect,
    input::{PastePublication, PasteRef, PasteSubmission, PasteWrite},
    EffectResult,
};
use tokio::task::JoinSet;

pub(crate) fn apply_terminal_result(
    result: EffectResult,
    state: &std::sync::Mutex<e_tui::runtime::RuntimeState>,
    ports: &mut impl e_tui::runtime::UiActionPorts,
) -> bool {
    use e_tui::runtime::RuntimeController;
    let clipboard = matches!(
        result,
        EffectResult::ClipboardRead(Ok(e_tui::ClipboardPaste::Text(_)))
    );
    let changed = RuntimeController::apply_effect_result(result, state, ports.now());
    if clipboard && changed {
        if let Some(effect) = RuntimeController::take_clipboard_paste_effect(state) {
            if let Some(failure) = ports.start_paste(effect) {
                RuntimeController::apply_effect_result(failure, state, ports.now());
            }
        }
    }
    changed
}

#[derive(Default)]
pub(crate) struct ComposerArtifacts {
    owner: Option<Conversation>,
    work: JoinSet<EffectResult>,
}

impl ComposerArtifacts {
    pub(crate) fn new(conversation: Conversation) -> Self {
        Self {
            owner: Some(conversation),
            work: JoinSet::new(),
        }
    }

    pub(crate) fn start(&mut self, effect: PasteEffect) -> Option<EffectResult> {
        let Some(owner) = self.owner.clone() else {
            return Some(effect.failed("No open conversation".into()));
        };
        if self.work.len() >= 8 {
            return Some(effect.failed("Too many text-file operations; try again".into()));
        }
        self.work.spawn(async move {
            match effect {
                PasteEffect::Publish { write, .. } => EffectResult::PastePublished {
                    chip: write.chip,
                    publication: publish(&owner, write).await,
                },
                PasteEffect::Preview {
                    chip,
                    reference,
                    request,
                } => EffectResult::PastePreviewed {
                    chip,
                    request,
                    result: read(&owner, reference)
                        .await
                        .map_err(|error| error.to_string()),
                },
                PasteEffect::Check(submission) => {
                    let result = check(&owner, &submission)
                        .await
                        .map_err(|error| error.to_string());
                    EffectResult::PasteChecked { submission, result }
                }
            }
        });
        None
    }

    pub(crate) async fn next(&mut self) -> EffectResult {
        loop {
            match self.work.join_next().await {
                Some(Ok(result)) => return result,
                Some(Err(error)) => eprintln!("Composer file operation failed: {error}"),
                None => std::future::pending::<()>().await,
            }
        }
    }
}

fn artifact(owner: &Conversation, reference: &PasteRef) -> Result<ArtifactId> {
    if owner.id().as_str() != reference.conversation {
        return Err(Error::Conflict(
            "file is not owned by the open conversation",
        ));
    }
    ArtifactId::parse(&reference.artifact)
}

async fn publish(owner: &Conversation, write: PasteWrite) -> PastePublication {
    let mut reference = write.retry;
    let result = async {
        let id = if let Some(retry) = &reference {
            artifact(owner, retry)?
        } else {
            let id = ArtifactId::random()?;
            reference = Some(PasteRef {
                conversation: owner.id().as_str().into(),
                artifact: id.as_str().into(),
            });
            id
        };
        owner.create_paste(id, write.text.to_string()).await
    }
    .await;
    match result {
        Ok(_) => PastePublication::Ready(reference.expect("committed paste has a reference")),
        Err(error) => PastePublication::Failed {
            reference,
            error: error.to_string(),
        },
    }
}

async fn read(owner: &Conversation, reference: PasteRef) -> Result<String> {
    owner.read_artifact(artifact(owner, &reference)?).await
}

async fn check(owner: &Conversation, submission: &PasteSubmission) -> Result<()> {
    resolve(owner, submission).await.map(|_| ())
}

pub(crate) async fn resolve(
    owner: &Conversation,
    submission: &PasteSubmission,
) -> Result<(Vec<ArtifactId>, Vec<String>)> {
    if submission.chips.len() > e_agent::storage::MAX_RECORD_ARTIFACTS {
        return Err(Error::Limit("input has too many paste references"));
    }
    let ids = submission
        .chips
        .iter()
        .map(|(_, reference)| artifact(owner, reference))
        .collect::<Result<Vec<_>>>()?;
    let paths = owner.paste_paths(ids.clone()).await?;
    Ok((ids, paths))
}
